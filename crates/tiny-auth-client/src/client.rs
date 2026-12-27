//! The validating client itself.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tiny_auth_api::{SessionInfo, User};
use tiny_core::http::ApiError;

/// How long a successful validation is cached.
const POSITIVE_TTL: Duration = Duration::from_secs(60);
/// How long a failed validation (bad token *or* unreachable auth app)
/// is cached — short, so recovery is quick but storms are avoided.
const NEGATIVE_TTL: Duration = Duration::from_secs(5);
/// Upper bound on cached sessions; when reached, expired entries are
/// dropped first, then the whole cache is cleared (it only saves calls).
const MAX_CACHE_ENTRIES: usize = 10_000;

/// How long to wait for a notice to be mailed; longer than the mail
/// server gets.
const NOTICE_TIMEOUT: Duration = Duration::from_secs(90);
/// How often apps re-read the org settings from tiny-auth.
const ORG_REFRESH: Duration = Duration::from_secs(60);

struct CacheEntry {
    user: Option<User>,
    at: Instant,
}

/// The group directory and when it was read.
type CachedGroups = (Instant, Vec<tiny_auth_api::GroupSummary>);

/// HTTP client for a tiny-auth server, with a session-validation cache.
///
/// Cheap to clone; shares one connection pool and one cache.
#[derive(Clone)]
pub struct AuthClient {
    http: reqwest::Client,
    /// Internal (service-to-service) base URL of tiny-auth.
    base_url: String,
    /// Browser-facing base URL, for login redirects.
    pub public_url: String,
    /// The stack secret for machine-to-machine calls, if configured.
    stack_secret: Option<String>,
    /// The secret before the last change, still accepted (ADR 68).
    stack_secret_previous: Option<String>,
    /// Whether auth is enabled for this process.
    enabled: bool,
    /// Path prefixes an app serves without sign-in (tiny-wiki's public
    /// share links, `/s/`), besides health and static assets.
    pub(crate) open_prefixes: Vec<&'static str>,
    /// Path prefixes whose state-changing requests the other suite
    /// apps' pages may make with the session cookie (ADR 59).
    pub(crate) suite_write_prefixes: Vec<&'static str>,
    /// Whether guests may use this app. Off until the app filters every
    /// read by `Caller::viewer` (plan permissions.md); guests are turned
    /// away at the door until then.
    pub(crate) allow_guests: bool,
    /// The group directory, read with the stack secret and kept for a
    /// minute (pickers ask for it on every form).
    groups: Arc<Mutex<Option<CachedGroups>>>,
    cache: Arc<Mutex<HashMap<String, CacheEntry>>>,
}

