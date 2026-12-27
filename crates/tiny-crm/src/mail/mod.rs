//! Tickets from email (plan `email-tickets`, ADR 32): the inbound
//! pipeline, mailboxes and their logins, IMAP fetching, and the
//! settings the mail features share. Mail plumbing (SMTP, IMAP,
//! parsing, threading helpers, OAuth) lives in `tiny-mail-core`; this module
//! is about turning mail into tickets.

pub mod calendar;
pub mod fetch;
pub mod ingest;
pub mod logins;
pub mod mailboxes;
pub mod oauth_flow;
pub mod outbox;
pub mod raw;
pub mod secrets;
pub mod sender;
pub mod usage;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tiny_auth_client::api::UserSummary;

pub use ingest::{ingest_mail, Ingested};
pub use secrets::SecretKey;
use tiny_core::net::InternalHosts;
use tiny_mail_core::MailBackend;

/// Mail-related configuration and shared state of one tiny-crm instance.
#[derive(Clone)]
pub struct MailSettings {
    /// Where raw `.eml` files were kept before they moved into the
    /// database (ADR 65); only read, to import them (`TINY_MAIL_DIR`,
    /// default `mail`; `/data/mail` in compose).
    pub mail_dir: PathBuf,
    /// Explicit dev mode (`TINY_DEV=1`): enables "Simulate inbound mail".
    pub dev: bool,
    /// Stack users (tiny-auth), for the manual-forward rule.
    pub staff: StaffDirectory,
    /// `TINY_MAIL_AUTHSERV_ID`: the receiving servers whose word on a
    /// sender is believed (see [`sender`]).
    pub authserv: sender::AuthServers,
    /// `TINY_ALLOW_INTERNAL_HOSTS`: whether a mailbox's servers may be
    /// inside the server's own network (default: refused).
    pub internal_hosts: InternalHosts,
    /// The network (or a fake in tests).
    pub backend: Arc<dyn MailBackend>,
    /// `TINY_CRM_SECRET_KEY`: seals mailbox credentials at rest.
    pub secret_key: Option<SecretKey>,
    /// `TINY_MAIL_POLL_SECS` (default 60).
    pub poll_secs: u64,
    /// Larger messages are logged and skipped (default 25 MB).
    pub max_message_bytes: u32,
    /// At most this many messages per mailbox and poll (default 200).
    pub max_per_poll: usize,
    /// `TINY_MAIL_DAILY_MAX_MAILS` and `TINY_MAIL_DAILY_MAX_BYTES`: what
    /// one mailbox may store per day before its fetch pauses until the
    /// next (see [`usage`]); 0 is no limit.
    pub daily_max_mails: u64,
    pub daily_max_bytes: u64,
    /// tiny-calendar, which gets the answers to its invitations
    /// (see [`calendar`]); `None` in tests.
    pub calendar: Option<tiny_calendar_client::TinyCalendarClient>,
    /// The browser-facing base URL (`TINY_CRM_PUBLIC_URL`), for the
    /// OAuth redirect `…/mailboxes/oauth/callback`.
    pub public_url: String,
    /// HTTP client for OAuth token endpoints.
    pub http: reqwest::Client,
    /// Test hook: replaces the providers' authorize/token URLs.
    pub oauth_endpoints: Option<(String, String)>,
    /// OAuth flows in progress, by `state`.
    pub oauth_pending: Arc<Mutex<HashMap<String, oauth_flow::Pending>>>,
    /// Mailboxes being fetched right now (one fetch per mailbox).
    pub busy: Arc<Mutex<HashSet<i64>>>,
    /// Wakes the outbox worker when a reply is queued or retried.
    pub outbox_wake: Arc<tokio::sync::Notify>,
    /// OAuth access tokens by mailbox id, with their expiry.
    pub access_tokens: Arc<Mutex<HashMap<i64, (String, std::time::Instant)>>>,
}

impl MailSettings {
    /// From the environment. Fails on a malformed `TINY_CRM_SECRET_KEY`.
    pub fn from_env() -> Result<Self, String> {
        let poll_secs = tiny_core::config::get("TINY_MAIL_POLL_SECS")
            .filter(|v| !v.trim().is_empty())
            .map(|v| v.trim().parse::<u64>().map_err(|_| format!("TINY_MAIL_POLL_SECS={v} is not a number")))
            .transpose()?
            .unwrap_or(60)
            .max(5);
        let dev = tiny_core::config::dev_mode();
        let internal_hosts = InternalHosts::from_env();
        Ok(Self {
            mail_dir: PathBuf::from(tiny_core::config::env_or("TINY_MAIL_DIR", "mail")),
            dev,
            secret_key: SecretKey::from_env()?,
            poll_secs,
            daily_max_mails: tiny_core::config::parse_or("TINY_MAIL_DAILY_MAX_MAILS", usage::DEFAULT_DAILY_MAX_MAILS),
            daily_max_bytes: tiny_core::config::parse_or("TINY_MAIL_DAILY_MAX_BYTES", usage::DEFAULT_DAILY_MAX_BYTES),
            public_url: tiny_core::config::service_url("TINY_CRM_PUBLIC_URL", "http://127.0.0.1:3000").trim_end_matches('/').to_string(),
            authserv: sender::AuthServers::from_env(),
            calendar: Some(calendar::client_from_env()),
            ..Self::base(real_backend(internal_hosts), internal_hosts)
        })
    }

