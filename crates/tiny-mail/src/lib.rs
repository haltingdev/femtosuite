//! tiny-mail library, separated from the binary so tests can boot a
//! real server in-process (ADR 77). So far: the domain assistant, which
//! says what DNS records a domain needs for its mail provider and keeps
//! an eye on them, and email addresses on those domains, created by a
//! service the operator runs (ADR 82). The mail program follows (plan
//! mail.md).
//!
//! One router serves:
//!   - the web UI                    at /
//!   - the REST API (JSON)           at /api/v1
//!   - the MCP server                at /mcp

pub mod addresses;
pub mod api;
pub mod db;
pub mod entry;
pub mod i18n;
pub mod mcp;
pub mod presets;
pub mod service;
pub mod web;

use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
use tiny_mail_core::domain::DnsLookup;
use tiny_mail_provisioner_client::Provisioner;
use tower_http::trace::TraceLayer;

/// The request's caller, as stored by the auth middleware.
pub type CallerExt = Option<axum::Extension<tiny_auth_client::Caller>>;

pub fn caller(c: &CallerExt) -> Option<&tiny_auth_client::Caller> {
    c.as_ref().map(|c| &c.0)
}

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    /// tiny-auth: sessions, and notices to the admins.
    pub auth: tiny_auth_client::AuthClient,
    pub dns: Arc<dyn DnsLookup>,
    /// Creates addresses; `None` when this instance has no such service.
    pub provisioner: Option<Provisioner>,
    /// tiny-crm, where the team's addresses become shared mailboxes.
    pub crm_url: String,
    /// Held while an address changes, so that two changes can't leave a
    /// password with someone who no longer has the address.
    pub changing: Arc<tokio::sync::Mutex<()>>,
}

impl AppState {
    pub fn new(pool: SqlitePool, dns: Arc<dyn DnsLookup>) -> Self {
        Self {
            pool,
            auth: tiny_auth_client::AuthClient::disabled(),
            dns,
            provisioner: None,
            crm_url: tiny_core::config::service_url("TINY_CRM_URL", "http://127.0.0.1:3000"),
            changing: Arc::default(),
        }
    }

    pub fn with_provisioner(self, provisioner: Option<Provisioner>) -> Self {
        Self { provisioner, ..self }
    }

    /// For the background checks, which don't go through [`app`].
    pub fn with_auth(self, auth: tiny_auth_client::AuthClient) -> Self {
        Self { auth, ..self }
    }
}

/// Build the full application router. tiny-mail is closed to guests.
pub fn app(state: AppState) -> Router {
    app_with_auth(state, tiny_auth_client::AuthClient::from_env())
}

/// Like [`app`], with an explicit auth client (tests).
pub fn app_with_auth(state: AppState, auth: tiny_auth_client::AuthClient) -> Router {
    let state = AppState { auth: auth.clone(), ..state };
    let mcp_state = state.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok::<mcp::MailMcp, std::io::Error>(mcp::MailMcp::new(mcp_state.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("mail")),
    );
    Router::new()
        .merge(web::router())
        .nest("/api/v1", api::router())
        .nest_service("/mcp", mcp_service)
        .merge(tiny_ui::suite_routes())
        .layer(axum::middleware::from_fn_with_state(auth, tiny_auth_client::auth_mw))
        // Nothing gets past this one while the org doesn't use the app
        // (ADR 97), so it comes after every route.
        .layer(axum::middleware::from_fn_with_state("mail", tiny_ui::features_mw))
        .layer(axum::middleware::from_fn_with_state(
            tiny_ui::DevToolbar::from_env("tiny-mail", vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health")]),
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
    spawn_router(app_with_auth(state, tiny_auth_client::AuthClient::disabled())).await
}

/// Like [`spawn_ephemeral`], behind a given auth client (tests).
pub async fn spawn_ephemeral_with_auth(
    state: AppState,
    auth: tiny_auth_client::AuthClient,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn_router(app_with_auth(state, auth)).await
}

async fn spawn_router(router: Router) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok((addr, handle))
}
