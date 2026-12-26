//! Typed HTTP client for tiny-calendar's REST API (ADR 1, ADR 5, ADR 79).
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! use tiny_calendar_client::TinyCalendarClient;
//! // Reads TINY_CALENDAR_URL (default: http://127.0.0.1:3008)
//! let calendar = TinyCalendarClient::from_env();
//! let calendars = calendar.list_calendars().await?;
//! # Ok(())
//! # }
//! ```

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_calendar_api::*;
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;

/// The API contract types, re-exported.
pub use tiny_calendar_api as api;

/// HTTP client for a tiny-calendar server. Cheap to clone.
#[derive(Clone)]
pub struct TinyCalendarClient {
    http: HttpClient,
    base_url: String,
    token: Option<String>,
}

impl TinyCalendarClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), token: None }
    }

    /// `TINY_CALENDAR_URL` (default `http://127.0.0.1:3008`).
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_CALENDAR_URL", "http://127.0.0.1:3008"))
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

    // ---- Calendars ----

    pub async fn list_calendars(&self) -> Result<Vec<Calendar>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/calendars"))).await
    }

    pub async fn get_calendar(&self, id: i64) -> Result<Calendar, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/calendars/{id}")))).await
    }

    /// Add a team calendar. Personal ones are there by themselves.
    pub async fn create_calendar(&self, input: &NewCalendar) -> Result<Calendar, ApiError> {
        self.send(self.http.post(self.url("/api/v1/calendars")).json(input)).await
    }

    pub async fn update_calendar(&self, id: i64, input: &CalendarInput) -> Result<Calendar, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/calendars/{id}"))).json(input)).await
    }

    pub async fn set_calendar_access(&self, id: i64, access: &CalendarAccess) -> Result<Calendar, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/calendars/{id}/access"))).json(access)).await
    }

    /// To the trash, with its events.
    pub async fn delete_calendar(&self, id: i64) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.delete(self.url(&format!("/api/v1/calendars/{id}")))).await.map(|_| ())
    }

    // ---- Events ----

    /// What is in the calendars within a window, by start.
    pub async fn entries(&self, params: &EntriesParams) -> Result<Vec<Entry>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/entries")).query(params)).await
    }

    pub async fn get_event(&self, id: i64) -> Result<Event, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/events/{id}")))).await
    }

    /// One occurrence of a repeating event, with its own time and details.
    pub async fn get_occurrence(&self, id: i64, occurrence: &str) -> Result<Event, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/events/{id}/occurrences/{occurrence}")))).await
    }

    pub async fn create_event(&self, input: &NewEvent) -> Result<Event, ApiError> {
        self.send(self.http.post(self.url("/api/v1/events")).json(input)).await
    }

    /// Change an event. With scope `following` the answer is a new event.
    pub async fn update_event(&self, id: i64, change: &EventChange) -> Result<Event, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/events/{id}"))).json(change)).await
    }

    pub async fn delete_event(&self, id: i64, target: &Target) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.delete(self.url(&format!("/api/v1/events/{id}"))).query(target)).await.map(|_| ())
    }

    // ---- Trash ----

    pub async fn trash(&self) -> Result<Trash, ApiError> {
        self.send(self.http.get(self.url("/api/v1/trash"))).await
    }

    pub async fn restore_event(&self, id: i64) -> Result<Event, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/trash/events/{id}/restore")))).await
    }

    pub async fn restore_calendar(&self, id: i64) -> Result<Calendar, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/trash/calendars/{id}/restore")))).await
    }
}
