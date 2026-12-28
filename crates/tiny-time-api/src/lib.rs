//! API contract types for tiny-time (ADR 1, ADR 4, ADR 38): the shapes
//! of `/api/v1`, shared by the server, `tiny-time-client` and the apps
//! that show hours.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

mod roster;
pub use roster::*;

/// Longest entry description, in characters.
pub const MAX_DESCRIPTION: usize = 1000;
/// Longest single entry: one day.
pub const MAX_MINUTES: i64 = 24 * 60;

/// Entry statuses, in order. Only `open` entries can be changed.
pub const STATUSES: [&str; 4] = ["open", "submitted", "approved", "billed"];

/// A time entry.
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct Entry {
    pub id: i64,
    /// tiny-auth user id.
    pub user_id: i64,
    /// `YYYY-MM-DD`, the local date the work was done.
    pub date: String,
    pub minutes: i64,
    /// `HH:MM` local time, when known (timer, timed entries).
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub description: String,
    /// Loose links (ADR 5): tiny-projects project and task, tiny-crm
    /// company and contact.
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub crm_company_id: Option<i64>,
    pub crm_contact_id: Option<i64>,
    pub billable: bool,
    /// Service type in tiny-orders (customer billing B8), loose id; it
    /// picks the bill rate (tiny-orders' `GET /api/v1/service-types`).
    #[serde(default)]
    pub service_id: Option<i64>,
    /// `open`, `submitted`, `approved` or `billed`.
    pub status: String,
    /// The tiny-orders invoice (a draft at first) that billed the entry,
    /// set with `billed` and cleared by `unbill`.
    #[serde(default)]
    pub invoice_id: Option<i64>,
    /// Why the week was sent back, until the entry is submitted again.
    pub return_note: String,
    pub created_at: String,
    pub updated_at: String,
}

/// An entry with names resolved for display, as the reader sees them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EntryView {
    #[serde(flatten)]
    pub entry: Entry,
    pub user_name: Option<String>,
    pub project_name: Option<String>,
    pub task_title: Option<String>,
}

/// `GET /api/v1/entries`: every filter is optional. Members get their
/// own entries whatever `user_id` says; approvers and admins may pick.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ListEntriesParams {
    #[serde(default)]
    pub user_id: Option<i64>,
    /// First day, `YYYY-MM-DD`.
    #[serde(default)]
    pub from: Option<String>,
    /// Last day, `YYYY-MM-DD` (inclusive).
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub task_id: Option<i64>,
    #[serde(default)]
    pub status: Option<String>,
}

impl ListEntriesParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        for d in [&self.from, &self.to].into_iter().flatten() {
            check_date(d)?;
        }
        if let Some(s) = &self.status {
            if !STATUSES.contains(&s.as_str()) {
                return Err(ValidationError::new("entry-status-invalid"));
            }
        }
        Ok(())
    }
}

/// A new entry or the new state of an open one. Give the length as
/// `minutes` or as a `duration` people type (`1:30`, `1,5`, `90m`); with
/// neither, it is the time between `start_time` and `end_time`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EntryInput {
    /// `YYYY-MM-DD`; MCP and the timer default it to today.
    pub date: String,
    #[serde(default)]
    pub minutes: Option<i64>,
    #[serde(default)]
    pub duration: Option<String>,
    #[serde(default)]
    pub start_time: Option<String>,
    #[serde(default)]
    pub end_time: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub task_id: Option<i64>,
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub crm_contact_id: Option<i64>,
    #[serde(default = "yes")]
    pub billable: bool,
    #[serde(default)]
    pub service_id: Option<i64>,
}

fn yes() -> bool {
    true
}

