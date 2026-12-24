//! Web UI: View models (plain strings keep the templates simple).

use super::*;

// ---- View models (plain strings keep the templates simple) ----

pub(super) struct ProjectRow {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) status: String,
    pub(super) task_count: i64,
    pub(super) created_at: String,
    pub(super) next: String,
    /// Restricted to groups (lock icon, ADR 37).
    pub(super) restricted: bool,
    /// Edit and delete: members, not guests.
    pub(super) can_manage: bool,
}

impl ProjectRow {
    pub(super) fn from_project(p: db::ProjectWithTaskCount, r: &Reader, next: &str, fmt: &Fmt) -> Self {
        Self {
            restricted: r.is_restricted(p.id),
            can_manage: !r.is_guest(),
            id: p.id,
            name: p.name,
            status: p.status,
            task_count: p.task_count,
            created_at: fmt.datetime(&p.created_at),
            next: next.to_string(),
        }
    }
}

pub(super) struct GroupOption {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) checked: bool,
}

/// A project's access, for its header and the access menu.
#[derive(Default)]
pub(super) struct AccessView {
    /// Members and admins change access; guests don't.
    pub(super) is_member: bool,
    /// The restriction as group names ("" = open).
    pub(super) restricted_to: String,
    pub(super) groups: Vec<GroupOption>,
    /// tiny-auth's group directory couldn't be read (dev mode, outage).
    pub(super) directory_missing: bool,
}

pub(super) struct TaskRow {
    pub(super) id: i64,
    pub(super) title: String,
    /// Project name, or "—".
    pub(super) project: String,
    pub(super) priority: String,
    /// Due date, or "—".
    pub(super) due: String,
    pub(super) status: String,
    pub(super) crm_contact: String,
    pub(super) crm_deal: String,
    /// Whether CRM columns are shown (false when tiny-crm is down).
    pub(super) show_crm: bool,
    pub(super) next: String,
    /// Guests don't delete tasks.
    pub(super) can_delete: bool,
}

impl TaskRow {
    pub(super) fn from_task(t: TaskWithCrm, projects: &[Project], next: &str, show_crm: bool, can_delete: bool, fmt: &Fmt) -> Self {
        let project =
            t.project_id.and_then(|pid| projects.iter().find(|p| p.id == pid)).map(|p| p.name.clone()).unwrap_or_else(|| "—".to_string());
        Self {
            id: t.id,
            title: t.title,
            project,
            priority: t.priority,
            // A plain date (no time), so it is formatted without a tz shift.
            due: t.due_date.map(|d| fmt.date(&d)).unwrap_or_else(|| "—".to_string()),
            status: t.status,
            crm_contact: t.crm_contact_name.unwrap_or_default(),
            crm_deal: t.crm_deal_title.unwrap_or_default(),
            show_crm,
            next: next.to_string(),
            can_delete,
        }
    }
}

/// A CRM contact as a form-picker option (label precomputed so
/// templates never deal with Options).
pub(super) struct CrmContactOption {
    pub(super) id: i64,
    pub(super) label: String,
}

impl From<ContactWithCompany> for CrmContactOption {
    fn from(c: ContactWithCompany) -> Self {
        let label = match &c.company_name {
            Some(company) if !company.is_empty() => format!("{} ({})", c.name, company),
            _ => c.name,
        };
        Self { id: c.id, label }
    }
}

pub(super) struct CrmDealOption {
    pub(super) id: i64,
    pub(super) label: String,
}

impl From<Deal> for CrmDealOption {
    fn from(d: Deal) -> Self {
        Self { id: d.id, label: d.title }
    }
}
