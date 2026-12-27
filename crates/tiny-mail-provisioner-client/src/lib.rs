//! Client for the mail provisioning contract (docs/spec/mail-provisioner.md,
//! ADR 82). With the feature `fake` also an in-memory service that
//! behaves as the contract says, for tests and for looking at the pages.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::{Method, StatusCode, Url};
use tiny_mail_provisioner_api::*;

/// The contract types, re-exported.
pub use tiny_mail_provisioner_api as api;

#[cfg(feature = "fake")]
pub mod fake;

/// How long nothing is asked after the token was refused.
const AFTER_REFUSAL: Duration = Duration::from_secs(15 * 60);
/// Longest pause a service can ask for.
const MAX_PAUSE: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceError {
    /// The service said no, with a code of the contract.
    Refused(String),
    /// No answer, or none to work with; later may be better.
    Unavailable(String),
}

impl ServiceError {
    pub fn is(&self, code: &str) -> bool {
        matches!(self, ServiceError::Refused(c) if c == code)
    }
}

impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServiceError::Refused(code) => write!(f, "the mail service refused: {code}"),
            ServiceError::Unavailable(m) => write!(f, "the mail service is unavailable: {m}"),
        }
    }
}

impl std::error::Error for ServiceError {}

/// Talks to the service with the org's token. Cheap to clone.
#[derive(Clone)]
pub struct Provisioner {
    http: reqwest::Client,
    base: Url,
    token: String,
    paused_until: Arc<Mutex<Option<Instant>>>,
}

impl Provisioner {
    /// The token only travels encrypted, or to a host on this machine or
    /// the compose network.
    pub fn new(base_url: &str, token: &str) -> Result<Self, String> {
        let base = Url::parse(base_url.trim_end_matches('/')).map_err(|e| format!("TINY_MAIL_PROVISIONER_URL: {e}"))?;
        let local = base.host_str().is_some_and(|h| {
            h == "localhost" || h == "[::1]" || h.starts_with("127.") && h.parse::<std::net::Ipv4Addr>().is_ok() || !h.contains(['.', ':'])
        });
        if !(base.scheme() == "https" || base.scheme() == "http" && local) || base.cannot_be_a_base() {
            return Err("TINY_MAIL_PROVISIONER_URL has to start with https:// (http:// only for a local host)".into());
        }
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            // A redirect would carry the token or a password somewhere else.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| format!("mail service client: {e}"))?;
        Ok(Self { http, base, token: token.to_string(), paused_until: Arc::default() })
    }

    /// `TINY_MAIL_PROVISIONER_URL` and `TINY_MAIL_PROVISIONER_TOKEN`:
    /// both, or none for no service.
    pub fn from_env() -> Result<Option<Self>, String> {
        let var = |name: &str| std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        match (var("TINY_MAIL_PROVISIONER_URL"), var("TINY_MAIL_PROVISIONER_TOKEN")) {
            (None, None) => Ok(None),
            (Some(url), Some(token)) => Self::new(&url, &token).map(Some),
            _ => Err("set both TINY_MAIL_PROVISIONER_URL and TINY_MAIL_PROVISIONER_TOKEN, or neither".into()),
        }
    }

    /// `None` as the answer means 204.
    async fn send<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        path: &[&str],
        body: Option<&SetPassword>,
    ) -> Result<Option<T>, ServiceError> {
        let pause = *self.paused_until.lock().unwrap_or_else(|e| e.into_inner());
        if pause.is_some_and(|until| Instant::now() < until) {
            return Err(ServiceError::Unavailable("paused after it refused the last request".into()));
        }
        let unavailable = |e: reqwest::Error| ServiceError::Unavailable(e.without_url().to_string());
        let mut url = self.base.clone();
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.pop_if_empty().push("v1").extend(path);
        }
        let mut req = self.http.request(method, url).bearer_auth(&self.token);
        if let Some(body) = body {
            req = req.json(body);
        }
        let resp = req.send().await.map_err(unavailable)?;
        let status = resp.status();
        if status == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if status.is_success() {
            return resp.json().await.map(Some).map_err(unavailable);
        }
        let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
        let pause = match status {
            StatusCode::UNAUTHORIZED => Some(AFTER_REFUSAL),
            StatusCode::TOO_MANY_REQUESTS => Some(Duration::from_secs(retry_after.unwrap_or(60)).min(MAX_PAUSE)),
            _ => None,
        };
        if let Some(pause) = pause {
            *self.paused_until.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + pause);
        }
        let code = resp.json::<ErrorBody>().await.map(|b| b.error).unwrap_or_default();
        if pause.is_some() || status.is_server_error() || !status.is_client_error() || code.is_empty() {
            return Err(ServiceError::Unavailable(format!("{status} {code}")));
        }
        Err(ServiceError::Refused(code))
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, method: Method, path: &[&str]) -> Result<T, ServiceError> {
        self.send(method, path, None).await?.ok_or_else(|| ServiceError::Unavailable("empty answer".into()))
    }

    pub async fn status(&self) -> Result<Status, ServiceError> {
        self.get(Method::GET, &["status"]).await
    }

    pub async fn domains(&self) -> Result<Vec<Domain>, ServiceError> {
        self.get(Method::GET, &["domains"]).await
    }

    /// Connect a domain; harmless when it is connected already.
    pub async fn connect_domain(&self, domain: &str) -> Result<Domain, ServiceError> {
        self.get(Method::PUT, &["domains", domain]).await
    }

    /// Have the service look at the domain's records now.
    pub async fn check_domain(&self, domain: &str) -> Result<Domain, ServiceError> {
        self.get(Method::POST, &["domains", domain, "check"]).await
    }

    pub async fn disconnect_domain(&self, domain: &str) -> Result<(), ServiceError> {
        self.send::<Domain>(Method::DELETE, &["domains", domain], None).await.map(|_| ())
    }

    pub async fn addresses(&self, domain: &str) -> Result<Vec<Address>, ServiceError> {
        self.get(Method::GET, &["domains", domain, "addresses"]).await
    }

    /// Create an address; one that exists is only returned.
    pub async fn create_address(&self, domain: &str, name: &str) -> Result<Address, ServiceError> {
        self.get(Method::PUT, &["domains", domain, "addresses", name]).await
    }

    pub async fn set_password(&self, domain: &str, name: &str, password: &str) -> Result<Address, ServiceError> {
        let body = SetPassword { password: password.to_string() };
        self.send(Method::PUT, &["domains", domain, "addresses", name, "password"], Some(&body))
            .await?
            .ok_or_else(|| ServiceError::Unavailable("empty answer".into()))
    }

    /// Delete an address and its mail, for good.
    pub async fn delete_address(&self, domain: &str, name: &str) -> Result<(), ServiceError> {
        self.send::<Address>(Method::DELETE, &["domains", domain, "addresses", name], None).await.map(|_| ())
    }
}