impl EntryInput {
    /// Checks the input and works out its length in minutes.
    pub fn resolve_minutes(&self) -> Result<i64, ValidationError> {
        check_date(&self.date)?;
        if self.description.chars().count() > MAX_DESCRIPTION {
            return Err(ValidationError::new("entry-description-too-long").arg("max", MAX_DESCRIPTION.to_string()));
        }
        let start = self.start_time.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(parse_clock).transpose()?;
        let end = self.end_time.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(parse_clock).transpose()?;
        if start.is_some() != end.is_some() {
            return Err(ValidationError::new("entry-times-both"));
        }
        let minutes = match (self.minutes, self.duration.as_deref().map(str::trim).filter(|d| !d.is_empty())) {
            (Some(m), _) => m,
            (None, Some(d)) => parse_duration(d)?,
            (None, None) => match (start, end) {
                (Some(s), Some(e)) => span(s, e),
                _ => return Err(ValidationError::new("entry-duration-required")),
            },
        };
        if !(1..=MAX_MINUTES).contains(&minutes) {
            return Err(ValidationError::new("entry-duration-range"));
        }
        Ok(minutes)
    }
}

/// Minutes from `start` to `end` (`HH:MM` as minutes of the day); an end
/// before the start runs past midnight.
pub fn span(start: i64, end: i64) -> i64 {
    if end > start {
        end - start
    } else {
        end + MAX_MINUTES - start
    }
}

/// The running timer of the caller.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct Timer {
    pub user_id: i64,
    /// RFC 3339 UTC.
    pub started_at: String,
    pub description: String,
    pub project_id: Option<i64>,
    pub task_id: Option<i64>,
    pub billable: bool,
    /// A tiny-orders service type; the stopped entry gets it.
    #[serde(default)]
    pub service_id: Option<i64>,
}

/// `POST /api/v1/timer/start`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct StartTimer {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub task_id: Option<i64>,
    #[serde(default = "yes")]
    pub billable: bool,
    /// A tiny-orders service type, for the entry the timer makes.
    #[serde(default)]
    pub service_id: Option<i64>,
}

/// A week of one person, for submitting and approving.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Week {
    /// ISO week, `2026-W51`.
    pub week: String,
    pub user_id: i64,
    pub user_name: Option<String>,
    /// Monday and Sunday, `YYYY-MM-DD`.
    pub from: String,
    pub to: String,
    /// `empty`, `open`, `submitted`, `approved` or `mixed`.
    pub status: String,
    pub minutes: i64,
    pub entries: i64,
    /// The note of the last "send back", while entries are open again.
    pub return_note: String,
}

/// `POST /api/v1/weeks/{week}/users/{user_id}/return`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ReturnWeek {
    #[serde(default)]
    pub note: String,
}

/// `GET /api/v1/report`: hours over a period, grouped.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ReportParams {
    pub from: String,
    pub to: String,
    /// `project` (default), `task`, `customer`, `user` or `day`.
    #[serde(default)]
    pub group_by: Option<String>,
    /// Approvers and admins: one person (default: everyone they see).
    #[serde(default)]
    pub user_id: Option<i64>,
    /// Only hours on this tiny-projects project.
    #[serde(default)]
    pub project_id: Option<i64>,
    /// Only hours for this customer (a tiny-crm company): on its
    /// projects, or booked on it directly.
    #[serde(default)]
    pub crm_company_id: Option<i64>,
}

pub const GROUPINGS: [&str; 5] = ["project", "task", "customer", "user", "day"];

impl ReportParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_date(&self.from)?;
        check_date(&self.to)?;
        if self.from > self.to {
            return Err(ValidationError::new("report-period-invalid"));
        }
        if let Some(g) = &self.group_by {
            if !GROUPINGS.contains(&g.as_str()) {
                return Err(ValidationError::new("report-group-invalid"));
            }
        }
        Ok(())
    }

    pub fn grouping(&self) -> &str {
        self.group_by.as_deref().unwrap_or("project")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReportRow {
    /// The group's id (`project:4`, `user:2`, `2026-12-14`, `none`).
    pub key: String,
    pub label: String,
    pub minutes: i64,
    pub billable_minutes: i64,
    /// Grouped by project: the project's hour budget (all time, in
    /// tiny-projects) and the hours booked on it so far, all time.
    #[serde(default)]
    pub budget_minutes: Option<i64>,
    #[serde(default)]
    pub budget_used_minutes: Option<i64>,
}

/// Budget warning levels (plan: 80 % and 100 %): `""`, `near` or `over`.
/// `over` from 100 % on (the budget is used up), `near` from 80 %.
pub fn budget_level(used: i64, budget: i64) -> &'static str {
    if used > 0 && used >= budget {
        "over"
    } else if used * 100 >= budget * 80 && used > 0 {
        "near"
    } else {
        ""
    }
}

