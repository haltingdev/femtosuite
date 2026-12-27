//! Locale-aware display formatting (i18n plan, step 1).
//!
//! Money and dates are rendered per request locale and display timezone.
//! This module is **display-only**: form input values, API payloads, stored
//! values and logs stay in their neutral/ISO forms. Locale-aware *parsing*
//! of user input is a later step.
//!
//! Locale resolution lives in [`crate::i18n`] (user setting, cookie,
//! `Accept-Language`, then the org's language, `TINY_DEFAULT_LOCALE`,
//! English). Timezone: the user's, then the org's ([`crate::org`]), then
//! `TINY_TZ` → `TINY_INVOICE_TZ` → UTC.

use std::sync::OnceLock;

use axum::http::HeaderMap;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::i18n::resolve_locale;
pub use crate::i18n::{default_locale, locale_from_headers, Locale};

/// Resolve the display timezone from environment-like lookups:
/// `TINY_TZ` → `TINY_INVOICE_TZ` → UTC. An unknown zone name is logged
/// and skipped. Pure so it is testable without mutating the process env.
fn resolve_zone(get: impl Fn(&str) -> Option<String>) -> TimeZone {
    for var in ["TINY_TZ", "TINY_INVOICE_TZ"] {
        if let Some(name) = get(var) {
            match TimeZone::get(&name) {
                Ok(zone) => return zone,
                Err(_) => {
                    tracing::warn!(%var, %name, "unknown timezone, falling back to UTC")
                }
            }
        }
    }
    TimeZone::UTC
}

static DISPLAY_TZ: OnceLock<TimeZone> = OnceLock::new();

/// Display timezone for people without their own: the org's (set in
/// tiny-auth, [`crate::org`]), else [`env_tz`].
pub fn tz() -> TimeZone {
    crate::org::get().and_then(|d| d.time_zone).unwrap_or_else(|| env_tz().clone())
}

/// The environment's display timezone, cached on first use:
/// `TINY_TZ` → `TINY_INVOICE_TZ` → UTC.
pub fn env_tz() -> &'static TimeZone {
    DISPLAY_TZ.get_or_init(|| resolve_zone(crate::config::get))
}

/// Internal header carrying the authenticated user's time-zone setting
/// (IANA name). Set by tiny-auth-client's auth middleware from the
/// validated session user (i18n plan step 3); read per request by
/// [`Fmt::from_headers`], ahead of the server-wide [`tz`].
pub const USER_TZ_HEADER: &str = "x-tiny-user-tz";

/// Parse an IANA time-zone name (`Europe/Berlin`); `None` when unknown.
/// Shared by the settings form validation and the per-request display
/// timezone resolution.
pub fn parse_time_zone(name: &str) -> Option<TimeZone> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    TimeZone::get(name).ok()
}

/// The display timezone for one request: the user's setting header
/// (validated session user) ahead of the server-wide [`tz`]. An
/// unknown zone name is logged and falls back to the server default.
pub fn display_tz(headers: &HeaderMap) -> TimeZone {
    if let Some(name) = headers.get(USER_TZ_HEADER).and_then(|v| v.to_str().ok()) {
        match parse_time_zone(name) {
            Some(zone) => return zone,
            None => tracing::warn!(%name, "unknown user time zone, using server default"),
        }
    }
    tz()
}

/// Per-request display formatting. Handlers build it with
/// [`Fmt::from_headers`] and pass it down to view constructors; tests use
/// [`Fmt::with_tz`] for a deterministic zone.
#[derive(Debug, Clone)]
pub struct Fmt {
    pub locale: Locale,
    tz: TimeZone,
}

impl Fmt {
    /// Locale with the server-wide display timezone ([`tz`]).
    pub fn new(locale: Locale) -> Fmt {
        Fmt { locale, tz: tz() }
    }

    /// Explicit locale and timezone — for tests and any context that
    /// must not depend on the process env.
    pub fn with_tz(locale: Locale, tz: TimeZone) -> Fmt {
        Fmt { locale, tz }
    }

    /// Build from request headers: locale via [`resolve_locale`]
    /// (user setting → cookie → `Accept-Language` → server default),
    /// timezone via the user's setting header ahead of the server
    /// default.
    pub fn from_headers(headers: &HeaderMap) -> Fmt {
        Fmt { locale: resolve_locale(headers), tz: display_tz(headers) }
    }

    /// Server-default formatting, for contexts without a request
    /// (background jobs, human-facing logs).
    pub fn server_default() -> Fmt {
        Fmt::new(default_locale())
    }

