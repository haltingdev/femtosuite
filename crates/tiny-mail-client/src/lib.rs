//! Typed HTTP client for tiny-mail's REST API (ADR 1, ADR 5, ADR 77).
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! use tiny_mail_client::TinyMailClient;
//! // Reads TINY_MAIL_URL (default: http://127.0.0.1:3007)
//! let mail = TinyMailClient::from_env();
//! let domains = mail.list_domains().await?;
//! # Ok(())
//! # }
//! ```

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;
use tiny_mail_api::*;

/// The API contract types, re-exported.
pub use tiny_mail_api as api;

/// HTTP client for a tiny-mail server. Cheap to clone.
#[derive(Clone)]
pub struct TinyMailClient {
    http: HttpClient,
    base_url: String,
    token: Option<String>,
}

impl TinyMailClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), token: None }
    }

    /// `TINY_MAIL_URL` (default `http://127.0.0.1:3007`).
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_MAIL_URL", "http://127.0.0.1:3007"))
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

    pub async fn providers(&self) -> Result<Vec<Provider>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/providers"))).await
    }

    pub async fn list_domains(&self) -> Result<Vec<Domain>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/domains"))).await
    }

    pub async fn get_domain(&self, id: i64) -> Result<Domain, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/domains/{id}")))).await
    }

    /// Add a domain; the answer already holds the first check.
    pub async fn create_domain(&self, input: &NewDomain) -> Result<Domain, ApiError> {
        self.send(self.http.post(self.url("/api/v1/domains")).json(input)).await
    }

    pub async fn update_domain(&self, id: i64, setup: &Setup) -> Result<Domain, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/domains/{id}"))).json(setup)).await
    }

    /// Forget a domain. Its DNS records and its mail stay as they are.
    pub async fn delete_domain(&self, id: i64) -> Result<(), ApiError> {
        self.send::<Option<()>>(self.http.delete(self.url(&format!("/api/v1/domains/{id}")))).await.map(|_| ())
    }

    /// The org's email addresses (ADR 82).
    pub async fn list_addresses(&self) -> Result<AddressList, ApiError> {
        self.send(self.http.get(self.url("/api/v1/addresses"))).await
    }

    pub async fn create_address(&self, input: &NewAddress) -> Result<ChangedAddress, ApiError> {
        self.send(self.http.post(self.url("/api/v1/addresses")).json(input)).await
    }

    pub async fn get_address(&self, address: &str) -> Result<Address, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/addresses/{address}")))).await
    }

    /// Give an address to someone else; its password stops working.
    pub async fn give_address(&self, address: &str, to: &GiveTo) -> Result<ChangedAddress, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/addresses/{address}/holder"))).json(to)).await
    }

    /// Make the password stop working; the person sets a new one.
    pub async fn reset_address(&self, address: &str) -> Result<ChangedAddress, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/addresses/{address}/reset")))).await
    }

    /// A new password for an address of one's own.
    pub async fn set_address_password(&self, address: &str) -> Result<NewPassword, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/addresses/{address}/password")))).await
    }

    /// Connect a team address as a shared mailbox in tiny-crm, with the
    /// caller's rights there.
    pub async fn connect_address(&self, address: &str) -> Result<Address, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/addresses/{address}/connect")))).await
    }

    /// Delete an address and all its mail, for good.
    pub async fn delete_address(&self, address: &str) -> Result<(), ApiError> {
        let body = DeleteAddress { confirm: address.to_string() };
        self.send::<Option<()>>(self.http.post(self.url(&format!("/api/v1/addresses/{address}/delete"))).json(&body)).await.map(|_| ())
    }

    /// Look at the domain's DNS records now.
    pub async fn check_domain(&self, id: i64) -> Result<Domain, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/domains/{id}/check")))).await
    }
}