/// `GET /api/v1/hours`: all-time hours on a project, or for a customer,
/// for panels in tiny-projects and tiny-crm. Totals of everyone, for
/// projects the reader may see in tiny-projects.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct HoursParams {
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub crm_company_id: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct HoursLine {
    /// `task:3`, `project:4` or `none`.
    pub key: String,
    pub label: String,
    pub minutes: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Hours {
    pub minutes: i64,
    pub billable_minutes: i64,
    /// Booked in the current month.
    pub month_minutes: i64,
    /// The project's budget (project panels only).
    pub budget_minutes: Option<i64>,
    /// By task (project) or by project (customer), largest first.
    pub lines: Vec<HoursLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Report {
    pub from: String,
    pub to: String,
    pub group_by: String,
    pub rows: Vec<ReportRow>,
    pub minutes: i64,
    pub billable_minutes: i64,
}

/// The app's settings (admins change them).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Settings {
    /// Off: submitting a week approves it. On: `time.entries.approve`
    /// approves it.
    pub approval_required: bool,
    /// The timer rounds up to this many minutes (1 to 60).
    pub rounding_minutes: i64,
    /// On: members read the whole published roster. Off: only their own
    /// shifts (ADR 99).
    #[serde(default)]
    pub roster_for_everyone: bool,
    /// On: members can ask for open shifts and swap theirs, with a
    /// planner's consent (ADR 101).
    #[serde(default)]
    pub roster_swaps: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { approval_required: false, rounding_minutes: 1, roster_for_everyone: false, roster_swaps: false }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !(1..=60).contains(&self.rounding_minutes) {
            return Err(ValidationError::new("settings-rounding-range"));
        }
        Ok(())
    }
}

/// MCP: `log_time`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct LogTimeParams {
    /// How long, as typed: `1:30`, `1,5`, `90m`, `2h 15m` (a plain number
    /// is hours).
    pub duration: String,
    /// `YYYY-MM-DD`, default today.
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub task_id: Option<i64>,
    /// Default true.
    #[serde(default)]
    pub billable: Option<bool>,
}

// ---- Pay (step 2): pay models, absences, overtime, statements ----

/// German states (ISO 3166-2:DE codes), for public holidays.
pub const STATES: [(&str, &str); 16] = [
    ("BW", "Baden-Württemberg"),
    ("BY", "Bayern"),
    ("BE", "Berlin"),
    ("BB", "Brandenburg"),
    ("HB", "Bremen"),
    ("HH", "Hamburg"),
    ("HE", "Hessen"),
    ("MV", "Mecklenburg-Vorpommern"),
    ("NI", "Niedersachsen"),
    ("NW", "Nordrhein-Westfalen"),
    ("RP", "Rheinland-Pfalz"),
    ("SL", "Saarland"),
    ("SN", "Sachsen"),
    ("ST", "Sachsen-Anhalt"),
    ("SH", "Schleswig-Holstein"),
    ("TH", "Thüringen"),
];

pub const PAY_KINDS: [&str; 2] = ["hourly", "fixed"];
pub const ABSENCE_KINDS: [&str; 4] = ["vacation", "sick", "overtime_off", "other"];

/// What an employee is paid, from `valid_from` on (pay data: admins,
/// `time.pay.read` holders and the employee).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct PayModel {
    pub id: i64,
    pub user_id: i64,
    pub valid_from: String,
    /// `hourly` or `fixed`.
    pub kind: String,
    pub currency: String,
    pub hourly_rate_cents: Option<i64>,
    pub monthly_salary_cents: Option<i64>,
    /// Contracted minutes per week (fixed).
    pub weekly_minutes: Option<i64>,
    /// ISO weekdays worked, `12345` = Monday to Friday.
    pub working_days: String,
    /// German state for public holidays (`BY`); empty: nationwide ones.
    pub state: String,
    /// Overtime above this many minutes a month doesn't count.
    pub overtime_cap_minutes: Option<i64>,
    pub created_at: String,
}

