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

    /// For callers that can't wait long.
    pub fn with_timeout(base_url: impl Into<String>, timeout: std::time::Duration) -> Self {
        let http = HttpClient::builder().timeout(timeout).build().unwrap_or_default();
        Self { http, ..Self::new(base_url) }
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

    /// The person's own subscription to a calendar, if there is one.
    pub async fn get_feed(&self, id: i64) -> Result<Option<Feed>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/calendars/{id}/feed")))).await
    }

    /// Make a secret address to subscribe to. The one before stops working.
    pub async fn create_feed(&self, id: i64) -> Result<Feed, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/calendars/{id}/feed")))).await
    }

    pub async fn remove_feed(&self, id: i64) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.delete(self.url(&format!("/api/v1/calendars/{id}/feed")))).await.map(|_| ())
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

    /// The person's own reminder of an event they can read.
    pub async fn set_reminder(&self, id: i64, reminder: &Reminder) -> Result<Reminder, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/events/{id}/reminder"))).json(reminder)).await
    }

    // ---- Invitations ----

    /// Invite people. They get a mail, within a minute or two.
    pub async fn invite(&self, id: i64, invite: &Invite) -> Result<Event, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/events/{id}/guests"))).json(invite)).await
    }

    pub async fn uninvite(&self, id: i64, guest: i64) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.delete(self.url(&format!("/api/v1/events/{id}/guests/{guest}")))).await.map(|_| ())
    }

    /// What the person is invited to and isn't over.
    pub async fn invitations(&self) -> Result<Vec<Invitation>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/invitations"))).await
    }

    pub async fn answer_invitation(&self, id: i64, answer: &str) -> Result<Invitation, ApiError> {
        self.put_answer(id, &InvitationAnswer { answer: answer.into(), occurrence: None }).await
    }

    /// Answer for one occurrence of a series only.
    pub async fn answer_invitation_date(&self, id: i64, occurrence: &str, answer: &str) -> Result<Invitation, ApiError> {
        self.put_answer(id, &InvitationAnswer { answer: answer.into(), occurrence: Some(occurrence.into()) }).await
    }

    async fn put_answer(&self, id: i64, answer: &InvitationAnswer) -> Result<Invitation, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/invitations/{id}"))).json(answer)).await
    }

    /// Hand over an answer that came by mail (the stack's apps only).
    pub async fn reply_by_mail(&self, reply: &InvitationReply) -> Result<ReplyTaken, ApiError> {
        self.send(self.http.post(self.url("/api/v1/invitations/reply")).json(reply)).await
    }

    // ---- Calendars people keep elsewhere ----

    pub async fn list_outside(&self) -> Result<Vec<OutsideCalendar>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/outside"))).await
    }

    pub async fn add_outside(&self, new: &NewOutsideCalendar) -> Result<OutsideCalendar, ApiError> {
        self.send(self.http.post(self.url("/api/v1/outside")).json(new)).await
    }

    /// Read it now.
    pub async fn refresh_outside(&self, id: i64) -> Result<OutsideCalendar, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/outside/{id}/refresh")))).await
    }

    pub async fn remove_outside(&self, id: i64) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.delete(self.url(&format!("/api/v1/outside/{id}")))).await.map(|_| ())
    }

    // ---- Booking page ----

    pub async fn booking_page(&self) -> Result<BookingPage, ApiError> {
        self.send(self.http.get(self.url("/api/v1/booking-page"))).await
    }

    pub async fn save_booking_page(&self, page: &BookingPage) -> Result<BookingPage, ApiError> {
        self.send(self.http.put(self.url("/api/v1/booking-page")).json(page)).await
    }

    // ---- Links with records of other apps ----

    /// Link an event with a contact, a deal or a project.
    pub async fn add_link(&self, id: i64, target: &LinkTarget) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.post(self.url(&format!("/api/v1/events/{id}/links"))).json(target)).await.map(|_| ())
    }

    pub async fn remove_link(&self, id: i64, target: &LinkTarget) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.delete(self.url(&format!("/api/v1/events/{id}/links"))).query(target)).await.map(|_| ())
    }

    /// The events about a record.
    pub async fn linked(&self, target: &LinkTarget) -> Result<LinkedEvents, ApiError> {
        self.send(self.http.get(self.url("/api/v1/linked")).query(target)).await
    }

    pub async fn search(&self, params: &tiny_core::search::SearchParams) -> Result<tiny_core::search::SearchResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/search")).query(params)).await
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
