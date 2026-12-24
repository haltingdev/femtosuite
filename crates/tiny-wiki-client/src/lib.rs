//! Typed HTTP client for tiny-wiki's REST API (ADR 1, ADR 5).
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! use tiny_wiki_client::TinyWikiClient;
//! // Reads TINY_WIKI_URL (default: http://127.0.0.1:3005)
//! let wiki = TinyWikiClient::from_env();
//! let pages = wiki.backlinks("crm:contact:12").await?;
//! # Ok(())
//! # }
//! ```

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;
use tiny_core::search::{SearchParams, SearchResponse};
use tiny_wiki_api::*;

/// The API contract types, re-exported.
pub use tiny_wiki_api as api;

/// HTTP client for a tiny-wiki server. Cheap to clone.
#[derive(Clone)]
pub struct TinyWikiClient {
    http: HttpClient,
    base_url: String,
    token: Option<String>,
}

impl TinyWikiClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), token: None }
    }

    /// A client whose requests give up after `timeout`, for calls that
    /// must degrade instead of stalling the caller (ADR 6).
    pub fn with_timeout(base_url: impl Into<String>, timeout: std::time::Duration) -> Self {
        Self {
            http: HttpClient::builder().timeout(timeout).build().expect("build reqwest client"),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: None,
        }
    }

    /// `TINY_WIKI_URL` (default `http://127.0.0.1:3005`).
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_WIKI_URL", "http://127.0.0.1:3005"))
    }

    /// Send this bearer token with every request: the stack secret for
    /// machine calls (ADR 17), or a user's session token to act with
    /// that user's permissions.
    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    async fn send<T: serde::de::DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, ApiError> {
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        resp.json::<T>().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    pub async fn health(&self) -> Result<HealthResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/health"))).await
    }

    pub async fn list_pages(&self) -> Result<Vec<PageSummary>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/pages"))).await
    }

    pub async fn get_page(&self, id: i64) -> Result<Page, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/pages/{id}")))).await
    }

    pub async fn create_page(&self, input: &CreatePage) -> Result<Page, ApiError> {
        self.send(self.http.post(self.url("/api/v1/pages")).json(input)).await
    }

    /// Fails with status 409 when the page changed since `base_revision_id`.
    pub async fn update_page(&self, id: i64, input: &UpdatePage) -> Result<Page, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/pages/{id}"))).json(input)).await
    }

    pub async fn append_to_page(&self, id: i64, input: &AppendToPage) -> Result<Page, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/pages/{id}/append"))).json(input)).await
    }

    pub async fn list_revisions(&self, id: i64) -> Result<Vec<RevisionSummary>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/pages/{id}/revisions")))).await
    }

    pub async fn get_revision(&self, page_id: i64, revision_id: i64) -> Result<Revision, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/pages/{page_id}/revisions/{revision_id}")))).await
    }

    /// Pages that link to `target` (`app:kind:id`).
    pub async fn backlinks(&self, target: &str) -> Result<Vec<Backlink>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/backlinks")).query(&BacklinksParams { target: target.to_string() })).await
    }

    pub async fn search(&self, params: &SearchParams) -> Result<SearchResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/search")).query(params)).await
    }
}
