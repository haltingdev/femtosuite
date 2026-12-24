//! The business calendar for invoices (ADR 26).
//!
//! Invoice dates and the per-year number sequence follow the business's
//! local calendar, not UTC: an invoice issued at 00:30 on 1 January in
//! Berlin belongs to the new year. The zone comes from `TINY_INVOICE_TZ`
//! (IANA name, default `Europe/Berlin`), read from the system zoneinfo
//! database (the runtime image ships `tzdata`).

use std::sync::OnceLock;

use jiff::civil::Date;
use jiff::tz::TimeZone;

fn zone() -> &'static TimeZone {
    static ZONE: OnceLock<TimeZone> = OnceLock::new();
    ZONE.get_or_init(|| {
        let name = tiny_core::config::env_or("TINY_INVOICE_TZ", "Europe/Berlin");
        TimeZone::get(&name).unwrap_or_else(|e| {
            tracing::error!("TINY_INVOICE_TZ={name} is not a known time zone ({e}); invoice dates fall back to UTC");
            TimeZone::UTC
        })
    })
}

/// Today's date in the invoice time zone.
pub fn today() -> Date {
    zone().to_datetime(jiff::Timestamp::now()).date()
}

/// The date of a stored UTC timestamp (`2026-12-21T09:30:00.000Z`) in
/// the invoice time zone.
pub fn date_of(timestamp: &str) -> Option<Date> {
    let at: jiff::Timestamp = timestamp.parse().ok()?;
    Some(zone().to_datetime(at).date())
}

/// `date` plus `days`, as `YYYY-MM-DD`.
pub fn plus_days(date: Date, days: i32) -> String {
    date.checked_add(jiff::Span::new().days(days)).unwrap_or(date).to_string()
}