impl PayModel {
    pub fn works_on(&self, iso_weekday: i8) -> bool {
        self.working_days.contains(char::from(b'0' + iso_weekday as u8))
    }

    /// Target minutes of one working day (fixed).
    pub fn daily_minutes(&self) -> i64 {
        let days = self.working_days.len().max(1) as i64;
        self.weekly_minutes.unwrap_or(0) / days
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PayModelInput {
    pub user_id: i64,
    pub valid_from: String,
    pub kind: String,
    #[serde(default = "eur")]
    pub currency: String,
    #[serde(default)]
    pub hourly_rate_cents: Option<i64>,
    #[serde(default)]
    pub monthly_salary_cents: Option<i64>,
    #[serde(default)]
    pub weekly_minutes: Option<i64>,
    #[serde(default = "monday_to_friday")]
    pub working_days: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub overtime_cap_minutes: Option<i64>,
}

fn eur() -> String {
    "EUR".to_string()
}

fn monday_to_friday() -> String {
    "12345".to_string()
}

impl PayModelInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_date(&self.valid_from)?;
        if !PAY_KINDS.contains(&self.kind.as_str()) {
            return Err(ValidationError::new("pay-kind-invalid"));
        }
        if self.currency.len() != 3 || !self.currency.chars().all(|c| c.is_ascii_uppercase()) {
            return Err(ValidationError::new("pay-currency-invalid"));
        }
        let mut days: Vec<char> = self.working_days.chars().collect();
        days.sort_unstable();
        days.dedup();
        if days.is_empty() || days.len() != self.working_days.len() || !days.iter().all(|c| ('1'..='7').contains(c)) {
            return Err(ValidationError::new("pay-days-invalid"));
        }
        if !self.state.is_empty() && !STATES.iter().any(|(code, _)| *code == self.state) {
            return Err(ValidationError::new("pay-state-invalid"));
        }
        if self.overtime_cap_minutes.is_some_and(|c| c < 0) {
            return Err(ValidationError::new("pay-cap-invalid"));
        }
        match self.kind.as_str() {
            "hourly" if !self.hourly_rate_cents.is_some_and(|r| r > 0) => Err(ValidationError::new("pay-rate-required")),
            "fixed" if !self.monthly_salary_cents.is_some_and(|s| s >= 0) => Err(ValidationError::new("pay-salary-required")),
            "fixed" if !self.weekly_minutes.is_some_and(|w| (1..=7 * MAX_MINUTES).contains(&w)) => {
                Err(ValidationError::new("pay-hours-required"))
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct Absence {
    pub id: i64,
    pub user_id: i64,
    pub date: String,
    /// `vacation`, `sick`, `overtime_off` or `other`.
    pub kind: String,
    pub half_day: bool,
    pub note: String,
    pub created_at: String,
}

/// Absent from `from` to `to` (inclusive, default one day): one absence
/// per working day in between, skipping public holidays.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AbsenceInput {
    pub user_id: i64,
    pub from: String,
    #[serde(default)]
    pub to: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub half_day: bool,
    #[serde(default)]
    pub note: String,
}

impl AbsenceInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_date(&self.from)?;
        if let Some(to) = &self.to {
            check_date(to)?;
            if to < &self.from {
                return Err(ValidationError::new("absence-period-invalid"));
            }
        }
        if !ABSENCE_KINDS.contains(&self.kind.as_str()) {
            return Err(ValidationError::new("absence-kind-invalid"));
        }
        if self.half_day && self.to.as_ref().is_some_and(|t| t != &self.from) {
            return Err(ValidationError::new("absence-half-day-one"));
        }
        if self.note.chars().count() > MAX_DESCRIPTION {
            return Err(ValidationError::new("entry-description-too-long").arg("max", MAX_DESCRIPTION.to_string()));
        }
        Ok(())
    }
}

/// Overtime paid out in a month.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct OvertimeBooking {
    pub id: i64,
    pub user_id: i64,
    /// `YYYY-MM`.
    pub month: String,
    pub minutes: i64,
    pub note: String,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct OvertimeInput {
    pub user_id: i64,
    pub month: String,
    #[serde(default)]
    pub minutes: Option<i64>,
    /// As typed (`10`, `7:30`), instead of minutes.
    #[serde(default)]
    pub duration: Option<String>,
    #[serde(default)]
    pub note: String,
}

impl OvertimeInput {
    pub fn resolve_minutes(&self) -> Result<i64, ValidationError> {
        check_month(&self.month)?;
        let minutes = match (self.minutes, self.duration.as_deref().map(str::trim).filter(|d| !d.is_empty())) {
            (Some(m), _) => m,
            (None, Some(d)) => parse_duration(d)?,
            _ => return Err(ValidationError::new("entry-duration-required")),
        };
        if minutes < 1 {
            return Err(ValidationError::new("entry-duration-range"));
        }
        Ok(minutes)
    }
}

/// One day of a monthly statement.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct StatementDay {
    pub date: String,
    pub target_minutes: i64,
    /// Counted hours (submitted weeks; approved ones when approval is on).
    pub worked_minutes: i64,
    /// Public holiday id (`christmas_day`), if any.
    pub holiday: Option<String>,
    /// Absence kind, if any, and whether it's half a day.
    pub absence: Option<String>,
    pub half_day: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct StatementLine {
    pub key: String,
    pub label: String,
    pub minutes: i64,
}

/// A month of one employee: worked hours, and pay (hourly) or target,
/// overtime and balance (fixed). Kept unchanged once the month is closed.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Statement {
    pub user_id: i64,
    pub user_name: String,
    /// `YYYY-MM`.
    pub month: String,
    pub closed: bool,
    pub closed_at: Option<String>,
    pub closed_by: Option<String>,
    /// The pay model at the month's end: `hourly`, `fixed`, or none.
    pub kind: Option<String>,
    pub currency: String,
    pub worked_minutes: i64,
    pub billable_minutes: i64,
    /// Hours in the month that don't count yet (open or waiting).
    pub pending_minutes: i64,
    pub by_project: Vec<StatementLine>,
    pub days: Vec<StatementDay>,
    // Hourly.
    pub pay_cents: Option<i64>,
    // Fixed.
    pub salary_cents: Option<i64>,
    pub target_minutes: i64,
    /// Worked minus target.
    pub difference_minutes: i64,
    /// The difference after the cap.
    pub counted_minutes: i64,
    pub cap_minutes: Option<i64>,
    pub paid_out_minutes: i64,
    pub opening_balance_minutes: i64,
    pub closing_balance_minutes: i64,
    pub vacation_days: f64,
    pub sick_days: f64,
    pub overtime_off_days: f64,
    pub other_days: f64,
    pub holidays: i64,
    /// Admins and `time.pay.read` only: rate, or salary ÷ target hours.
    pub cost_per_hour_cents: Option<i64>,
}

