//! Server-rendered web UI: Askama templates, enhanced with HTMX.
//! Every form also works without JavaScript (plain POST + redirect);
//! HTMX requests get small HTML partials back instead.
//!
//! Task forms include pickers populated live from tiny-crm (via
//! `CrmLink`); when the CRM is unreachable the pickers are empty and
//! the page says so.

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;

use crate::access::Reader;
use crate::api::{caller, reader, require_member, CallerExt};
use crate::db;
use crate::i18n::tr;
use crate::AppState;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;
use tiny_crm_client::api::{ContactWithCompany, Deal};
use tiny_projects_api::*;

mod actions;
mod common;
mod create;
mod forms;
mod modals;
mod pages;
mod templates;
mod views;

use actions::*;
use common::*;
use create::*;
use forms::*;
use modals::*;
use pages::*;
use templates::*;
use views::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(dashboard))
        .route("/search", get(search_page))
        .route("/projects", get(projects_page))
        .route("/projects/new", get(new_project).post(create_project_web))
        .route("/projects/{id}", get(project_detail))
        .route("/projects/{id}/edit", get(edit_project).post(save_project_edit))
        .route("/web/projects/{id}/delete", post(delete_project_web))
        .route("/projects/{id}/access", post(set_access_web))
        .route("/tasks", get(tasks_page))
        .route("/tasks/{id}/edit", get(edit_task).post(save_task_edit))
        .route("/tasks/new", get(new_task).post(create_task_web))
        .route("/web/tasks/{id}/delete", post(delete_task_web))
        .route("/web/tasks/{id}/status", post(set_task_status))
        .route("/web/modal/close", get(modal_close))
}

// ---- Template rendering ----

struct HtmlTemplate<T>(T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.get("HX-Request").and_then(|v| v.to_str().ok()).map(|v| v == "true").unwrap_or(false)
}

/// Only allow local paths as redirect targets (no open redirects).
fn safe_next(next: &Option<String>) -> String {
    next.as_deref().filter(|n| tiny_core::security::is_safe_relative_path(n)).unwrap_or("/tasks").to_string()
}

fn parse_optional_id(value: &Option<String>) -> Option<i64> {
    value.as_deref().filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse::<i64>().ok())
}

// ---- Shared helpers ----

/// The customer field: `Some(None)` clears it, `Some(Some(id))` sets it,
/// `None` (not a number) leaves it as it was.
fn parse_customer(text: &str) -> Option<Option<i64>> {
    let t = text.trim();
    if t.is_empty() {
        Some(None)
    } else {
        t.parse::<i64>().ok().map(Some)
    }
}

/// Fetch CRM picker options; returns (contacts, deals, crm_up).
///
/// When the CRM is unavailable, no picker fetches are attempted (no
/// timeout stall) and callers hide the CRM fields entirely. The same
/// goes for guests: the CRM is closed to them (ADR 37), and the lists
/// are read with the stack secret.
async fn crm_pickers(state: &AppState, r: &Reader) -> (Vec<CrmContactOption>, Vec<CrmDealOption>, bool) {
    if !crm_shown(state, r).await {
        return (Vec::new(), Vec::new(), false);
    }
    let (contacts, deals, up) = match state.crm.contacts().await {
        Ok(contacts) => {
            let deals = state.crm.deals().await.unwrap_or_else(|e| {
                tracing::warn!("tiny-crm deal picker failed: {e}");
                Vec::new()
            });
            (contacts, deals, true)
        }
        Err(e) => {
            tracing::warn!("tiny-crm unreachable, pickers hidden: {e}");
            (Vec::new(), Vec::new(), false)
        }
    };
    (contacts.into_iter().map(CrmContactOption::from).collect(), deals.into_iter().map(CrmDealOption::from).collect(), up)
}

/// Whether CRM columns, pickers and names are shown: the CRM answers
/// and the reader is not a guest.
async fn crm_shown(state: &AppState, r: &Reader) -> bool {
    !r.is_guest() && state.crm.is_available().await
}

async fn build_task_rows(state: &AppState, r: &Reader, tasks: Vec<TaskWithCrm>, next: &str, fmt: &Fmt) -> AppResult<Vec<TaskRow>> {
    let projects = r.list_projects().await?;
    let show_crm = crm_shown(state, r).await;
    let can_delete = !r.is_guest();
    Ok(tasks.into_iter().map(|t| TaskRow::from_task(t, &projects, next, show_crm, can_delete, fmt)).collect())
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
struct SearchTemplate {
    tr: Tr,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(headers: HeaderMap, Query(q): Query<tiny_ui::search::SearchQuery>) -> HtmlTemplate<SearchTemplate> {
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    HtmlTemplate(SearchTemplate { tr: tr(&headers), q: q.q, results })
}

#[cfg(test)]
mod safe_next_tests {
    use super::safe_next;

    #[test]
    fn only_local_paths_are_redirect_targets() {
        for bad in ["/\\evil.example", "//evil.example", "/a\nb", "https://evil.example"] {
            assert_eq!(safe_next(&Some(bad.to_string())), "/tasks", "{bad:?}");
        }
        assert_eq!(safe_next(&Some("/list?status=open&page=2".to_string())), "/list?status=open&page=2");
        assert_eq!(safe_next(&None), "/tasks");
    }
}
