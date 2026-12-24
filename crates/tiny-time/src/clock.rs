//! Dates in the user's time zone and ISO weeks (ADR 38).

use jiff::civil::{Date, ISOWeekDate, Weekday};
use jiff::tz::TimeZone;
use tiny_auth_client::Caller;

/// The caller's time zone: their setting, else the server's.
pub fn zone(caller: Option<&Caller>) -> TimeZone {
    match caller {
        Some(Caller::User(u)) => {
            u.time_zone.as_deref().and_then(tiny_core::fmt::parse_time_zone).unwrap_or_else(|| tiny_core::fmt::tz().clone())
        }
        _ => tiny_core::fmt::tz(),
    }
}

/// Today in `tz`.
pub fn today(tz: &TimeZone) -> Date {
    tz.to_datetime(jiff::Timestamp::now()).date()
}

/// The ISO week of a date, `2026-W51`.
pub fn week_of(date: Date) -> String {
    let w = ISOWeekDate::from(date);
    format!("{}-W{:02}", w.year(), w.week())
}

/// Monday and Sunday of an ISO week (`2026-W51`); `None` if malformed.
pub fn week_bounds(week: &str) -> Option<(Date, Date)> {
    let (y, w) = week.split_once("-W")?;
    let monday = ISOWeekDate::new(y.parse().ok()?, w.parse().ok()?, Weekday::Monday).ok()?.date();
    let sunday = monday.checked_add(jiff::Span::new().days(6)).ok()?;
    Some((monday, sunday))
}

/// The seven days of a week.
pub fn days(monday: Date) -> Vec<Date> {
    (0..7).filter_map(|i| monday.checked_add(jiff::Span::new().days(i)).ok()).collect()
}

/// The week before or after (`delta` weeks).
pub fn shift_week(week: &str, delta: i64) -> Option<String> {
    let (monday, _) = week_bounds(week)?;
    Some(week_of(monday.checked_add(jiff::Span::new().weeks(delta)).ok()?))
}

pub fn parse_date(s: &str) -> Option<Date> {
    s.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_weeks() {
        let d: Date = "2026-12-20".parse().unwrap();
        assert_eq!(week_of(d), "2026-W51");
        let (m, s) = week_bounds("2026-W51").unwrap();
        assert_eq!((m.to_string(), s.to_string()), ("2026-12-14".into(), "2026-12-20".into()));
        assert_eq!(week_of("2027-01-01".parse().unwrap()), "2026-W53");
        assert_eq!(shift_week("2026-W53", 1).as_deref(), Some("2027-W01"));
        assert!(week_bounds("2026-W60").is_none() && week_bounds("nope").is_none());
    }
}
