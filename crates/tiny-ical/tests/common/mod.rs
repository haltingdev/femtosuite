//! Shared by the test files.
#![allow(dead_code, reason = "each test file uses a part of it")]

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use tiny_ical::{Details, Moment, Occurrence, Series, When, Zone};

pub fn now() -> Timestamp {
    ts("2026-01-02T03:04:05Z")
}

pub fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

pub fn berlin() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap()
}

pub fn dt(s: &str) -> DateTime {
    s.parse().unwrap()
}

/// From and to on the clock in Berlin.
pub fn timed(from: &str, to: &str) -> When {
    let at = |s| Moment::new(dt(s), Zone::iana("Europe/Berlin")).unwrap();
    When::Timed { start: at(from), end: at(to) }
}

pub fn days(from: &str, to: &str) -> When {
    When::AllDay { start: from.parse().unwrap(), end: to.parse().unwrap() }
}

pub fn titled(title: &str) -> Details {
    Details { title: title.into(), ..Details::default() }
}

/// A `VEVENT` with these lines.
pub fn event(lines: &str) -> String {
    let lines = lines.trim().lines().map(str::trim).collect::<Vec<_>>().join("\r\n");
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:test\r\nBEGIN:VEVENT\r\nUID:one\r\nDTSTAMP:20260101T000000Z\r\n{lines}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

pub fn series(lines: &str) -> Series {
    Series::parse(&event(lines)).unwrap()
}

/// All within a window, read in Berlin.
pub fn within(s: &Series, from: &str, to: &str) -> Vec<Occurrence> {
    s.occurrences(ts(from), ts(to), &berlin()).unwrap()
}

/// All in 2026, as `MM-DD HH:MM` where the event takes place.
pub fn in_2026(s: &Series) -> Vec<String> {
    within(s, "2025-12-31T23:00:00Z", "2026-12-31T23:00:00Z").iter().map(|o| starts(&o.when)).collect()
}

pub fn starts(when: &When) -> String {
    match when {
        When::AllDay { start, .. } => start.strftime("%m-%d").to_string(),
        When::Timed { start, .. } => start.local().strftime("%m-%d %H:%M").to_string(),
    }
}

/// The lines without folding, sorted.
pub fn lines(ics: &str) -> Vec<String> {
    let mut l: Vec<String> = ics.replace("\r\n ", "").lines().map(str::to_string).collect();
    l.sort();
    l
}