    /// Settings for tests: old raw mail files under `dir`, the given backend, a
    /// fixed secret key, dev mode off.
    pub fn for_tests(dir: impl Into<PathBuf>) -> Self {
        Self {
            mail_dir: dir.into(),
            secret_key: Some(SecretKey::from_config("test-key-0123456789abcdef0123456789").unwrap()),
            ..Self::base(Arc::new(tiny_mail_core::FakeBackend::new()), InternalHosts::Refuse)
        }
    }

    fn base(backend: Arc<dyn MailBackend>, internal_hosts: InternalHosts) -> Self {
        Self {
            mail_dir: PathBuf::from("mail"),
            dev: false,
            staff: StaffDirectory::default(),
            authserv: sender::AuthServers::default(),
            calendar: None,
            internal_hosts,
            backend,
            secret_key: None,
            poll_secs: 60,
            max_message_bytes: 25 * 1024 * 1024,
            max_per_poll: 200,
            daily_max_mails: usage::DEFAULT_DAILY_MAX_MAILS,
            daily_max_bytes: usage::DEFAULT_DAILY_MAX_BYTES,
            public_url: "http://127.0.0.1:3000".to_string(),
            http: reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build().unwrap_or_default(),
            oauth_endpoints: None,
            oauth_pending: Arc::default(),
            busy: Arc::default(),
            outbox_wake: Arc::default(),
            access_tokens: Arc::default(),
        }
    }

    pub fn with_backend(mut self, backend: Arc<dyn MailBackend>) -> Self {
        self.backend = backend;
        self
    }

    /// Whether mailboxes may use servers inside the server's own
    /// network; tests with a mail server on `localhost` allow it.
    pub fn with_internal_hosts(mut self, hosts: InternalHosts) -> Self {
        self.internal_hosts = hosts;
        self
    }

    /// The OAuth provider for a mailbox (test endpoints applied).
    pub fn provider(&self, auth_kind: &str, tenant: &str) -> Option<tiny_mail_core::oauth::Provider> {
        let mut p = tiny_mail_core::oauth::Provider::for_kind(auth_kind, tenant)?;
        if let Some((authorize, token)) = &self.oauth_endpoints {
            p.authorize_url = authorize.clone();
            p.token_url = token.clone();
        }
        Some(p)
    }

    /// The OAuth redirect URI registered in the org's app.
    pub fn oauth_redirect_uri(&self) -> String {
        format!("{}/mailboxes/oauth/callback", self.public_url)
    }
}

/// The real network for mailboxes. Their hosts are entered by people,
/// so unless `hosts` allows it, a connection is made only to addresses
/// outside the server's own network: the name is resolved here, every
/// address checked, and the connection goes to those addresses.
pub fn real_backend(hosts: InternalHosts) -> Arc<dyn MailBackend> {
    if hosts.allowed() {
        return Arc::new(tiny_mail_core::RealBackend::default());
    }
    Arc::new(tiny_mail_core::RealBackend::with_resolver(Arc::new(move |host: String, port: u16| {
        Box::pin(async move {
            tiny_core::net::resolve_checked(&host, port, hosts).await.map_err(|e| tiny_mail_core::MailError::Connect(e.to_string()))
        })
    })))
}

/// Why a mailbox's server may not be saved: the validation code and
/// the host it is about.
pub async fn check_hosts(input: &tiny_crm_api::MailboxInput, hosts: InternalHosts) -> Result<(), tiny_crm_api::ValidationError> {
    for host in [input.imap_host.trim(), input.smtp_host.trim()] {
        if tiny_core::net::check_at_save(host, hosts).await.is_err() {
            return Err(tiny_crm_api::ValidationError::new("mailbox-host-internal").arg("host", host));
        }
    }
    Ok(())
}