/// One person's pay summary for the team page.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TeamMember {
    pub user_id: i64,
    pub user_name: String,
    pub model: Option<PayModel>,
    /// Through the given month (fixed).
    pub balance_minutes: Option<i64>,
    pub last_closed: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CloseMonth {
    /// Close although hours in the month don't count yet.
    #[serde(default)]
    pub force: bool,
}

/// `YYYY-MM`.
pub fn check_month(m: &str) -> Result<(), ValidationError> {
    if m.len() == 7 && check_date(&format!("{m}-01")).is_ok() {
        Ok(())
    } else {
        Err(ValidationError::new("month-invalid"))
    }
}

/// An amount as typed (`45`, `45,50`, `3.200,00`, `3,200.00`) in cents.
pub fn parse_amount(input: &str) -> Result<i64, ValidationError> {
    let err = || ValidationError::new("amount-invalid");
    let s: String = input.trim().chars().filter(|c| !c.is_whitespace() && *c != '€').collect();
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') {
        return Err(err());
    }
    // The last separator followed by one or two digits is the decimal one.
    let (whole, frac) = match s.rfind(['.', ',']) {
        Some(i) if s.len() - i - 1 <= 2 => (&s[..i], &s[i + 1..]),
        _ => (s.as_str(), ""),
    };
    let whole: String = whole.chars().filter(|c| c.is_ascii_digit()).collect();
    let whole: i64 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| err())? };
    let cents = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().map_err(|_| err())? * 10,
        _ => frac.parse::<i64>().map_err(|_| err())?,
    };
    whole.checked_mul(100).and_then(|w| w.checked_add(cents)).ok_or_else(err)
}

