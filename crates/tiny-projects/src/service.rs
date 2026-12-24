//! Writes that need more than one query or a permission rule.

use tiny_auth_client::Caller;
use tiny_core::error::AppError;
use tiny_projects_api::Project;

use crate::access::Reader;
use crate::{db, AppState};

/// Why changing access was refused.
pub enum AccessError {
    /// Not found, not allowed, a database error.
    App(AppError),
    /// A refused request, with a stable code and its arguments.
    Code(&'static str, Vec<(String, String)>),
}

impl From<sqlx::Error> for AccessError {
    fn from(e: sqlx::Error) -> Self {
        AccessError::App(e.into())
    }
}

impl From<AppError> for AccessError {
    fn from(e: AppError) -> Self {
        AccessError::App(e)
    }
}

/// Restrict a project and its tasks to `groups` (empty: open it to
/// every member). Admins may set anything; members only on projects
/// they see, keeping one of their own groups; guests never.
pub async fn set_access(state: &AppState, by: &Caller, id: i64, groups: &[i64]) -> Result<Project, AccessError> {
    let r = Reader::new(&state.pool, Some(by)).await?;
    r.check_project(id)?;
    if by.is_guest() || matches!(by, Caller::Public) {
        return Err(AccessError::App(AppError::Forbidden("guests can't change access".into())));
    }
    let mut groups: Vec<i64> = groups.iter().copied().filter(|g| *g > 0).collect();
    groups.sort_unstable();
    groups.dedup();
    if !r.sees_all() && !groups.is_empty() && !groups.iter().any(|g| by.groups().contains(g)) {
        return Err(AccessError::Code("access-keep-own-group", Vec::new()));
    }
    if let Ok(Some(known)) = state.auth.list_groups().await {
        if let Some(unknown) = groups.iter().find(|g| !known.iter().any(|k| k.id == **g)) {
            return Err(AccessError::Code("access-group-unknown", vec![("id".into(), unknown.to_string())]));
        }
    }
    db::set_project_groups(&state.pool, id, &groups).await?;
    tracing::info!(target: "audit", log = "audit", event = "record.access_changed", app = "projects", kind = "project", id, groups = ?groups, by = %by.label());
    Ok(Reader::new(&state.pool, Some(by)).await?.get_project(id).await?)
}

/// Delete a project. Tasks of an open project stay, without a project;
/// tasks of a restricted one go with it, so they don't turn visible to
/// everyone.
pub async fn delete_project(state: &AppState, r: &Reader, id: i64) -> Result<(), sqlx::Error> {
    if r.is_restricted(id) {
        db::delete_project_and_tasks(&state.pool, id).await
    } else {
        db::delete_project(&state.pool, id).await
    }
}
