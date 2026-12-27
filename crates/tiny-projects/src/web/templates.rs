//! Web UI: Templates.

use super::*;

// ---- Templates ----

#[derive(Template)]
#[template(path = "dashboard.html")]
pub(super) struct DashboardTemplate {
    pub(super) tr: Tr,
    pub(super) stats: Stats,
    pub(super) overdue: Vec<TaskRow>,
    pub(super) has_overdue: bool,
    pub(super) crm_up: bool,
}

#[derive(Template)]
#[template(path = "projects.html")]
pub(super) struct ProjectsTemplate {
    pub(super) tr: Tr,
    pub(super) projects: Vec<ProjectRow>,
    pub(super) is_member: bool,
}

#[derive(Template)]
#[template(path = "project_detail.html")]
pub(super) struct ProjectDetailTemplate {
    pub(super) tr: Tr,
    pub(super) project: Project,
    pub(super) has_description: bool,
    pub(super) tasks: Vec<TaskRow>,
    pub(super) crm_up: bool,
    pub(super) access: AccessView,
    /// The customer's name, when the project has one and the CRM answers.
    pub(super) customer: String,
    /// The hour budget, `H:MM`, or empty.
    pub(super) budget: String,
}

#[derive(Template)]
#[template(path = "tasks.html")]
pub(super) struct TasksTemplate {
    pub(super) tr: Tr,
    pub(super) tasks: Vec<TaskRow>,
    pub(super) crm_up: bool,
    /// Current status filter ("" = all), for the filter tabs.
    /// This page with its filter, to come back to.
    pub(super) next: String,
    pub(super) status_filter: String,
}

/// Context shared by the task edit modal, the full edit page and the
/// form partial they both include.
pub(super) struct TaskEditForm {
    /// Form target: `/tasks/new` or `/tasks/{{id}}/edit`.
    pub(super) action: String,
    /// `projects:task:{id}` for the attachments panel; empty for a new task.
    pub(super) attachments_target: String,
    pub(super) heading: String,
    pub(super) submit_label: String,
    pub(super) title: String,
    pub(super) project_options: Vec<SelectOption>,
    pub(super) status_options: Vec<SelectOption>,
    pub(super) priority_options: Vec<SelectOption>,
    pub(super) due_date: String,
    pub(super) notes: String,
    pub(super) contact_options: Vec<SelectOption>,
    pub(super) deal_options: Vec<SelectOption>,
    /// Whether the CRM pickers are shown (false when tiny-crm is down).
    pub(super) crm_up: bool,
    /// Current link ids, rendered as hidden inputs when the CRM is down
    /// so saving the form never silently clears existing links.
    pub(super) crm_contact_id: String,
    pub(super) crm_deal_id: String,
    pub(super) next: String,
    pub(super) cancel_url: String,
    pub(super) in_modal: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
}

#[derive(Template)]
#[template(path = "_task_edit_modal.html")]
pub(super) struct TaskEditModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: TaskEditForm,
}

#[derive(Template)]
#[template(path = "task_edit.html")]
pub(super) struct TaskEditPageTemplate {
    pub(super) tr: Tr,
    pub(super) form: TaskEditForm,
}

/// Context for the project edit modal / page.
pub(super) struct ProjectEditForm {
    /// Form target: `/projects/new` or `/projects/{{id}}/edit`.
    pub(super) action: String,
    pub(super) heading: String,
    pub(super) submit_label: String,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) status_options: Vec<SelectOption>,
    /// Customer picker (CRM companies); empty when the CRM is down.
    pub(super) customer_options: Vec<SelectOption>,
    pub(super) budget: String,
    pub(super) next: String,
    pub(super) cancel_url: String,
    pub(super) in_modal: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
}

#[derive(Template)]
#[template(path = "_project_edit_modal.html")]
pub(super) struct ProjectEditModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: ProjectEditForm,
}

#[derive(Template)]
#[template(path = "project_edit.html")]
pub(super) struct ProjectEditPageTemplate {
    pub(super) tr: Tr,
    pub(super) form: ProjectEditForm,
}
