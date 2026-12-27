//! tiny-time library: time tracking, separated from the binary so tests
//! can boot a real server in-process (ADR 38).
//!
//! One router serves:
//!   - the web UI                    at /
//!   - the REST API (JSON)           at /api/v1
//!   - the MCP server                at /mcp

pub mod access;
pub mod api;
pub mod clock;
pub mod dates;
pub mod db;
pub mod holidays;
pub mod i18n;
pub mod mcp;
pub mod names;
pub mod pay;
pub mod roster;
pub mod service;
pub mod service_types;
pub mod statement;
pub mod web;
pub mod worktime;

use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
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
    /// tiny-auth: sessions and the user directory (names).
    pub auth: tiny_auth_client::AuthClient,
    /// tiny-projects' REST API, for project and task names and pickers.
    pub projects_url: String,
    /// tiny-crm's REST API, for customer names; empty: not asked.
    pub crm_url: String,
    /// tiny-orders' REST API, for the service-type picker; empty: no
    /// picker.
    pub orders_url: String,
}

impl AppState {
    pub fn new(pool: SqlitePool, projects_url: impl Into<String>) -> Self {
        Self {
            pool,
            auth: tiny_auth_client::AuthClient::disabled(),
            projects_url: projects_url.into(),
            crm_url: String::new(),
            orders_url: String::new(),
        }
    }

    /// Ask tiny-crm at `url` for customer names.
    pub fn with_crm(self, url: impl Into<String>) -> Self {
        Self { crm_url: url.into(), ..self }
    }

    /// Ask tiny-orders at `url` for service types.
    pub fn with_orders(self, url: impl Into<String>) -> Self {
        Self { orders_url: url.into(), ..self }
    }
}

/// Build the full application router. tiny-time is closed to guests.
pub fn app(state: AppState) -> Router {
    app_with_auth(state, tiny_auth_client::AuthClient::from_env())
}

/// Like [`app`], with an explicit auth client (tests).
pub fn app_with_auth(state: AppState, auth: tiny_auth_client::AuthClient) -> Router {
    let state = AppState { auth: auth.clone(), ..state };
    let mcp_state = state.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok::<mcp::TimeMcp, std::io::Error>(mcp::TimeMcp::new(mcp_state.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("time")),
    );
    Router::new()
        .merge(web::router())
        .nest("/api/v1", api::router())
        .nest_service("/mcp", mcp_service)
        .merge(tiny_ui::suite_routes())
        .layer(axum::middleware::from_fn_with_state(auth, tiny_auth_client::auth_mw))
        // Nothing gets past this one while the org doesn't use the app
        // (ADR 97), so it comes after every route.
        .layer(axum::middleware::from_fn_with_state("time", tiny_ui::features_mw))
        .layer(axum::middleware::from_fn_with_state(
            tiny_ui::DevToolbar::from_env("tiny-time", vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health")]),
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
