//! A calendar at a secret address, as Google, Outlook, iCloud and others
//! hand them out.
//!
//! The address comes from a person, so the request could be aimed at the
//! server's own network. As for mailboxes and order sources (ADR 76) the
//! name is resolved once, every address is checked, and the connection
//! goes to exactly those; the same again after each redirect. The address
//! is a secret: it stays out of logs and answers.

use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::Timestamp;
use reqwest::{header, StatusCode, Url};
use tiny_core::net::{resolve_checked, url_host_port, HostError, PinnedResolver};
use tiny_ical::{Error, When, MAX_FILE_BYTES};

use super::{Problem, Read, Settings, MAX_TIMES};
use crate::convert::stamp;
use crate::db::OutsideTime;

pub(super) const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_ADDRESS: usize = 2_000;
const MAX_REDIRECTS: usize = 5;

/// The address as one can fetch it. `webcal:` is how calendar programs
/// call it.
pub(super) fn clean(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_ADDRESS {
        return None;
    }
    let url = match text.split_once("://") {
        Some((scheme, rest)) if ["webcal", "webcals"].contains(&scheme.to_ascii_lowercase().as_str()) => format!("https://{rest}"),
        Some(_) => text.to_string(),
        None => format!("https://{text}"),
    };
    let url = Url::parse(&url).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some()).then(|| url.to_string())
}

async fn fetch(settings: &Settings, url: &str) -> Result<String, Problem> {
    let own = url_host_port(&crate::public_url());
    let mut url = Url::parse(url).map_err(|_| Problem::Address)?;
    for _ in 0..=MAX_REDIRECTS {
        // In clear, everyone on the way could read along. Only a server in
        // one's own network may do without.
        if url.scheme() != "https" && !(url.scheme() == "http" && settings.hosts.allowed()) {
            return Err(Problem::Address);
        }
        let (host, port) = url_host_port(url.as_str()).ok_or(Problem::Address)?;
        if own.as_ref().is_some_and(|(h, p)| h.eq_ignore_ascii_case(&host) && *p == port) {
            // Two people could feed each other's calendar for ever.
            return Err(Problem::Own);
        }
        let addrs = resolve_checked(&host, port, settings.hosts).await.map_err(|e| match e {
            HostError::Internal { .. } => Problem::Internal,
            HostError::Unresolved { .. } => Problem::Unreachable,
        })?;
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(PinnedResolver::new(&host, addrs)))
            // A proxy would look the name up by itself.
            .no_proxy()
            .build()
            .map_err(|_| Problem::Unreachable)?;
        let accept = "text/calendar, */*;q=0.1";
        let mut answer = http.get(url.clone()).header(header::ACCEPT, accept).send().await.map_err(|_| Problem::Unreachable)?;
        let status = answer.status();
        if status.is_redirection() {
            let to = answer.headers().get(header::LOCATION).and_then(|l| l.to_str().ok()).ok_or(Problem::Unreachable)?;
            url = url.join(to).map_err(|_| Problem::Unreachable)?;
            continue;
        }
        if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::GONE) {
            return Err(Problem::Gone);
        }
        if !status.is_success() {
            return Err(Problem::Unreachable);
        }
        let mut body = Vec::new();
        while let Some(part) = answer.chunk().await.map_err(|_| Problem::Unreachable)? {
            if body.len() + part.len() > MAX_FILE_BYTES {
                return Err(Problem::TooLarge);
            }
            body.extend_from_slice(&part);
        }
        return Ok(String::from_utf8_lossy(&body).into_owned());
    }
    Err(Problem::Unreachable)
}

