//! Typed HTTP client for tiny-time's REST API (ADR 1, ADR 5, ADR 38).
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! use tiny_time_client::TinyTimeClient;
//! // Reads TINY_TIME_URL (default: http://127.0.0.1:3004)
//! let time = TinyTimeClient::from_env();
//! let mine = time.list_entries(&Default::default()).await?;
//! # Ok(())
//! # }
//! ```

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;
use tiny_time_api::*;

/// The API contract types, re-exported.
pub use tiny_time_api as api;

/// HTTP client for a tiny-time server. Cheap to clone.
#[derive(Clone)]
pub struct TinyTimeClient {
    http: HttpClient,
    base_url: String,
    token: Option<String>,
}

impl TinyTimeClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), token: None }
    }

    /// `TINY_TIME_URL` (default `http://127.0.0.1:3004`).
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_TIME_URL", "http://127.0.0.1:3004"))
    }

    /// Send this bearer token with every request: the stack secret for
    /// machine calls (ADR 17), or a user's session token.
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
        if status == reqwest::StatusCode::NO_CONTENT {
            return serde_json::from_str("null").map_err(|e| ApiError::Decode(e.to_string()));
        }
        resp.json::<T>().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    pub async fn health(&self) -> Result<HealthResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/health"))).await
    }

    pub async fn list_entries(&self, params: &ListEntriesParams) -> Result<Vec<EntryView>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/entries")).query(params)).await
    }

    pub async fn get_entry(&self, id: i64) -> Result<EntryView, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/entries/{id}")))).await
    }

    pub async fn create_entry(&self, input: &EntryInput) -> Result<Entry, ApiError> {
        self.send(self.http.post(self.url("/api/v1/entries")).json(input)).await
    }

    pub async fn update_entry(&self, id: i64, input: &EntryInput) -> Result<Entry, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/entries/{id}"))).json(input)).await
    }

    pub async fn delete_entry(&self, id: i64) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.delete(self.url(&format!("/api/v1/entries/{id}")))).await.map(|_| ())
    }

    /// The caller's running timer, if any.
    pub async fn timer(&self) -> Result<Option<Timer>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/timer"))).await
    }

    pub async fn start_timer(&self, input: &StartTimer) -> Result<Timer, ApiError> {
        self.send(self.http.post(self.url("/api/v1/timer/start")).json(input)).await
    }

    /// Stops the timer and returns the entry it wrote.
    pub async fn stop_timer(&self) -> Result<Entry, ApiError> {
        self.send(self.http.post(self.url("/api/v1/timer/stop"))).await
    }

    /// The caller's week (`2026-W51`).
    pub async fn week(&self, week: &str) -> Result<Week, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/weeks/{week}")))).await
    }

    pub async fn submit_week(&self, week: &str) -> Result<Week, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/weeks/{week}/submit")))).await
    }

    pub async fn report(&self, params: &ReportParams) -> Result<Report, ApiError> {
        self.send(self.http.get(self.url("/api/v1/report")).query(params)).await
    }

    pub async fn settings(&self) -> Result<Settings, ApiError> {
        self.send(self.http.get(self.url("/api/v1/settings"))).await
    }

    /// The panels' totals for a project or a customer (ADR 38 step 4).
    pub async fn hours(&self, params: &HoursParams) -> Result<Hours, ApiError> {
        self.send(self.http.get(self.url("/api/v1/hours")).query(params)).await
    }

    /// Customer billing (step 5): approved, billable, unbilled hours.
    pub async fn billable(&self, params: &BillableParams) -> Result<Billable, ApiError> {
        self.send(self.http.get(self.url("/api/v1/billable")).query(params)).await
    }

    /// Marks entries billed on an invoice, all or nothing (409 if one
    /// can't be).
    pub async fn mark_billed(&self, m: &MarkBilled) -> Result<BillingResult, ApiError> {
        self.send(self.http.post(self.url("/api/v1/entries/mark-billed")).json(m)).await
    }

    /// Gives an invoice's entries back (a deleted draft or removed lines).
    pub async fn unbill(&self, u: &Unbill) -> Result<BillingResult, ApiError> {
        self.send(self.http.post(self.url("/api/v1/entries/unbill")).json(u)).await
    }

    // ---- Shift roster (ADR 99) ----

    /// A published week; with `draft` the one being planned.
    pub async fn roster(&self, week: &str, draft: bool) -> Result<Roster, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/roster/weeks/{week}"))).query(&[("draft", draft)])).await
    }

    pub async fn create_shift(&self, input: &ShiftInput) -> Result<Shift, ApiError> {
        self.send(self.http.post(self.url("/api/v1/roster/shifts")).json(input)).await
    }

    /// Plans the shifts of the usual week, or of another one, in `week`.
    pub async fn fill_roster(&self, week: &str, input: &FillRoster) -> Result<FilledRoster, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/roster/weeks/{week}/fill"))).json(input)).await
    }

    pub async fn usual_shifts(&self) -> Result<Vec<UsualShift>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/roster/usual"))).await
    }

    pub async fn create_usual_shift(&self, input: &UsualShiftInput) -> Result<UsualShift, ApiError> {
        self.send(self.http.post(self.url("/api/v1/roster/usual")).json(input)).await
    }

    /// Publishes the draft as it was read (409 if it changed since).
    /// Shifts to take or swap; 404 while the settings don't allow it.
    pub async fn roster_swaps(&self) -> Result<Swaps, ApiError> {
        self.send(self.http.get(self.url("/api/v1/roster/swaps"))).await
    }

    pub async fn offer_shift(&self, input: &ShiftOfferInput) -> Result<Swaps, ApiError> {
        self.send(self.http.post(self.url("/api/v1/roster/swaps/offers")).json(input)).await
    }

    pub async fn ask_for_shift(&self, input: &ShiftRequestInput) -> Result<Swaps, ApiError> {
        self.send(self.http.post(self.url("/api/v1/roster/swaps/requests")).json(input)).await
    }

    pub async fn publish_roster(&self, week: &str, input: &PublishRoster) -> Result<Roster, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/roster/weeks/{week}/publish"))).json(input)).await
    }
}