/// Cents as `1.234,50` (de) or `1,234.50` (en), without the currency.
pub fn format_amount(cents: i64, german: bool) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let c = cents.abs();
    let whole = (c / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(if german { '.' } else { ',' });
        }
        grouped.push(ch);
    }
    format!("{sign}{grouped}{}{:02}", if german { ',' } else { '.' }, c % 100)
}

/// Signed minutes as `+1:30` / `-0:45`.
pub fn format_balance(minutes: i64) -> String {
    let sign = if minutes < 0 { "-" } else { "+" };
    format!("{sign}{}", format_minutes(minutes.abs()))
}

// ---- Working time (plan step 3) ----

/// Working-time warning codes (ArbZG). They warn, never block: the law
/// has exceptions (§§ 7, 10) the app can't know about.
pub const WORKTIME_WARNINGS: [&str; 9] = [
    "wt-over-10h",
    "wt-break-30",
    "wt-break-45",
    "wt-over-6h-straight",
    "wt-rest-11h",
    "wt-sunday",
    "wt-holiday",
    "wt-overlap",
    "wt-breaks-unknown",
];

/// One day of the working-time sheet, from all recorded entries
/// (whatever their status: working time is what was worked).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct WorkDay {
    /// `YYYY-MM-DD`.
    pub date: String,
    /// First start and last end, `HH:MM`, from the timed entries. The end
    /// can lie past midnight (`25:30`).
    pub start: Option<String>,
    pub end: Option<String>,
    pub worked_minutes: i64,
    /// Gaps of 15 minutes or more between timed entries (§ 4 ArbZG).
    pub break_minutes: i64,
    /// Minutes of entries without start and end.
    pub untimed_minutes: i64,
    /// Minutes since the previous day's last end, when both are timed.
    pub rest_minutes: Option<i64>,
    /// Public holiday id, if the day is one in the person's state.
    pub holiday: Option<String>,
    /// Codes from `WORKTIME_WARNINGS`.
    pub warnings: Vec<String>,
}

/// A person's month of working time.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct WorkSheet {
    pub user_id: i64,
    pub user_name: String,
    /// `YYYY-MM`.
    pub month: String,
    pub worked_minutes: i64,
    /// Days with at least one warning.
    pub warning_days: i64,
    /// Every day of the month.
    pub days: Vec<WorkDay>,
}

// ---- Validation ----

/// A validation failure with a stable code (same shape as in the other
/// contract crates; the ftl key equals the code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub code: &'static str,
    pub args: Vec<(String, String)>,
}

impl ValidationError {
    pub fn new(code: &'static str) -> Self {
        Self { code, args: Vec::new() }
    }

    pub fn arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.push((name.to_string(), value.into()));
        self
    }
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)
    }
}

impl std::error::Error for ValidationError {}

/// A real calendar date, `YYYY-MM-DD`.
pub fn check_date(d: &str) -> Result<(), ValidationError> {
    let b = d.as_bytes();
    let ok = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && d.chars().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && (1..=days_in_month(&d[..4], &d[5..7])).contains(&d[8..10].parse::<u32>().unwrap_or(0));
    if ok {
        Ok(())
    } else {
        Err(ValidationError::new("date-invalid"))
    }
}