/// The email addresses of stack users (tiny-auth accounts). A mail
/// that one of them forwarded by hand gets the forwarded message's
/// sender as requester; anyone else's forward stays their own ticket.
#[derive(Clone, Default)]
pub struct StaffDirectory {
    emails: Arc<RwLock<HashSet<String>>>,
    users: Arc<RwLock<Vec<UserSummary>>>,
    /// tiny-auth's groups, for the mailbox access picker (ADR 37).
    groups: Arc<RwLock<Option<Vec<tiny_auth_client::api::GroupSummary>>>>,
}

impl StaffDirectory {
    pub fn is_staff(&self, email: &str) -> bool {
        self.emails.read().map(|set| set.contains(&email.trim().to_ascii_lowercase())).unwrap_or(false)
    }

    /// Replace the known staff addresses.
    pub fn set<I: IntoIterator<Item = String>>(&self, emails: I) {
        if let Ok(mut set) = self.emails.write() {
            *set = emails.into_iter().map(|e| e.trim().to_ascii_lowercase()).collect();
        }
    }

    /// Replace the whole directory (from tiny-auth `GET /api/v1/users`).
    pub fn set_users(&self, users: Vec<UserSummary>) {
        self.set(users.iter().map(|u| u.email.clone()));
        if let Ok(mut list) = self.users.write() {
            *list = users;
        }
    }

    /// The last known directory, by name.
    pub fn users(&self) -> Vec<UserSummary> {
        let mut users = self.users.read().map(|u| u.clone()).unwrap_or_default();
        users.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.email.cmp(&b.email)));
        users
    }

    /// The last known groups, by name; `None` if they never loaded.
    pub fn groups(&self) -> Option<Vec<tiny_auth_client::api::GroupSummary>> {
        let mut groups = self.groups.read().ok().and_then(|g| g.clone())?;
        groups.sort_by_key(|g| g.name.to_lowercase());
        Some(groups)
    }

    pub fn set_groups(&self, groups: Vec<tiny_auth_client::api::GroupSummary>) {
        if let Ok(mut g) = self.groups.write() {
            *g = Some(groups);
        }
    }

    /// Reload the groups (the client caches them for a minute).
    pub async fn refresh_groups(&self, auth: &tiny_auth_client::AuthClient) {
        match auth.list_groups().await {
            Ok(Some(groups)) => self.set_groups(groups),
            Ok(None) => {}
            Err(e) => tracing::warn!(error = %e, "loading the groups from tiny-auth failed"),
        }
    }

    /// Load the directory from tiny-auth (with the stack secret).
    /// Returns false when it can't (auth off, no secret, unreachable);
    /// the last known list then stays.
    pub async fn refresh(&self, auth: &tiny_auth_client::AuthClient) -> bool {
        self.refresh_groups(auth).await;
        match auth.list_users().await {
            Ok(Some(users)) => {
                self.set_users(users);
                true
            }
            Ok(None) => false,
            Err(e) => {
                tracing::warn!(error = %e, "loading the user directory from tiny-auth failed");
                false
            }
        }
    }
}

/// Keep the staff directory fresh (every 5 minutes) for the forward
/// rule and the mailbox member picker.
pub fn spawn_staff_refresh(staff: StaffDirectory, auth: tiny_auth_client::AuthClient) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            staff.refresh(&auth).await;
            tokio::time::sleep(std::time::Duration::from_secs(300)).await;
        }
    })
}

/// Startup check (plan: "required as soon as a mailbox exists"): when
/// any mailbox has a stored secret, `TINY_CRM_SECRET_KEY` must be set
/// and must open it — fail loudly rather than run unable to log in.
pub async fn startup_secret_guard(pool: &sqlx::SqlitePool, key: Option<&SecretKey>) -> Result<(), String> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, CASE
             WHEN imap_password_enc <> '' THEN 'imap_password:' || imap_password_enc
             WHEN smtp_password_enc <> '' THEN 'smtp_password:' || smtp_password_enc
             WHEN oauth_client_secret_enc <> '' THEN 'oauth_client_secret:' || oauth_client_secret_enc
             ELSE 'oauth_refresh_token:' || oauth_refresh_token_enc END
         FROM mailboxes
         WHERE imap_password_enc <> '' OR smtp_password_enc <> ''
            OR oauth_client_secret_enc <> '' OR oauth_refresh_token_enc <> ''",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("checking mailbox secrets: {e}"))?;
    let Some((id, field_and_value)) = rows.first() else {
        return Ok(());
    };
    let Some(key) = key else {
        return Err(format!(
            "{} mailbox(es) have stored credentials but TINY_CRM_SECRET_KEY is not set; \
             set the key they were saved with",
            rows.len()
        ));
    };
    let (field, value) = field_and_value.split_once(':').unwrap_or(("", ""));
    key.open(&secrets::slot(*id, field), value).map(|_| ()).map_err(|e| format!("mailbox {id}: {e}"))
}
