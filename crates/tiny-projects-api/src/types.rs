//! Domain and API types for tiny-projects.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub status: String,
    pub created_at: String,
    /// Groups the project is restricted to (empty: every member sees
    /// it). Its tasks follow the project (ADR 37).
    #[sqlx(skip)]
    #[serde(default)]
    pub group_ids: Vec<i64>,
    /// The customer: a tiny-crm company id (loose, ADR 5). Hours booked
    /// on the project count for it (plan time-tracking.md step 4).
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    /// Hour budget in minutes; tiny-time warns at 80 % and 100 %.
    #[serde(default)]
    pub budget_minutes: Option<i64>,
}

/// Body of `PUT /api/v1/projects/{id}/access`: restrict a project and
/// its tasks to these groups (`[]` lifts the restriction).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ProjectAccess {
    pub group_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Task {
    pub id: i64,
    pub project_id: Option<i64>,
    pub title: String,
    pub status: String,
    pub priority: String,
    /// Optional due date, `YYYY-MM-DD`.
    pub due_date: Option<String>,
    pub notes: String,
    /// Loose reference to a contact in tiny-crm (separate app/database).
    pub crm_contact_id: Option<i64>,
    /// Loose reference to a deal in tiny-crm (separate app/database).
    pub crm_deal_id: Option<i64>,
    pub created_at: String,
}

/// A task enriched with display names resolved from tiny-crm at read time.
/// Names are `None` when the task has no CRM link, or when tiny-crm was
/// unreachable (the link id is still present).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TaskWithCrm {
    pub id: i64,
    pub project_id: Option<i64>,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub due_date: Option<String>,
    pub notes: String,
    pub crm_contact_id: Option<i64>,
    pub crm_contact_name: Option<String>,
    pub crm_deal_id: Option<i64>,
    pub crm_deal_title: Option<String>,
    pub created_at: String,
}

