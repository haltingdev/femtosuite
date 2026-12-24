//! Recurring invoices (plan reminders-recurring.md, R3–R5): a series
//! keeps a copy of an invoice and drafts it once per period; a person
//! checks and issues each draft.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::invoice::InvoiceDraft;
use crate::types::{is_valid_date, ValidationError};

pub const RECURRING_INTERVALS: [&str; 3] = ["month", "quarter", "year"];
pub const RECURRING_TIMINGS: [&str; 2] = ["advance", "arrears"];

/// A series as the API shows it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RecurringInvoice {
    pub id: i64,
    pub name: String,
    /// What each draft starts from; dates are set per period.
    pub template: InvoiceDraft,
    /// `month`, `quarter` or `year`.
    pub interval: String,
    /// `advance`: drafted on the period's first day; `arrears`: on the
    /// day after it ends.
    pub timing: String,
    /// `YYYY-MM-DD`: the first period's first day.
    pub start_date: String,
    /// Periods drafted so far.
    pub drafted: i64,
    pub paused: bool,
    /// The next period and the day its draft is made.
    pub next_from: String,
    pub next_to: String,
    pub next_draft_on: String,
    pub created_by: String,
    pub created_at: String,
}

/// `POST /api/v1/recurring`: a series from an invoice (R5).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateRecurring {
    pub from_invoice_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_interval")]
    pub interval: String,
    #[serde(default = "default_timing")]
    pub timing: String,
    /// `YYYY-MM-DD`; defaults to the first day of next month.
    #[serde(default)]
    pub start_date: Option<String>,
}

fn default_interval() -> String {
    "month".into()
}

fn default_timing() -> String {
    "advance".into()
}

/// `PUT /api/v1/recurring/{id}`. Interval and start date can change
/// only before the first draft.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateRecurring {
    pub name: String,
    pub interval: String,
    pub timing: String,
    pub start_date: String,
    #[serde(default)]
    pub paused: bool,
}

/// `POST /api/v1/recurring/{id}/template`: take an invoice's recipient,
/// lines and note for the next drafts (R5).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TakeTemplate {
    pub invoice_id: i64,
}

/// What a run drafted.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct RecurringRun {
    /// The new drafts' ids.
    pub drafted: Vec<i64>,
}

fn check_schedule(interval: &str, timing: &str, start_date: &str) -> Result<(), ValidationError> {
    if !RECURRING_INTERVALS.contains(&interval) {
        return Err(ValidationError::new("recurring-interval-invalid").arg("allowed", RECURRING_INTERVALS.join(", ")));
    }
    if !RECURRING_TIMINGS.contains(&timing) {
        return Err(ValidationError::new("recurring-timing-invalid").arg("allowed", RECURRING_TIMINGS.join(", ")));
    }
    if !is_valid_date(start_date) {
        return Err(ValidationError::new("due-date-invalid").arg("value", start_date));
    }
    Ok(())
}

impl CreateRecurring {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_schedule(&self.interval, &self.timing, self.start_date.as_deref().unwrap_or("2000-01-01"))
    }
}

impl UpdateRecurring {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        check_schedule(&self.interval, &self.timing, &self.start_date)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_the_schedule() {
        let u = |interval: &str, timing: &str, start: &str| UpdateRecurring {
            name: "Hosting".into(),
            interval: interval.into(),
            timing: timing.into(),
            start_date: start.into(),
            paused: false,
        };
        assert!(u("month", "advance", "2027-01-01").validate().is_ok());
        assert_eq!(u("week", "advance", "2027-01-01").validate().unwrap_err().code, "recurring-interval-invalid");
        assert_eq!(u("month", "later", "2027-01-01").validate().unwrap_err().code, "recurring-timing-invalid");
        assert_eq!(u("month", "advance", "2027-13-01").validate().unwrap_err().code, "due-date-invalid");
    }
}
