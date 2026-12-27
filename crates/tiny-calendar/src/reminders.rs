//! Mails before an event starts (ADR 90). A person asks for theirs on an
//! event they can read; tiny-auth mails it, since it knows the address
//! and has the mail server.
//!
//! What someone may read is decided anew for each mail, with their
//! present role and groups and the same [`Reader`](crate::access::Reader) as for a page.

use jiff::civil::time;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};
use tiny_auth_client::api::{UserNotice, MAX_NOTICE_SUBJECT};
use tiny_core::error::{AppError, AppResult};
use tiny_core::http::ApiError;
use tiny_core::web::urlencode;
use tiny_ical::{Occurrence, Series, When};

use crate::access::series_of;
use crate::convert::{ical_err, stamp};
use crate::db::{self, EventRow, ReminderRow};
use crate::person::Person;
use crate::web::text;
use crate::AppState;

/// One that is later than this, after a long outage, isn't sent.
const LATEST: SignedDuration = SignedDuration::from_hours(1);
/// How far ahead the next one is worked out; a changed time zone shows
/// after this long.
const AHEAD: SignedDuration = SignedDuration::from_hours(24);
/// How often a mail is tried that tiny-auth couldn't send, and how far
/// apart.
const TRIES: i64 = 3;
const PAUSE: SignedDuration = SignedDuration::from_mins(5);
const DAY: i64 = 24 * 60;

/// When a reminder of an occurrence is due. Whole days before are days on
/// the clock, so 9:00 stays 9:00 over a clock change.
fn due_at(when: &When, minutes: i64, zone: &TimeZone) -> tiny_ical::Result<Option<Timestamp>> {
    let start = match when {
        When::AllDay { start, .. } => zone.to_timestamp(start.to_datetime(time(9, 0, 0, 0))).ok(),
        When::Timed { .. } => Some(when.instants(zone)?.0),
    };
    let before = |start: Timestamp| {
        if minutes > 0 && minutes % DAY == 0 {
            let day = zone.to_datetime(start).checked_sub((minutes / DAY).days()).ok()?;
            return zone.to_timestamp(day).ok();
        }
        start.checked_sub(SignedDuration::from_mins(minutes)).ok()
    };
    Ok(start.and_then(before))
}

/// The occurrences whose reminder is due after `from`, up to and with
/// `to`, by when that is.
fn due(series: &Series, minutes: i64, from: Timestamp, to: Timestamp, zone: &TimeZone) -> tiny_ical::Result<Vec<(Timestamp, Occurrence)>> {
    // Two days more on each side: whole days count from the morning, and
    // clocks change.
    let (ahead, slack) = (SignedDuration::from_mins(minutes), SignedDuration::from_hours(48));
    let first = from.saturating_add(ahead - slack).unwrap_or(from);
    let last = to.saturating_add(ahead + slack).unwrap_or(to);
    let mut found = Vec::new();
    for o in series.occurrences(first, last, zone)? {
        if let Some(at) = due_at(&o.when, minutes, zone)?.filter(|at| *at > from && *at <= to) {
            found.push((at, o));
        }
    }
    found.sort_by_key(|(at, _)| *at);
    Ok(found)
}

impl Person {
    fn mail(&self, event: &EventRow, repeating: bool, o: &Occurrence) -> AppResult<UserNotice> {
        let tr = &self.tr;
        let (start, end) = o.when.instants(&self.zone).map_err(ical_err)?;
        let when = text::when(tr, o.when.all_day(), self.zone.to_datetime(start), self.zone.to_datetime(end));
        let title = one_line(&o.details.title);
        let title = if title.is_empty() { tr.t("event-untitled") } else { title };
        let base = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "calendar").map(|a| a.public_url).unwrap_or_default();
        let at = if repeating { format!("?occurrence={}", urlencode(&o.id.to_string())) } else { String::new() };
        let link = format!("{}/events/{}{at}", base.trim_end_matches('/'), event.id);

        let name = Some(self.name.as_str()).filter(|n| !n.is_empty()).map(|n| format!(" {n}")).unwrap_or_default();
        let mut what = format!("{title}\n{when}");
        let place = one_line(&o.details.location);
        if !place.is_empty() {
            what = format!("{what}\n{place}");
        }
        let body = [tr.t_var("reminder-greeting", "name", name), tr.t("reminder-intro"), what, link, tr.t("reminder-why")];
        let subject = tr.t_var("reminder-subject", "title", title);
        Ok(UserNotice {
            user_id: self.id,
            subject: subject.chars().take(MAX_NOTICE_SUBJECT).collect(),
            body: format!("{}\n", body.join("\n\n")),
        })
    }
}

fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Sends what is due and works out when to look again.
async fn check(state: &AppState, person: &Person, mut row: ReminderRow, now: Timestamp) -> AppResult<()> {
    let later = stamp(now.saturating_add(AHEAD).unwrap_or(now));
    let event = match person.reader.event(row.event_id).await {
        Ok((event, _)) => event,
        // Not theirs to read at the moment. That can change without a
        // change of the event.
        Err(AppError::NotFound(_)) => {
            let next = stamp(now.saturating_add(LATEST).unwrap_or(now));
            return Ok(db::schedule_reminder(&state.pool, &row, None, &next).await?);
        }
        Err(e) => return Err(e),
    };
    let found = series_of(&event).and_then(|series| {
        let done: Timestamp = row.done_until.parse().unwrap_or(now);
        let from = done.max(now.saturating_sub(LATEST).unwrap_or(now));
        let to = now.saturating_add(AHEAD).unwrap_or(now);
        Ok((series.is_repeating(), due(&series, row.minutes, from, to, &person.zone).map_err(ical_err)?))
    });
    let (repeating, found) = match found {
        Ok(found) => found,
        Err(e) => {
            // It would fail again each round.
            tracing::error!(event_id = event.id, "a reminder can't be worked out: {e}");
            return Ok(db::schedule_reminder(&state.pool, &row, Some(&event.etag), &later).await?);
        }
    };
    let next = found.iter().map(|(at, _)| *at).find(|at| *at > now).map(stamp).unwrap_or(later);
    for (at, o) in found.iter().filter(|(at, _)| *at <= now) {
        let until = stamp(*at);
        // Two at the same moment, once a single one was moved there, are
        // one claim.
        if until != row.done_until && !db::claim_reminder(&state.pool, &row, &until).await? {
            return Ok(());
        }
        let sent = state.auth.notify_user(&person.mail(&event, repeating, o)?).await;
        match sent {
            Ok(_) => {
                tracing::info!(target: "audit", log = "audit", event = "calendar.reminder_sent", event_id = event.id, user_id = row.person_id)
            }
            Err(ApiError::Status { status, .. }) if row.tries + 1 < TRIES => {
                tracing::warn!(event_id = event.id, status, "a reminder wasn't mailed, trying again");
                let again = stamp(now.saturating_add(PAUSE).unwrap_or(now));
                return Ok(db::retry_reminder(&state.pool, &row, &until, &again).await?);
            }
            // Perhaps it was: better none than two.
            Err(e) => tracing::error!(event_id = event.id, "a reminder is lost: {e}"),
        }
        row.done_until = until;
        row.tries = 0;
    }
    Ok(db::schedule_reminder(&state.pool, &row, Some(&event.etag), &next).await?)
}

/// One round over everything that is due.
pub async fn run(state: &AppState, now: Timestamp) -> AppResult<()> {
    // Rows come person by person. `None`: not to be mailed this round.
    let mut current: Option<(i64, Option<Person>)> = None;
    for row in db::reminders_to_check(&state.pool, &stamp(now)).await? {
        let (id, event_id) = (row.person_id, row.event_id);
        if current.as_ref().is_none_or(|(of, _)| *of != id) {
            let person = match Person::ask(state, id).await {
                Ok(None) => {
                    db::delete_reminders_of(&state.pool, id).await?;
                    None
                }
                Ok(person) => person,
                // The next round finds everything as it was.
                Err(e) => {
                    tracing::warn!(user_id = id, "reminders have to wait: {e}");
                    None
                }
            };
            current = Some((id, person));
        }
        if let Some((_, Some(person))) = &current {
            if let Err(e) = check(state, person, row, now).await {
                tracing::error!(event_id, "a reminder failed: {e}");
            }
        }
    }
    Ok(())
}

pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if !state.auth.is_enabled() {
            // Development without tiny-auth: nobody to mail.
            tracing::info!("reminders aren't mailed without tiny-auth");
            return;
        }
        let mut every = tokio::time::interval(std::time::Duration::from_secs(30));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            match tiny_core::lease::acquire(&state.pool, "reminders").await {
                Ok(Some(lease)) => {
                    if let Err(e) = run(&state, Timestamp::now()).await {
                        tracing::warn!("sending reminders failed: {e}");
                    }
                    lease.release().await;
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("taking the lease for reminders failed: {e}"),
            }
        }
    })
}
