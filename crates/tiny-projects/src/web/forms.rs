//! Web UI: Form inputs.

use super::*;

// ---- Form inputs ----

#[derive(Deserialize)]
pub(super) struct StatusForm {
    pub(super) status: String,
    pub(super) next: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct EditQuery {
    pub(super) edit: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct DeleteForm {
    pub(super) next: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct TaskEditInput {
    pub(super) title: String,
    pub(super) project_id: Option<String>,
    pub(super) status: String,
    pub(super) priority: String,
    pub(super) due_date: Option<String>,
    #[serde(default)]
    pub(super) notes: String,
    pub(super) crm_contact_id: Option<String>,
    pub(super) crm_deal_id: Option<String>,
    pub(super) next: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ProjectEditInput {
    pub(super) name: String,
    #[serde(default)]
    pub(super) description: String,
    pub(super) status: String,
    /// Customer: a CRM company id, or empty.
    #[serde(default)]
    pub(super) customer: String,
    /// Hour budget as typed (`120`, `120,5`, `80:30`), or empty.
    #[serde(default)]
    pub(super) budget: String,
    pub(super) next: Option<String>,
}
