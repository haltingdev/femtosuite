//! The typed client itself.

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;
use tiny_projects_api::*;

/// HTTP client for a tiny-projects server.
///
/// Cheap to clone; shares one connection pool.
#[derive(Clone)]
pub struct TinyProjectsClient {
    http: HttpClient,
    base_url: String,
    stack_secret: Option<String>,
}

impl TinyProjectsClient {
    /// Create a client for the tiny-projects server at `base_url`
    /// (e.g. `http://127.0.0.1:3001`).
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), stack_secret: None }
    }

    /// Create a client with a request timeout. Useful when calling another
    /// suite app whose failure must not block the caller: a hung or slow
    /// server then degrades instead of stalling.
    pub fn with_timeout(base_url: impl Into<String>, timeout: std::time::Duration) -> Self {
        Self {
            http: HttpClient::builder().timeout(timeout).build().expect("build reqwest client"),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            stack_secret: None,
        }
    }

    /// Create a client configured from the environment:
    /// `TINY_PROJECTS_URL` (default `http://127.0.0.1:3001`).
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_PROJECTS_URL", "http://127.0.0.1:3001"))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    /// Require the stack secret on all requests (machine-to-machine
    /// inter-app calls within the stack, ADR 17). Applied by the app
    /// wrappers' `from_env` when `TINY_STACK_SECRET` is set.
    pub fn with_stack_secret(mut self, secret: impl Into<String>) -> Self {
        self.stack_secret = Some(secret.into());
        self
    }

    /// Call as a signed-in user (their session token), so tiny-projects
    /// answers with what that user sees (ADR 37). Replaces the stack
    /// secret on this client.
    pub fn with_user_token(mut self, token: impl Into<String>) -> Self {
        self.stack_secret = Some(token.into());
        self
    }

    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.stack_secret {
            Some(secret) => req.bearer_auth(secret),
            None => req,
        }
    }

    async fn send<T: serde::de::DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, ApiError> {
        let req = self.auth(req);
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        resp.json::<T>().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// For endpoints returning 204 No Content (deletes).
    async fn send_unit(&self, req: RequestBuilder) -> Result<(), ApiError> {
        let req = self.auth(req);
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        Ok(())
    }

    // ---- Meta ----

    pub async fn health(&self) -> Result<HealthResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/health"))).await
    }

    pub async fn stats(&self) -> Result<Stats, ApiError> {
        self.send(self.http.get(self.url("/api/v1/stats"))).await
    }

    // ---- Projects ----

    pub async fn list_projects(&self) -> Result<Vec<Project>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/projects"))).await
    }

    pub async fn get_project(&self, id: i64) -> Result<Project, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/projects/{id}")))).await
    }

    pub async fn create_project(&self, input: &CreateProject) -> Result<Project, ApiError> {
        self.send(self.http.post(self.url("/api/v1/projects")).json(input)).await
    }

    pub async fn list_project_tasks(&self, project_id: i64) -> Result<Vec<TaskWithCrm>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/projects/{project_id}/tasks")))).await
    }

    // ---- Tasks ----

    /// List tasks with optional filters (status, project, CRM links).
    pub async fn list_tasks(&self, params: &ListTasksParams) -> Result<Vec<TaskWithCrm>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/tasks")).query(params)).await
    }

    pub async fn get_task(&self, id: i64) -> Result<TaskWithCrm, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/tasks/{id}")))).await
    }

    pub async fn create_task(&self, input: &CreateTask) -> Result<TaskWithCrm, ApiError> {
        self.send(self.http.post(self.url("/api/v1/tasks")).json(input)).await
    }

    pub async fn set_task_status(&self, id: i64, status: &str) -> Result<TaskWithCrm, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/tasks/{id}/status"))).json(&UpdateTaskStatus { status: status.to_string() }))
            .await
    }

    // ---- Update / Delete ----

    pub async fn update_task(&self, id: i64, input: &UpdateTask) -> Result<TaskWithCrm, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/tasks/{id}"))).json(input)).await
    }

    pub async fn delete_task(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/tasks/{id}")))).await
    }

    pub async fn update_project(&self, id: i64, input: &UpdateProject) -> Result<Project, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/projects/{id}"))).json(input)).await
    }

    pub async fn delete_project(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/projects/{id}")))).await
    }
}
