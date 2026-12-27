//! Reverse interop: tiny-crm shows tasks from tiny-projects that link
//! back to CRM contacts and deals.
//!
//! Mirror of tiny-projects' `CrmLink`: loose id references stored on the
//! other app's side, resolved at read time through that app's REST API
//! (via `tiny-projects-client`), with short timeouts and graceful
//! degradation — when tiny-projects is unreachable, callers get an error
//! they can degrade on (empty list + logged warning) instead of a failed
//! request.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_core::http::ApiError;
use tiny_crm_api::LinkedTask;
use tiny_projects_client::api::ListTasksParams;
use tiny_projects_client::TinyProjectsClient;

/// How long an availability result is cached before re-checking, so a
/// down projects app never stalls page renders on repeated timeouts.
const AVAILABILITY_TTL: Duration = Duration::from_secs(5);

/// Link to a tiny-projects server.
#[derive(Clone)]
pub struct ProjectsLink {
    client: TinyProjectsClient,
    available: Arc<Mutex<Option<(Instant, bool)>>>,
}

impl ProjectsLink {
    /// Create a link to the tiny-projects server at `base_url`.
    /// Uses a short timeout so a hung projects app degrades, not stalls.
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            client: TinyProjectsClient::with_timeout(base_url, std::time::Duration::from_secs(2)),
            available: Arc::new(Mutex::new(None)),
        }
    }

    /// Whether tiny-projects is reachable right now (cached for a few
    /// seconds). Used by the web UI to hide projects-dependent sections
    /// (e.g. "Linked tasks") when the app is down.
    pub async fn is_available(&self) -> bool {
        if !tiny_core::features::on("projects") {
            return false;
        }
        if let Some((at, up)) = *self.available.lock().unwrap() {
            if at.elapsed() < AVAILABILITY_TTL {
                return up;
            }
        }
        let up = self.client.health().await.is_ok();
        *self.available.lock().unwrap() = Some((Instant::now(), up));
        up
    }

    /// Create a link configured from `TINY_PROJECTS_URL`
    /// (default `http://127.0.0.1:3001`).
    pub fn from_env() -> Self {
        let mut link = Self::new(tiny_core::config::service_url("TINY_PROJECTS_URL", "http://127.0.0.1:3001"));
        // Machine-to-machine inter-app calls authenticate with the
        // stack secret when auth is enabled (ADR 17).
        if let Some(secret) = tiny_core::config::stack_secret_from_env() {
            link.client = link.client.with_stack_secret(secret);
        }
        link
    }

    /// This link acting as the signed-in user whose session token the
    /// request carries, so tiny-projects answers with the tasks that
    /// user may see (ADR 37). Without a token (auth off, other apps)
    /// it stays as it is.
    pub fn as_user(&self, token: Option<String>) -> Self {
        let mut link = self.clone();
        if let Some(t) = token {
            link.client = link.client.with_user_token(t);
        }
        link
    }

    /// The link as the user of a request (session cookie or bearer).
    pub fn for_request(&self, headers: &axum::http::HeaderMap) -> Self {
        self.as_user(tiny_core::web::session_token(headers))
    }

    /// Tasks in tiny-projects linked to the given CRM contact.
    pub async fn tasks_for_contact(&self, contact_id: i64) -> Result<Vec<LinkedTask>, ApiError> {
        self.linked_tasks(ListTasksParams { crm_contact_id: Some(contact_id), ..Default::default() }).await
    }

    /// Tasks in tiny-projects linked to the given CRM deal.
    pub async fn tasks_for_deal(&self, deal_id: i64) -> Result<Vec<LinkedTask>, ApiError> {
        self.linked_tasks(ListTasksParams { crm_deal_id: Some(deal_id), ..Default::default() }).await
    }

    async fn linked_tasks(&self, params: ListTasksParams) -> Result<Vec<LinkedTask>, ApiError> {
        let tasks = self.client.list_tasks(&params).await?;
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        // Project names for display; degrade to None if the projects
        // list call fails (tasks themselves already arrived).
        let projects = self.client.list_projects().await.unwrap_or_else(|e| {
            tracing::warn!("tiny-projects project names unavailable: {e}");
            Vec::new()
        });
        Ok(tasks
            .into_iter()
            .map(|t| LinkedTask {
                task_id: t.id,
                title: t.title,
                status: t.status,
                priority: t.priority,
                project_name: t.project_id.and_then(|pid| projects.iter().find(|p| p.id == pid)).map(|p| p.name.clone()),
            })
            .collect())
    }
}