    /// Format cents as localized money with the ISO currency code:
    /// en `1,234.56 EUR`, de `1.234,56 EUR`, negatives signed.
    /// No currency symbol — the ISO code is unambiguous across locales.
    pub fn money(&self, cents: i64, currency: &str) -> String {
        let negative = cents < 0;
        let abs = cents.unsigned_abs();
        let (thousands_sep, decimal_sep) = match self.locale {
            Locale::En | Locale::Pseudo => (",", "."),
            Locale::De => (".", ","),
        };
        let grouped = group_thousands(abs / 100, thousands_sep);
        let sign = if negative { "-" } else { "" };
        format!("{sign}{grouped}{decimal_sep}{:02} {currency}", abs % 100)
    }

    /// Format a timestamp (SQLite ISO / RFC 3339) in the display timezone:
    /// en `2026-12-19 00:27`, de `19.12.2026 00:27`.
    /// Unparseable input is returned unchanged.
    pub fn datetime(&self, ts: &str) -> String {
        let Ok(t) = ts.parse::<Timestamp>() else {
            return ts.to_string();
        };
        let dt = self.tz.to_datetime(t);
        match self.locale {
            Locale::En | Locale::Pseudo => {
                format!("{:04}-{:02}-{:02} {:02}:{:02}", dt.year(), dt.month(), dt.day(), dt.hour(), dt.minute())
            }
            Locale::De => format!("{:02}.{:02}.{:04} {:02}:{:02}", dt.day(), dt.month(), dt.year(), dt.hour(), dt.minute()),
        }
    }

    /// The current day in the display timezone as `YYYY-MM-DD`, for date
    /// fields.
    pub fn today(&self) -> String {
        self.tz.to_datetime(Timestamp::now()).date().to_string()
    }

    /// Format a date-only value (`2026-02-14`) per locale **without** a
    /// timezone shift (a plain date has no time to shift):
    /// en `2026-02-14`, de `14.02.2026`.
    /// Timestamp input falls back to [`Fmt::datetime`]; unparseable input
    /// is returned unchanged.
    pub fn date(&self, ts: &str) -> String {
        if let Ok(d) = ts.parse::<Date>() {
            return match self.locale {
                Locale::En | Locale::Pseudo => {
                    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
                }
                Locale::De => format!("{:02}.{:02}.{:04}", d.day(), d.month(), d.year()),
            };
        }
        self.datetime(ts)
    }

    /// The day of a timestamp in the display timezone, without the time:
    /// en `2026-12-19`, de `19.12.2026`.
    pub fn day(&self, ts: &str) -> String {
        match ts.parse::<Timestamp>() {
            Ok(t) => self.date(&self.tz.to_datetime(t).date().to_string()),
            Err(_) => self.date(ts),
        }
    }
}