impl AuthClient {
    /// Create a client for the tiny-auth server at `base_url`.
    pub fn new(base_url: impl Into<String>, public_url: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::builder().timeout(Duration::from_secs(2)).build().expect("build reqwest client"),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            public_url: public_url.into().trim_end_matches('/').to_string(),
            stack_secret: None,
            stack_secret_previous: None,
            enabled: true,
            open_prefixes: Vec::new(),
            suite_write_prefixes: Vec::new(),
            allow_guests: false,
            groups: Arc::new(Mutex::new(None)),
            cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Configure from the environment:
    /// - `TINY_AUTH_URL` — internal tiny-auth URL. Unset disables
    ///   auth, but only with `TINY_DEV=1` (ADR 21); otherwise the
    ///   client is [`closed`](Self::closed) and nobody gets in (ADR 68).
    ///   App binaries don't even start then ([`startup_auth_guard`]).
    /// - `TINY_AUTH_PUBLIC_URL` — browser-facing URL for redirects
    ///   (default: same as `TINY_AUTH_URL`).
    /// - `TINY_STACK_SECRET` — bearer secret for M2M inter-app calls.
    /// - `TINY_STACK_SECRET_PREVIOUS` — the one before, accepted while
    ///   it is being changed.
    pub fn from_env() -> Self {
        match tiny_core::config::get("TINY_AUTH_URL") {
            Some(url) if !url.trim().is_empty() => {
                let base = url.trim_end_matches('/').to_string();
                let public = tiny_core::config::service_url("TINY_AUTH_PUBLIC_URL", &base);
                let mut client = Self::new(base, public);
                client.stack_secret = tiny_core::config::stack_secret_from_env();
                client.stack_secret_previous = tiny_core::config::previous_stack_secret_from_env();
                client
            }
            _ => Self::without_auth_url(tiny_core::config::dev_mode()),
        }
    }

    /// What `from_env` gives when no tiny-auth is configured.
    fn without_auth_url(dev: bool) -> Self {
        if dev {
            tracing::warn!(
                "TINY_AUTH_URL is not set — auth is DISABLED (explicit dev \
                 mode, TINY_DEV=1). All requests pass through (ADR 21)."
            );
            return Self::disabled();
        }
        tracing::error!(
            "TINY_AUTH_URL is not set and TINY_DEV is not set — nobody can sign in. \
             Set TINY_AUTH_URL, or TINY_DEV=1 for auth-off local dev (ADR 21, 68)."
        );
        Self::closed()
    }

    /// A client that lets nobody in: auth is on and there is no
    /// tiny-auth to ask. Health, static assets and public pages work.
    pub fn closed() -> Self {
        Self { enabled: true, ..Self::disabled() }
    }

    /// A client with auth disabled: every request passes through.
    pub fn disabled() -> Self {
        Self {
            http: reqwest::Client::new(),
            base_url: String::new(),
            public_url: String::new(),
            stack_secret: None,
            stack_secret_previous: None,
            enabled: false,
            open_prefixes: Vec::new(),
            suite_write_prefixes: Vec::new(),
            allow_guests: false,
            groups: Arc::new(Mutex::new(None)),
            cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Set the stack secret for machine-to-machine calls (usually
    /// applied via `from_env` reading `TINY_STACK_SECRET`).
    pub fn with_stack_secret(mut self, secret: impl Into<String>) -> Self {
        self.stack_secret = Some(secret.into());
        self
    }

    /// Serve paths starting with `prefix` without a session. Only for
    /// pages that are public by design (a share link checks its own
    /// token); the caller of such a request is `Caller::Public`.
    /// The prefix must start and end with `/`.
    pub fn with_open_prefix(mut self, prefix: &'static str) -> Self {
        assert!(prefix.len() > 2 && prefix.starts_with('/') && prefix.ends_with('/'), "open prefix must look like /x/");
        self.open_prefixes.push(prefix);
        self
    }

    /// Accept state-changing requests to paths starting with `prefix`
    /// from pages of the other suite apps as well (their public
    /// origins, compared exactly), not only from this app's own pages
    /// (ADR 59). Only for routes another app's pages post to by
    /// design, such as the attachments panel's upload form. The prefix
    /// must start and end with `/`.
    pub fn with_suite_writes(mut self, prefix: &'static str) -> Self {
        assert!(prefix.len() > 2 && prefix.starts_with('/') && prefix.ends_with('/'), "suite write prefix must look like /x/");
        self.suite_write_prefixes.push(prefix);
        self
    }

    /// Let guests in. Only for apps whose every read path filters by
    /// `Caller::viewer`, so a guest sees nothing that isn't shared
    /// with their groups.
    pub fn with_guests(mut self) -> Self {
        self.allow_guests = true;
        self
    }

    /// tiny-auth's browser-facing URL, for links to its pages.
    pub fn public_url(&self) -> &str {
        &self.public_url
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Accept `secret` besides the current stack secret (usually
    /// applied via `from_env` reading `TINY_STACK_SECRET_PREVIOUS`).
    pub fn with_previous_stack_secret(mut self, secret: impl Into<String>) -> Self {
        self.stack_secret_previous = Some(secret.into());
        self
    }

    /// Whether another app of the stack sent this request
    /// ([`tiny_core::security::is_stack_request`]).
    pub fn is_stack_request(&self, headers: &axum::http::HeaderMap) -> bool {
        tiny_core::security::is_stack_request(headers, self.stack_secret.as_deref(), self.stack_secret_previous.as_deref())
    }

    /// Validate a session token against tiny-auth, with caching.
    ///
    /// Returns `None` when the token is invalid/expired **or** when
    /// tiny-auth is unreachable — auth fails closed (ADR 17).
    pub async fn validate(&self, token: &str) -> Option<User> {
        if !self.enabled {
            return None;
        }
        // Tokens we never issued are rejected without a call to
        // tiny-auth and without a cache entry, so random bearer values
        // can neither grow the cache nor flood the auth service.
        if !tiny_core::security::is_token_shaped(token) {
            return None;
        }
        {
            let cache = self.cache.lock().ok()?;
            if let Some(entry) = cache.get(token) {
                let ttl = if entry.user.is_some() { POSITIVE_TTL } else { NEGATIVE_TTL };
                if entry.at.elapsed() < ttl {
                    return entry.user.clone();
                }
            }
        }
        let result = self.fetch_session(token).await;
        let user = match result {
            Ok(info) => Some(info.user),
            Err(e) => {
                match e {
                    ApiError::Status { status: 401, .. } => {
                        tracing::debug!("session token rejected by tiny-auth");
                    }
                    other => {
                        // Unreachable/timeout/5xx: fail closed, log loudly.
                        tracing::warn!("tiny-auth validation failed (failing closed): {other}");
                    }
                }
                None
            }
        };
        self.remember(token.to_string(), user.clone());
        user
    }

    /// The stack's user directory (id, email, name), read with the
    /// stack secret. `Ok(None)` when auth is off or no secret is set.
    pub async fn list_users(&self) -> Result<Option<Vec<tiny_auth_api::UserSummary>>, ApiError> {
        let Some(secret) = self.stack_secret.as_deref().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        if !self.enabled {
            return Ok(None);
        }
        let resp = self
            .http
            .get(format!("{}/api/v1/users", self.base_url))
            .bearer_auth(secret)
            .send()
            .await
            .map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        resp.json().await.map(Some).map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// Mail a notice to every admin, through tiny-auth (ADR 77), with
    /// the stack secret. Returns how many got it; `Ok(None)` when auth
    /// is off or no secret is set.
    pub async fn notify_admins(&self, notice: &tiny_auth_api::AdminNotice) -> Result<Option<usize>, ApiError> {
        let Some(secret) = self.stack_secret.as_deref().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        if !self.enabled {
            return Ok(None);
        }
        let resp = self
            .http
            .post(format!("{}/api/v1/admin-notice", self.base_url))
            .bearer_auth(secret)
            .json(notice)
            .send()
            .await
            .map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        resp.json::<tiny_auth_api::NoticeSent>().await.map(|n| Some(n.sent)).map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// One person with role, groups, language and time zone, read with
    /// the stack secret (ADR 90): what a job needs to act for someone who
    /// isn't there. 404 when they are gone; `Ok(None)` when auth is off
    /// or no secret is set.
    pub async fn user(&self, id: i64) -> Result<Option<tiny_auth_api::User>, ApiError> {
        let Some(secret) = self.stack_secret.as_deref().filter(|s| !s.is_empty() && self.enabled) else {
            return Ok(None);
        };
        let req = self.http.get(format!("{}/api/v1/users/{id}", self.base_url)).bearer_auth(secret);
        Self::answer(req).await?.json().await.map(Some).map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// Who signs in to a program with an app password (ADR 92), asked with
    /// the stack secret and kept like a session. `Ok(None)`: wrong. An error
    /// means that nobody knows, which a program must not take for a wrong
    /// password.
    pub async fn check_app_password(&self, email: &str, password: &str, scope: &str) -> Result<Option<User>, ApiError> {
        let Some(secret) = self.stack_secret.as_deref().filter(|s| !s.is_empty() && self.enabled) else {
            return Err(ApiError::Transport("there is no tiny-auth to ask".into()));
        };
        // What can't be one of ours isn't worth a call, nor a cache entry.
        let Some(key) = tiny_auth_api::app_password_key(password) else { return Ok(None) };
        let email = email.trim().to_ascii_lowercase();
        // Not the shape of a session token, so the two can't meet.
        let entry = format!("app-password {scope} {key} {email}");
        if let Ok(cache) = self.cache.lock() {
            if let Some(e) = cache.get(&entry).filter(|e| e.at.elapsed() < if e.user.is_some() { POSITIVE_TTL } else { NEGATIVE_TTL }) {
                return Ok(e.user.clone());
            }
        }
        let check = tiny_auth_api::AppPasswordCheck { email, password: key, scope: scope.into() };
        let req = self.http.post(format!("{}/api/v1/app-passwords/check", self.base_url)).bearer_auth(secret).json(&check);
        let user: Option<User> = match Self::answer(req).await {
            Ok(resp) => Some(resp.json().await.map_err(|e| ApiError::Decode(e.to_string()))?),
            // The same status without these words is about the stack secret.
            Err(ApiError::Status { status: 401, body }) if body.contains("wrong email or app password") => None,
            Err(e) => return Err(e),
        };
        self.remember(entry, user.clone());
        Ok(user)
    }

    /// The person's app passwords, asked with their own session `token`.
    pub async fn app_passwords(&self, token: &str) -> Result<Vec<tiny_auth_api::AppPassword>, ApiError> {
        let req = self.http.get(format!("{}/api/v1/me/app-passwords", self.base_url)).bearer_auth(token);
        Self::answer(req).await?.json().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    pub async fn create_app_password(
        &self,
        token: &str,
        new: &tiny_auth_api::NewAppPassword,
    ) -> Result<tiny_auth_api::AppPasswordCreated, ApiError> {
        let req = self.http.post(format!("{}/api/v1/me/app-passwords", self.base_url)).bearer_auth(token).json(new);
        Self::answer(req).await?.json().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// It stops working here at once, in other processes within a minute.
    pub async fn remove_app_password(&self, token: &str, id: i64) -> Result<(), ApiError> {
        let req = self.http.delete(format!("{}/api/v1/me/app-passwords/{id}", self.base_url)).bearer_auth(token);
        Self::answer(req).await?;
        self.forget_sessions();
        Ok(())
    }

    fn remember(&self, key: String, user: Option<User>) {
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= MAX_CACHE_ENTRIES {
                cache.retain(|_, e| e.at.elapsed() < POSITIVE_TTL);
                if cache.len() >= MAX_CACHE_ENTRIES {
                    cache.clear();
                }
            }
            cache.insert(key, CacheEntry { user, at: Instant::now() });
        }
    }

    /// Mail one person a notice, through tiny-auth (ADR 90). A `Status`
    /// error means that it wasn't mailed; after a `Transport` error
    /// nobody knows. `Ok(false)` when auth is off or no secret is set.
    pub async fn notify_user(&self, notice: &tiny_auth_api::UserNotice) -> Result<bool, ApiError> {
        let Some(secret) = self.stack_secret.as_deref().filter(|s| !s.is_empty() && self.enabled) else {
            return Ok(false);
        };
        let req = self.http.post(format!("{}/api/v1/user-notice", self.base_url)).bearer_auth(secret).json(notice);
        // tiny-auth answers when the mail server has, which can take a
        // while.
        Self::answer(req.timeout(NOTICE_TIMEOUT)).await.map(|_| true)
    }

    async fn answer(req: reqwest::RequestBuilder) -> Result<reqwest::Response, ApiError> {
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        Ok(resp)
    }

    /// The org settings (plan settings.md): a public read, no secret
    /// needed. `Ok(None)` when auth is off (dev mode).
    pub async fn org_settings(&self) -> Result<Option<tiny_auth_api::OrgSettings>, ApiError> {
        if !self.enabled {
            return Ok(None);
        }
        let resp = self.http.get(format!("{}/api/v1/org", self.base_url)).send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        resp.json().await.map(Some).map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// The org's logo (plan settings.md, step 6): its content type and
    /// bytes, a public read. `Ok(None)` without a logo or with auth off.
    pub async fn org_logo(&self) -> Result<Option<(String, Vec<u8>)>, ApiError> {
        if !self.enabled {
            return Ok(None);
        }
        let resp =
            self.http.get(format!("{}/api/v1/org/logo", self.base_url)).send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if status.as_u16() == 404 {
            return Ok(None);
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        let content_type = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        let bytes = resp.bytes().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        Ok(Some((content_type, bytes.to_vec())))
    }

    /// Reads the org settings into [`tiny_core::org`] once. A failed read
    /// keeps what is known (tiny-auth may be restarting); returns whether
    /// a value arrived.
    pub async fn refresh_org_defaults(&self) -> bool {
        match self.org_settings().await {
            Ok(Some(org)) => {
                let logo_url = org.logo_path.as_deref().map(|p| format!("{}{p}", self.public_url));
                tiny_core::org::set(Some(
                    tiny_core::org::OrgDefaults::parse(&org.default_locale, &org.time_zone, &org.default_currency)
                        .with_brand(&org.display_name, logo_url)
                        .with_integrations(org.integrations),
                ));
                true
            }
            Ok(None) => false,
            Err(e) => {
                tracing::debug!("reading the org settings failed, keeping the last ones: {e}");
                false
            }
        }
    }

    /// Keeps [`tiny_core::org`] current: reads the org settings now and
    /// every 60 seconds (plan settings.md: a minute's delay after an
    /// admin saves is fine). App binaries call it once at start; tests
    /// don't, so they keep the environment's defaults.
    pub fn spawn_org_refresh(&self) -> Option<tokio::task::JoinHandle<()>> {
        if !self.enabled {
            return None;
        }
        let client = self.clone();
        Some(tokio::spawn(async move {
            loop {
                client.refresh_org_defaults().await;
                tokio::time::sleep(ORG_REFRESH).await;
            }
        }))
    }

    /// The stack's groups (id, name), read with the stack secret and
    /// cached for a minute. `Ok(None)` when auth is off or no secret is
    /// set (dev mode: no groups to pick).
    pub async fn list_groups(&self) -> Result<Option<Vec<tiny_auth_api::GroupSummary>>, ApiError> {
        let Some(secret) = self.stack_secret.as_deref().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        if !self.enabled {
            return Ok(None);
        }
        if let Ok(cache) = self.groups.lock() {
            if let Some((at, groups)) = cache.as_ref() {
                if at.elapsed() < POSITIVE_TTL {
                    return Ok(Some(groups.clone()));
                }
            }
        }
        let resp = self
            .http
            .get(format!("{}/api/v1/groups", self.base_url))
            .bearer_auth(secret)
            .send()
            .await
            .map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        let groups: Vec<tiny_auth_api::GroupSummary> = resp.json().await.map_err(|e| ApiError::Decode(e.to_string()))?;
        if let Ok(mut cache) = self.groups.lock() {
            *cache = Some((Instant::now(), groups.clone()));
        }
        Ok(Some(groups))
    }

    /// Create a group with `members`, acting as the admin whose session
    /// `token` is (the stack secret can't manage groups, ADR 37). A
    /// taken name gets " 2", " 3", … appended. Used by the CRM's
    /// one-time conversion of mailbox member lists.
    pub async fn create_group_as(&self, token: &str, name: &str, members: &[i64]) -> Result<tiny_auth_api::Group, ApiError> {
        let mut attempt = 1;
        let group: tiny_auth_api::Group = loop {
            let candidate = if attempt == 1 { name.to_string() } else { format!("{name} {attempt}") };
            let resp = self
                .http
                .post(format!("{}/api/v1/admin/groups", self.base_url))
                .bearer_auth(token)
                .json(&serde_json::json!({ "name": candidate }))
                .send()
                .await
                .map_err(|e| ApiError::Transport(e.to_string()))?;
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            if status.is_success() {
                break serde_json::from_str(&body).map_err(|e| ApiError::Decode(e.to_string()))?;
            }
            if status.as_u16() == 400 && body.contains("group-name-taken") && attempt < 20 {
                attempt += 1;
                continue;
            }
            return Err(ApiError::Status { status: status.as_u16(), body });
        };
        let resp = self
            .http
            .put(format!("{}/api/v1/admin/groups/{}/members", self.base_url, group.id))
            .bearer_auth(token)
            .json(&serde_json::json!({ "user_ids": members }))
            .send()
            .await
            .map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        if let Ok(mut cache) = self.groups.lock() {
            *cache = None;
        }
        // Group memberships ride on the session answer: re-ask soon.
        self.forget_sessions();
        Ok(group)
    }

    /// Drop every cached session answer, so the next request of each
    /// user re-reads their role and groups.
    pub fn forget_sessions(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    async fn fetch_session(&self, token: &str) -> Result<SessionInfo, ApiError> {
        let resp = self
            .http
            .get(format!("{}/api/v1/session", self.base_url))
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        resp.json::<SessionInfo>().await.map_err(|e| ApiError::Decode(e.to_string()))
    }
}

/// Startup guard for app binaries (ADR 21): without `TINY_AUTH_URL`,
/// an app refuses to start unless `TINY_DEV=1` explicitly permits
/// auth-off local dev. Dev mode is never inferred from missing
/// configuration — it must be switched on.
///
/// Returns `Err` with a human-readable message; binaries exit with
/// it. tiny-auth itself is the auth authority and does not use this.
pub fn startup_auth_guard() -> Result<(), String> {
    tiny_core::security::stack_secret_guard()?;
    eval_startup_auth(tiny_core::config::get("TINY_AUTH_URL").is_some_and(|v| !v.trim().is_empty()), tiny_core::config::dev_mode())
}

/// Pure decision logic for [`startup_auth_guard`] (unit-tested).
fn eval_startup_auth(url_set: bool, dev: bool) -> Result<(), String> {
    if url_set || dev {
        Ok(())
    } else {
        Err(
            "TINY_AUTH_URL is not set and TINY_DEV is not set — refusing to start              without auth (ADR 21). Set TINY_AUTH_URL (and TINY_STACK_SECRET) to              enforce the stack's auth, or TINY_DEV=1 for auth-off local dev."
                .to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{eval_startup_auth, AuthClient};

    #[test]
    fn without_tiny_auth_only_dev_mode_lets_everyone_in() {
        assert!(!AuthClient::without_auth_url(true).is_enabled());
        assert!(AuthClient::without_auth_url(false).is_enabled());
    }

    #[test]
    fn startup_guard_fail_closed_without_dev() {
        assert!(eval_startup_auth(false, false).is_err());
        assert!(eval_startup_auth(true, false).is_ok());
        assert!(eval_startup_auth(false, true).is_ok());
        assert!(eval_startup_auth(true, true).is_ok());
        let msg = eval_startup_auth(false, false).unwrap_err();
        assert!(msg.contains("TINY_AUTH_URL"));
        assert!(msg.contains("TINY_DEV=1"));
    }
}