/// Days of a month given as digits; 0 for a month that doesn't exist.
fn days_in_month(year: &str, month: &str) -> u32 {
    let year: u32 = year.parse().unwrap_or(1);
    match month {
        "01" | "03" | "05" | "07" | "08" | "10" | "12" => 31,
        "04" | "06" | "09" | "11" => 30,
        "02" if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        "02" => 28,
        _ => 0,
    }
}

/// `HH:MM` (or `H:MM`) as minutes of the day.
pub fn parse_clock(s: &str) -> Result<i64, ValidationError> {
    let err = || ValidationError::new("time-invalid");
    let (h, m) = s.trim().split_once(':').ok_or_else(err)?;
    let (h, m): (i64, i64) = (h.parse().map_err(|_| err())?, m.parse().map_err(|_| err())?);
    if (0..24).contains(&h) && (0..60).contains(&m) && s.trim().len() <= 5 {
        Ok(h * 60 + m)
    } else {
        Err(err())
    }
}

/// Minutes of the day as `HH:MM`.
pub fn format_clock(minutes: i64) -> String {
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

/// A duration as people type it: `1:30`, `1,5` / `1.5` (hours), `90m`,
/// `2h`, `2h 15m`, `2h15`. A plain number is hours.
pub fn parse_duration(input: &str) -> Result<i64, ValidationError> {
    let err = || ValidationError::new("duration-invalid");
    let s: String = input.trim().to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() {
        return Err(err());
    }
    if let Some((h, m)) = s.split_once(':') {
        let h: i64 = if h.is_empty() { 0 } else { h.parse().map_err(|_| err())? };
        let m: i64 = m.parse().map_err(|_| err())?;
        if !(0..60).contains(&m) || h < 0 {
            return Err(err());
        }
        return Ok(h * 60 + m);
    }
    let hours = |n: &str| -> Result<f64, ValidationError> { n.replace(',', ".").parse::<f64>().map_err(|_| err()) };
    let total = if let Some((h, rest)) = s.split_once('h') {
        let mut t = hours(h)? * 60.0;
        let rest = rest.trim_end_matches("min").trim_end_matches('m');
        if !rest.is_empty() {
            t += rest.parse::<f64>().map_err(|_| err())?;
        }
        t
    } else if let Some(m) = s.strip_suffix("min").or_else(|| s.strip_suffix('m')) {
        hours(m)?
    } else {
        hours(&s)? * 60.0
    };
    if !total.is_finite() || total < 0.0 {
        return Err(err());
    }
    Ok(total.round() as i64)
}

/// Minutes as `H:MM` (`90` → `1:30`), the way the grid shows them.
pub fn format_minutes(minutes: i64) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_real_days() {
        for ok in ["2026-12-31", "2028-02-29", "2000-02-29"] {
            assert!(check_date(ok).is_ok(), "{ok}");
        }
        for bad in ["2026-02-29", "2100-02-29", "2026-04-31", "2026-13-01", "2026-00-10", "2026-01-00", "2026-1-1", "", "2026-01-1ä"] {
            assert!(check_date(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn durations_as_people_type_them() {
        for (input, minutes) in [
            ("1:30", 90),
            ("0:45", 45),
            (":15", 15),
            ("1,5", 90),
            ("1.5", 90),
            ("2", 120),
            ("0.25", 15),
            ("90m", 90),
            ("90 min", 90),
            ("2h", 120),
            ("2h 15m", 135),
            ("2h15", 135),
            ("1,5h", 90),
            (" 3 ", 180),
        ] {
            assert_eq!(parse_duration(input), Ok(minutes), "{input}");
        }
        for bad in ["", "abc", "1:75", "h", "-1", "1:x"] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
        assert_eq!(format_minutes(135), "2:15");
    }

    #[test]
    fn entry_lengths() {
        let mut e = EntryInput { date: "2026-12-14".into(), duration: Some("1:30".into()), ..Default::default() };
        assert_eq!(e.resolve_minutes(), Ok(90));
        e.duration = None;
        assert_eq!(e.resolve_minutes().unwrap_err().code, "entry-duration-required");
        e.start_time = Some("08:00".into());
        e.end_time = Some("12:15".into());
        assert_eq!(e.resolve_minutes(), Ok(255));
        e.end_time = Some("01:00".into());
        assert_eq!(e.resolve_minutes(), Ok(17 * 60), "past midnight");
        e.end_time = None;
        assert_eq!(e.resolve_minutes().unwrap_err().code, "entry-times-both");
        e.start_time = None;
        e.minutes = Some(0);
        assert_eq!(e.resolve_minutes().unwrap_err().code, "entry-duration-range");
        e.minutes = Some(30);
        e.date = "2026-13-01".into();
        assert_eq!(e.resolve_minutes().unwrap_err().code, "date-invalid");
        assert_eq!(parse_clock("7:05"), Ok(425));
        assert!(parse_clock("24:00").is_err());
        assert_eq!(format_clock(425), "07:05");
    }

    #[test]
    fn amounts_and_pay_models() {
        for (input, cents) in [
            ("45", 4500),
            ("45,5", 4550),
            ("45,50", 4550),
            ("3.200,00", 320000),
            ("3,200.00", 320000),
            ("3.200", 320000),
            ("0,99", 99),
            ("1 234,56 €", 123456),
        ] {
            assert_eq!(parse_amount(input), Ok(cents), "{input}");
        }
        for bad in ["", "abc", "-5", "1,2,3x"] {
            assert!(parse_amount(bad).is_err(), "{bad}");
        }
        assert_eq!((format_amount(320050, true), format_amount(320050, false)), ("3.200,50".to_string(), "3,200.50".to_string()));
        assert_eq!((format_balance(90), format_balance(-45)), ("+1:30".to_string(), "-0:45".to_string()));
        let mut m = PayModelInput {
            user_id: 1,
            valid_from: "2026-01-01".into(),
            kind: "fixed".into(),
            currency: "EUR".into(),
            monthly_salary_cents: Some(400000),
            weekly_minutes: Some(2400),
            working_days: "12345".into(),
            ..Default::default()
        };
        assert_eq!(m.validate(), Ok(()));
        m.working_days = "1135".into();
        assert_eq!(m.validate().unwrap_err().code, "pay-days-invalid");
        m.working_days = "135".into();
        m.state = "XX".into();
        assert_eq!(m.validate().unwrap_err().code, "pay-state-invalid");
        m.state = "BY".into();
        m.weekly_minutes = None;
        assert_eq!(m.validate().unwrap_err().code, "pay-hours-required");
        m.kind = "hourly".into();
        assert_eq!(m.validate().unwrap_err().code, "pay-rate-required");
        assert!(check_month("2026-12").is_ok() && check_month("2026-13").is_err() && check_month("2026-1").is_err());
    }
}

/// `GET /api/v1/billable`: approved, billable entries not yet billed,
/// for customer billing (tiny-orders, plan customer-billing.md B9).
/// A customer (`crm_company_id`, ADR 38 step 4: the project's customer
/// or the entry's own company) or a project is required; both narrow
/// to that project's hours for that customer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct BillableParams {
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub project_id: Option<i64>,
    /// `YYYY-MM-DD`, inclusive; both optional.
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
}

/// One billable entry, with names and the customer it counts for.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BillableEntry {
    #[serde(flatten)]
    pub entry: EntryView,
    pub customer_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Billable {
    pub entries: Vec<BillableEntry>,
    pub minutes: i64,
}

/// `POST /api/v1/entries/mark-billed`: all or nothing. Every entry
/// must be approved, billable and not billed yet; entries already
/// billed on the same invoice count as done, so a retry is harmless.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MarkBilled {
    pub invoice_id: i64,
    pub entry_ids: Vec<i64>,
}

/// `POST /api/v1/entries/unbill`: gives an invoice's entries back
/// (draft deleted), or only `entry_ids` of it (lines removed).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Unbill {
    pub invoice_id: i64,
    #[serde(default)]
    pub entry_ids: Option<Vec<i64>>,
}

/// What `mark-billed` or `unbill` changed.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct BillingResult {
    pub entries: i64,
    pub minutes: i64,
}
