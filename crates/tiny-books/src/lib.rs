//! tiny-books library, separated from the binary so tests can boot a
//! real server in-process (ADR 85): receipts and suppliers' invoices,
//! from handing them in to having checked them (plan receipts.md).
//!
//! One router serves:
//!   - the web UI                    at /
//!   - the REST API (JSON)           at /api/v1
//!   - the MCP server (reading only) at /mcp

pub mod access;
pub mod api;
pub mod bank;
pub mod billing;
pub mod db;
pub mod einvoice;
pub mod handover;
pub mod i18n;
pub mod mailbox;
pub mod mcp;
pub mod reading;
pub mod service;
pub mod web;
mod web_bank;
mod web_billing;
mod web_mailbox;
mod web_reading;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
use tiny_files_client::TinyFilesClient;
use tower_http::trace::TraceLayer;

use crate::access::Person;

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    /// tiny-files, which keeps the originals.
    files: TinyFilesClient,
    /// Lets this app lock a file there (ADR 86).
    stack_secret: Option<String>,
    /// tiny-projects, for the names of projects.
    pub projects_url: String,
    /// tiny-orders, for billing a receipt on (ADR 102), and tiny-crm, for
    /// its customers. Empty: not there.
    pub orders_url: String,
    pub crm_url: String,
    /// tiny-auth: the groups to choose the tax adviser's from. Set by
    /// [`app_with_auth`].
    pub auth: tiny_auth_client::AuthClient,
    /// Reading receipts (ADR 103): what it needs from the environment.
    pub reading: reading::Reading,
    /// The mail server receipts come from (ADR 104), or a fake in tests.
    pub mail: Arc<dyn tiny_mail_core::MailBackend>,
    /// ZIP files are put together a few at a time.
    zips: Arc<tokio::sync::Semaphore>,
}

impl AppState {
    pub fn new(pool: SqlitePool, files_url: &str, projects_url: &str, stack_secret: Option<String>) -> Self {
        // An upload may take a while, a server that hangs may not.
        let http = reqwest::Client::builder().timeout(Duration::from_secs(60)).build().expect("reqwest client builds");
        Self {
            pool,
            files: TinyFilesClient::new(files_url).with_http(http),
            stack_secret,
            projects_url: projects_url.to_string(),
            orders_url: String::new(),
            crm_url: String::new(),
            auth: tiny_auth_client::AuthClient::disabled(),
            reading: reading::Reading::new(None, tiny_core::net::InternalHosts::Refuse),
            mail: mailbox::backend(tiny_core::net::InternalHosts::Refuse),
            zips: Arc::new(tokio::sync::Semaphore::new(2)),
        }
    }

    /// Where to bill receipts on, and to whom.
    pub fn with_billing(self, orders_url: &str, crm_url: &str) -> Self {
        Self { orders_url: orders_url.to_string(), crm_url: crm_url.to_string(), ..self }
    }

    /// What reading receipts needs (ADR 103).
    pub fn with_reading(self, reading: reading::Reading) -> Self {
        Self { mail: mailbox::backend(reading.hosts), reading, ..self }
    }

    /// Another mail server (tests).
    pub fn with_mail(self, mail: Arc<dyn tiny_mail_core::MailBackend>) -> Self {
        Self { mail, ..self }
    }

    /// `TINY_FILES_URL`, `TINY_PROJECTS_URL`, `TINY_ORDERS_URL`,
    /// `TINY_CRM_URL` and `TINY_STACK_SECRET`.
    pub fn from_env(pool: SqlitePool) -> Self {
        Self::new(
            pool,
            &tiny_core::config::service_url("TINY_FILES_URL", "http://127.0.0.1:3006"),
            &tiny_core::config::service_url("TINY_PROJECTS_URL", "http://127.0.0.1:3001"),
            tiny_core::config::stack_secret_from_env(),
        )
        .with_billing(
            &tiny_core::config::service_url("TINY_ORDERS_URL", "http://127.0.0.1:3002"),
            &tiny_core::config::service_url("TINY_CRM_URL", "http://127.0.0.1:3000"),
        )
    }

    fn files_with(&self, token: Option<&String>) -> TinyFilesClient {
        match token {
            Some(t) => self.files.clone().with_token(t),
            None => self.files.clone(),
        }
    }

    /// tiny-files as this person: it checks what they may do.
    pub fn files_as(&self, who: &Person) -> TinyFilesClient {
        self.files_with(who.token.as_ref())
    }

    /// tiny-files as this app: for locking a checked receipt's file, and
    /// for originals this app has already decided someone may see (the tax
    /// adviser, a handover), because tiny-files shows guests none.
    pub fn files_as_app(&self) -> TinyFilesClient {
        self.files_with(self.stack_secret.as_ref())
    }
}

/// Build the full application router. The only guests let in are the tax
/// adviser's (ADR 88).
pub fn app(state: AppState) -> Router {
    app_with_auth(state, tiny_auth_client::AuthClient::from_env())
}

/// Like [`app`], with an explicit auth client (tests).
pub fn app_with_auth(state: AppState, auth: tiny_auth_client::AuthClient) -> Router {
    let auth = auth.with_guests(); // `guests_mw` picks them
    let state = AppState { auth: auth.clone(), ..state };
    let mcp_state = state.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok::<mcp::BooksMcp, std::io::Error>(mcp::BooksMcp::new(mcp_state.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("books")),
    );
    Router::new()
        .merge(web::router())
        .nest("/api/v1", api::router())
        .nest_service("/mcp", mcp_service)
        .merge(tiny_ui::suite_routes())
        .layer(axum::middleware::from_fn_with_state(state.clone(), access::guests_mw))
        .layer(axum::middleware::from_fn_with_state(auth, tiny_auth_client::auth_mw))
        // Nothing gets past this one while the org doesn't use the app
        // (ADR 97), so it comes after every route.
        .layer(axum::middleware::from_fn_with_state("books", tiny_ui::features_mw))
        .layer(axum::middleware::from_fn_with_state(
            tiny_ui::DevToolbar::from_env("tiny-books", vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health")]),
            tiny_ui::dev_toolbar_mw,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// The sqlx migrator for this app's migrations.
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!()
}

/// Spawn the app on an ephemeral localhost port.
pub async fn spawn_ephemeral(state: AppState) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    serve_on(listener, app_with_auth(state, tiny_auth_client::AuthClient::disabled()))
}

/// Serve `router` on a listener that is bound already, so a test can tell
/// tiny-files this app's address before it starts.
pub fn serve_on(listener: tokio::net::TcpListener, router: Router) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok((addr, handle))
}