/// The hours the events in a file take. Times without a zone are the
/// person's.
fn taken(text: &str, zone: &TimeZone, (from, to): (Timestamp, Timestamp)) -> Result<Read, Problem> {
    let file = match tiny_ical::read_file(text) {
        Ok(file) => file,
        // Nothing is planned: a calendar all the same.
        Err(Error::NoEvent) if text.to_ascii_uppercase().contains("BEGIN:VCALENDAR") => return Ok((Vec::new(), 0)),
        Err(Error::TooLarge) => return Err(Problem::TooLarge),
        Err(_) => return Err(Problem::NoCalendar),
    };
    let mut times = Vec::new();
    let mut skipped = file.skipped.len();
    for series in &file.series {
        let mut add = || -> tiny_ical::Result<()> {
            for o in series.occurrences(from, to, zone)?.into_iter().filter(|o| o.details.busy) {
                let (starts_at, ends_at, all_day) = match &o.when {
                    When::AllDay { start, end } => (start.to_string(), end.to_string(), true),
                    When::Timed { .. } => {
                        let (start, end) = o.when.instants(zone)?;
                        (stamp(start), stamp(end), false)
                    }
                };
                // An event without length takes no time.
                if starts_at < ends_at {
                    times.push(OutsideTime { starts_at, ends_at, all_day });
                }
            }
            Ok(())
        };
        if add().is_err() {
            skipped += 1;
        }
        // Twice as many, since the same hours count once in the end.
        if times.len() > 2 * MAX_TIMES {
            return Err(Problem::TooLarge);
        }
    }
    Ok((times, skipped))
}

pub(super) async fn read(settings: &Settings, url: &str, zone: &TimeZone, window: (Timestamp, Timestamp)) -> Result<Read, Problem> {
    let text = fetch(settings, url).await?;
    let zone = zone.clone();
    tokio::task::spawn_blocking(move || taken(&text, &zone, window)).await.map_err(|_| Problem::NoCalendar)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_as_people_paste_them() {
        assert_eq!(clean(" webcal://example.com/a.ics?k=1 ").as_deref(), Some("https://example.com/a.ics?k=1"));
        assert_eq!(clean("example.com/a.ics").as_deref(), Some("https://example.com/a.ics"));
        assert_eq!(clean("http://example.com/a.ics").as_deref(), Some("http://example.com/a.ics"));
        for no in ["", "   ", "file:///etc/passwd", "ftp://example.com/a.ics", &"a".repeat(3000)] {
            assert_eq!(clean(no), None, "{no}");
        }
    }

    #[test]
    fn only_what_takes_time_counts() {
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        let window = ("2030-03-01T00:00:00Z".parse().unwrap(), "2030-04-01T00:00:00Z".parse().unwrap());
        let event = |uid: &str, lines: &str| format!("BEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:Secret {uid}\r\n{lines}\r\nEND:VEVENT\r\n");
        let events = [
            event("weekly", "DTSTART;TZID=Europe/Berlin:20300304T090000\r\nDURATION:PT1H\r\nRRULE:FREQ=WEEKLY;COUNT=2"),
            event("whole", "DTSTART;VALUE=DATE:20300306\r\nDTEND;VALUE=DATE:20300308"),
            event("floating", "DTSTART:20300309T080000\r\nDTEND:20300309T090000"),
            event("free", "DTSTART:20300310T080000Z\r\nDTEND:20300310T090000Z\r\nTRANSP:TRANSPARENT"),
            event("cancelled", "DTSTART:20300311T080000Z\r\nDTEND:20300311T090000Z\r\nSTATUS:CANCELLED"),
            event("moment", "DTSTART:20300312T080000Z"),
            event("past", "DTSTART:20200312T080000Z\r\nDTEND:20200312T090000Z"),
            event("broken", "DTSTART:20300312T080000Z\r\nDTEND:20300312T090000Z\r\nRRULE:FREQ=NEVER"),
        ];
        let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\n{}END:VCALENDAR\r\n", events.concat());
        let (times, _) = taken(&text, &zone, window).unwrap();
        let shown: Vec<String> = times.iter().map(|t| format!("{} {} {}", t.starts_at, t.ends_at, t.all_day)).collect();
        for expected in [
            "2030-03-04T08:00:00Z 2030-03-04T09:00:00Z false",
            "2030-03-11T08:00:00Z 2030-03-11T09:00:00Z false",
            "2030-03-06 2030-03-08 true",
            "2030-03-09T07:00:00Z 2030-03-09T08:00:00Z false",
        ] {
            assert!(shown.iter().any(|s| s == expected), "{expected} in {shown:?}");
        }
        for day in ["2030-03-10", "2030-03-11T08:00:00Z 2030-03-11T09:00:00Z true", "2020-"] {
            assert!(!shown.iter().any(|s| s.starts_with(day)), "{day} in {shown:?}");
        }
        let empty = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nEND:VCALENDAR\r\n";
        assert_eq!(taken(empty, &zone, window), Ok((vec![], 0)));
        assert_eq!(taken("<html>Sign in</html>", &zone, window), Err(Problem::NoCalendar));
    }
}
