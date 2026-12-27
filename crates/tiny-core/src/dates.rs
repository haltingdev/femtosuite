//! The suite's dates (plan `docs/plans/calendar.md`, ADR 94): the shapes
//! every app with dates of its own answers `GET /api/v1/dates` with.
//! tiny-calendar asks as the signed-in person and shows the answers next
//! to the events; nothing is copied.

use jiff::civil::Date;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::i18n::{default_locale, Locale};

/// Longest window, in days.
pub const MAX_DAYS: i32 = 400;

/// An open task that is due (tiny-projects).
pub const TASK: &str = "task";
/// An issued invoice with an open amount that is due (tiny-orders).
pub const INVOICE: &str = "invoice";
/// Someone is away, for whatever reason (tiny-time).
pub const ABSENCE: &str = "absence";
/// A public holiday (tiny-time).
pub const HOLIDAY: &str = "holiday";

/// A published shift of the person who asks (tiny-time).
pub const SHIFT: &str = "shift";

/// Query parameters of `GET /api/v1/dates`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct DatesParams {
    /// First day, `YYYY-MM-DD`.
    pub from: String,
    /// Last day, included.
    pub to: String,
    /// Language of titles the app words itself (`en`, `de`).
    #[serde(default)]
    pub lang: Option<String>,
}

impl DatesParams {
    /// The first and the last day, checked.
    pub fn window(&self) -> AppResult<(Date, Date)> {
        let day = |text: &str| text.trim().parse::<Date>().map_err(|_| AppError::bad_request("from and to must be dates (YYYY-MM-DD)"));
        let (from, to) = (day(&self.from)?, day(&self.to)?);
        if to < from || (to - from).get_days() >= MAX_DAYS {
            return Err(AppError::bad_request(format!("to must not be before from, and at most {MAX_DAYS} days can be asked for")));
        }
        Ok((from, to))
    }

    pub fn locale(&self) -> Locale {
        self.lang.as_deref().and_then(Locale::supported).unwrap_or_else(default_locale)
    }
}

/// One app's dates in the window, by day.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DatesResponse {
    /// The app's registry id (`projects`, `orders`, `time`).
    pub app: String,
    pub dates: Vec<SuiteDate>,
}

/// `GET /api/v1/days-off/{user}` of tiny-time: the days in the window
/// someone doesn't work, without the reason.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct DaysOff {
    /// `YYYY-MM-DD`, by date.
    pub days: Vec<String>,
}

/// Something that belongs to a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SuiteDate {
    /// `task`, `invoice`, `absence`, `holiday` or `shift`.
    pub kind: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// The task, the invoice's number and customer, the person's name, the
    /// holiday, or the times of the shift.
    pub title: String,
    /// Only half of the day (an absence).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub half_day: bool,
    /// Path of the record's page, relative to the app's base URL, if it
    /// has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_holds_its_last_day_and_has_an_end() {
        let window = |from: &str, to: &str| DatesParams { from: from.into(), to: to.into(), lang: None }.window();
        assert!(window("2026-03-01", "2026-03-01").is_ok());
        assert!(window("2026-01-01", "2027-02-04").is_ok(), "400 days");
        for (from, to) in [("2026-01-01", "2027-02-05"), ("2026-03-02", "2026-03-01"), ("", "2026-03-01"), ("2026-02-30", "2026-03-01")] {
            assert!(window(from, to).is_err(), "{from} to {to}");
        }
    }
}