impl From<Task> for TaskWithCrm {
    fn from(t: Task) -> Self {
        Self {
            id: t.id,
            project_id: t.project_id,
            title: t.title,
            status: t.status,
            priority: t.priority,
            due_date: t.due_date,
            notes: t.notes,
            crm_contact_id: t.crm_contact_id,
            crm_contact_name: None,
            crm_deal_id: t.crm_deal_id,
            crm_deal_title: None,
            created_at: t.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Stats {
    pub projects_active: i64,
    pub projects_archived: i64,
    pub tasks_todo: i64,
    pub tasks_doing: i64,
    pub tasks_done: i64,
    pub tasks_overdue: i64,
}

// ---- Input types (API / web forms / MCP tool arguments) ----

/// A validation failure with a stable machine-readable `code` and
/// interpolation `args`. Each contract crate carries its own copy
/// (ADR 4 dependency rule); the shape is identical across crates so
/// apps render them uniformly via `Tr::t_code`. The ftl key equals
/// the code exactly; apps without a translation fall back to English.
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreateProject {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The customer, a tiny-crm company id.
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    /// Hour budget in minutes.
    #[serde(default)]
    pub budget_minutes: Option<i64>,
}

impl CreateProject {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        check_budget(self.budget_minutes)
    }
}

fn check_budget(budget: Option<i64>) -> Result<(), ValidationError> {
    match budget {
        Some(m) if !(0..=10_000_000).contains(&m) => Err(ValidationError::new("budget-invalid")),
        _ => Ok(()),
    }
}

/// An hour budget as typed: `120`, `120,5`, `120.5`, `80:30`; empty is
/// none. Minutes, or the `budget-invalid` code.
pub fn parse_budget(text: &str) -> Result<Option<i64>, ValidationError> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let bad = || ValidationError::new("budget-invalid");
    let minutes = if let Some((h, m)) = t.split_once(':') {
        let (h, m): (i64, i64) = (h.trim().parse().map_err(|_| bad())?, m.trim().parse().map_err(|_| bad())?);
        if !(0..60).contains(&m) {
            return Err(bad());
        }
        h * 60 + m
    } else {
        let hours: f64 = t.replace(',', ".").parse().map_err(|_| bad())?;
        if !hours.is_finite() {
            return Err(bad());
        }
        (hours * 60.0).round() as i64
    };
    check_budget(Some(minutes))?;
    Ok(Some(minutes))
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateTask {
    pub title: String,
    pub project_id: Option<i64>,
    #[serde(default = "default_task_status")]
    pub status: String,
    #[serde(default = "default_priority")]
    pub priority: String,
    /// Optional due date, `YYYY-MM-DD`.
    pub due_date: Option<String>,
    #[serde(default)]
    pub notes: String,
    /// Optional link to a tiny-crm contact.
    pub crm_contact_id: Option<i64>,
    /// Optional link to a tiny-crm deal.
    pub crm_deal_id: Option<i64>,
}

fn default_task_status() -> String {
    "todo".to_string()
}

fn default_priority() -> String {
    "normal".to_string()
}

impl CreateTask {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_task_fields(&self.title, &self.status, &self.priority, &self.due_date)
    }
}

fn validate_task_fields(title: &str, status: &str, priority: &str, due_date: &Option<String>) -> Result<(), ValidationError> {
    if title.trim().is_empty() {
        return Err(ValidationError::new("title-required"));
    }
    if !TASK_STATUSES.contains(&status) {
        return Err(ValidationError::new("status-invalid").arg("allowed", TASK_STATUSES.join(", ")));
    }
    if !TASK_PRIORITIES.contains(&priority) {
        return Err(ValidationError::new("priority-invalid").arg("allowed", TASK_PRIORITIES.join(", ")));
    }
    if let Some(d) = due_date {
        if !is_valid_date(d) {
            return Err(ValidationError::new("due-date-invalid"));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateTaskStatus {
    pub status: String,
}

impl UpdateTaskStatus {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !TASK_STATUSES.contains(&self.status.as_str()) {
            return Err(ValidationError::new("status-invalid").arg("allowed", TASK_STATUSES.join(", ")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
pub struct ListTasksParams {
    /// Optional filter: "todo", "doing" or "done".
    pub status: Option<String>,
    /// Optional filter by project id.
    pub project_id: Option<i64>,
    /// Optional filter: tasks linked to this tiny-crm contact.
    pub crm_contact_id: Option<i64>,
    /// Optional filter: tasks linked to this tiny-crm deal.
    pub crm_deal_id: Option<i64>,
}

impl ListTasksParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(s) = &self.status {
            if !TASK_STATUSES.contains(&s.as_str()) {
                return Err(ValidationError::new("status-invalid").arg("allowed", TASK_STATUSES.join(", ")));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TaskIdParam {
    pub task_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTaskStatusParams {
    pub task_id: i64,
    /// "todo", "doing" or "done".
    pub status: String,
}

impl SetTaskStatusParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !TASK_STATUSES.contains(&self.status.as_str()) {
            return Err(ValidationError::new("status-invalid").arg("allowed", TASK_STATUSES.join(", ")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProjectIdParam {
    pub project_id: i64,
}

/// A project together with its tasks (CRM-enriched).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProjectWithTasks {
    pub project: Project,
    pub tasks: Vec<TaskWithCrm>,
}

pub const PROJECT_STATUSES: [&str; 2] = ["active", "archived"];
pub const TASK_STATUSES: [&str; 3] = ["todo", "doing", "done"];
pub const TASK_PRIORITIES: [&str; 3] = ["low", "normal", "high"];

// ---- Update types (full-replace PUT payloads) ----

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateTask {
    pub title: String,
    pub project_id: Option<i64>,
    pub status: String,
    pub priority: String,
    pub due_date: Option<String>,
    pub notes: String,
    pub crm_contact_id: Option<i64>,
    pub crm_deal_id: Option<i64>,
}

impl From<&Task> for UpdateTask {
    fn from(t: &Task) -> Self {
        Self {
            title: t.title.clone(),
            project_id: t.project_id,
            status: t.status.clone(),
            priority: t.priority.clone(),
            due_date: t.due_date.clone(),
            notes: t.notes.clone(),
            crm_contact_id: t.crm_contact_id,
            crm_deal_id: t.crm_deal_id,
        }
    }
}

impl UpdateTask {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_task_fields(&self.title, &self.status, &self.priority, &self.due_date)
    }
}

/// A full update (PUT replaces): leaving out the customer or budget
/// clears them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateProject {
    pub name: String,
    pub description: String,
    pub status: String,
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub budget_minutes: Option<i64>,
}

impl From<&Project> for UpdateProject {
    fn from(p: &Project) -> Self {
        Self {
            name: p.name.clone(),
            description: p.description.clone(),
            status: p.status.clone(),
            crm_company_id: p.crm_company_id,
            budget_minutes: p.budget_minutes,
        }
    }
}

impl UpdateProject {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        if !PROJECT_STATUSES.contains(&self.status.as_str()) {
            return Err(ValidationError::new("status-invalid").arg("allowed", PROJECT_STATUSES.join(", ")));
        }
        check_budget(self.budget_minutes)
    }
}

/// Whether `s` is a real calendar date written `YYYY-MM-DD`, leap years
/// included; the same check as in tiny-orders-api. By hand, so the
/// contract stays free of a date dependency.
pub fn is_valid_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return false;
    }
    if !parts.iter().all(|p| p.bytes().all(|c| c.is_ascii_digit())) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>(), parts[2].parse::<u32>()) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_dates_are_real_days() {
        for ok in ["2027-01-31", "2028-02-29", "2000-02-29"] {
            assert!(is_valid_date(ok), "{ok}");
        }
        for bad in ["2027-02-30", "2027-02-29", "2100-02-29", "2027-04-31", "2027-13-01", "2027-01-00", "2027-1-31", "31.01.2027", ""] {
            assert!(!is_valid_date(bad), "{bad}");
        }
    }
}