fn group_thousands(n: u64, sep: &str) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt_en() -> Fmt {
        Fmt::with_tz(Locale::En, TimeZone::UTC)
    }

    fn fmt_de() -> Fmt {
        Fmt::with_tz(Locale::De, TimeZone::UTC)
    }

    fn headers_with_accept_language(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(axum::http::header::ACCEPT_LANGUAGE, value.parse().unwrap());
        headers
    }

    #[test]
    fn locale_from_tag_primary_subtag() {
        assert_eq!(Locale::from_tag("de"), Locale::De);
        assert_eq!(Locale::from_tag("de-DE"), Locale::De);
        assert_eq!(Locale::from_tag("de-AT"), Locale::De);
        assert_eq!(Locale::from_tag("en"), Locale::En);
        assert_eq!(Locale::from_tag("en-US"), Locale::En);
        assert_eq!(Locale::from_tag("fr"), Locale::En); // unknown → default
        assert_eq!(Locale::from_tag(""), Locale::En);
        assert_eq!(Locale::En.tag(), "en");
        assert_eq!(Locale::De.tag(), "de");
    }

    #[test]
    fn accept_language_picks_supported_highest_q() {
        // German preferred over English via q-values.
        let h = headers_with_accept_language("en;q=0.8, de-DE;q=0.9");
        assert_eq!(locale_from_headers(&h), Locale::De);
        // Unsupported language is skipped, not treated as English.
        let h = headers_with_accept_language("fr-FR, fr;q=0.9, de;q=0.8");
        assert_eq!(locale_from_headers(&h), Locale::De);
        // Header order wins at equal q.
        let h = headers_with_accept_language("de, en");
        assert_eq!(locale_from_headers(&h), Locale::De);
        // q=0 means "not acceptable".
        let h = headers_with_accept_language("de;q=0, en;q=0.5");
        assert_eq!(locale_from_headers(&h), Locale::En);
        // No header at all → server default (English unless TINY_DEFAULT_LOCALE).
        assert_eq!(locale_from_headers(&HeaderMap::new()), default_locale());
        // Wildcard is ignored.
        let h = headers_with_accept_language("*;q=0.5");
        assert_eq!(locale_from_headers(&h), default_locale());
    }

    #[test]
    fn zone_resolution_priority_and_fallback() {
        // TINY_TZ wins over TINY_INVOICE_TZ.
        let zone = resolve_zone(|var| match var {
            "TINY_TZ" => Some("Europe/Berlin".to_string()),
            "TINY_INVOICE_TZ" => Some("America/New_York".to_string()),
            _ => None,
        });
        assert_eq!(zone.to_datetime("2026-12-18T23:30:00Z".parse::<Timestamp>().unwrap()).date().to_string(), "2026-12-19");
        // TINY_INVOICE_TZ is used when TINY_TZ is unset.
        let zone = resolve_zone(|var| match var {
            "TINY_INVOICE_TZ" => Some("America/New_York".to_string()),
            _ => None,
        });
        assert_eq!(zone.to_datetime("2026-12-19T01:30:00Z".parse::<Timestamp>().unwrap()).date().to_string(), "2026-12-18");
        // Unknown zone names are skipped; nothing set at all → UTC.
        let zone = resolve_zone(|var| match var {
            "TINY_TZ" => Some("Not/AZone".to_string()),
            _ => None,
        });
        assert_eq!(zone, TimeZone::UTC);
        let zone = resolve_zone(|_| None);
        assert_eq!(zone, TimeZone::UTC);
    }

    #[test]
    fn money_formats_per_locale() {
        assert_eq!(fmt_en().money(123456, "EUR"), "1,234.56 EUR");
        assert_eq!(fmt_de().money(123456, "EUR"), "1.234,56 EUR");
        assert_eq!(fmt_en().money(0, "USD"), "0.00 USD");
        assert_eq!(fmt_de().money(0, "USD"), "0,00 USD");
        assert_eq!(fmt_en().money(5, "EUR"), "0.05 EUR");
        assert_eq!(fmt_de().money(5, "EUR"), "0,05 EUR");
        assert_eq!(fmt_en().money(100000, "EUR"), "1,000.00 EUR");
        assert_eq!(fmt_de().money(100000, "EUR"), "1.000,00 EUR");
        assert_eq!(fmt_en().money(-123456, "EUR"), "-1,234.56 EUR");
        assert_eq!(fmt_de().money(-123456, "EUR"), "-1.234,56 EUR");
        assert_eq!(fmt_en().money(123456789, "EUR"), "1,234,567.89 EUR");
        assert_eq!(fmt_de().money(123456789, "EUR"), "1.234.567,89 EUR");
    }

    #[test]
    fn datetime_formats_in_display_tz() {
        // 2026-12-18T23:30:00Z is 2026-12-19 00:30 in Europe/Berlin (UTC+1).
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        let en = Fmt::with_tz(Locale::En, berlin.clone());
        let de = Fmt::with_tz(Locale::De, berlin);
        assert_eq!(en.datetime("2026-12-18T23:30:00Z"), "2026-12-19 00:30");
        assert_eq!(de.datetime("2026-12-18T23:30:00Z"), "19.12.2026 00:30");
        // SQLite strftime format with fractional seconds also parses.
        assert_eq!(en.datetime("2026-12-18T21:10:28.773Z"), "2026-12-18 22:10");
        // Unparseable input passes through unchanged.
        assert_eq!(en.datetime("not a date"), "not a date");
    }

    #[test]
    fn date_only_values_are_not_tz_shifted() {
        let new_york = TimeZone::get("America/New_York").unwrap();
        let en = Fmt::with_tz(Locale::En, new_york.clone());
        let de = Fmt::with_tz(Locale::De, new_york);
        // A plain date must not move to the previous day in a negative-offset tz.
        assert_eq!(en.date("2026-02-14"), "2026-02-14");
        assert_eq!(de.date("2026-02-14"), "14.02.2026");
        // Timestamp input to date() falls back to datetime formatting.
        assert_eq!(de.date("2026-12-18T23:30:00Z"), de.datetime("2026-12-18T23:30:00Z"));
        // Unparseable input passes through unchanged.
        assert_eq!(en.date("garbage"), "garbage");
    }

    #[test]
    fn user_tz_header_overrides_server_default() {
        let mut headers = HeaderMap::new();
        headers.insert(USER_TZ_HEADER, "America/New_York".parse().unwrap());
        let fmt = Fmt::from_headers(&headers);
        // 2026-12-19T01:30:00Z is still 2026-12-18 in New York (UTC-5).
        assert_eq!(fmt.datetime("2026-12-19T01:30:00Z"), "2026-12-18 20:30");
        // Unknown zone → server default (whatever TINY_TZ says), not a panic.
        let mut headers = HeaderMap::new();
        headers.insert(USER_TZ_HEADER, "Not/AZone".parse().unwrap());
        let fmt = Fmt::from_headers(&headers);
        let server_default = Fmt::new(Locale::En).datetime("2026-12-19T01:30:00Z");
        assert_eq!(fmt.datetime("2026-12-19T01:30:00Z"), server_default);
        assert!(parse_time_zone("Europe/Berlin").is_some());
        assert!(parse_time_zone("").is_none());
        assert!(parse_time_zone("Not/AZone").is_none());
    }
}
