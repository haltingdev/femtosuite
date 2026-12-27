//! tiny-projects library: the application itself, separated from the
//! binary so integration tests can embed and drive a real server
//! in-process (see `tests/interop.rs`, which boots tiny-projects next
//! to a real tiny-crm).
//!
//! One router serves three interfaces backed by the same SQLite database:
//!   - server-rendered web UI        at /
//!   - REST API (JSON)               at /api/v1
//!   - MCP server (streamable HTTP)  at /mcp
//!
//! Additionally the app talks to tiny-crm's REST API (via `CrmLink`)
//! to resolve CRM contact/deal names for linked tasks.

pub mod access;
pub mod api;
pub mod crm;
pub mod db;
pub mod i18n;
pub mod mcp;
pub mod service;
pub mod web;

use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

use crm::CrmLink;

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub crm: CrmLink,
    /// tiny-auth: sessions and the group directory (ADR 37).
    pub auth: tiny_auth_client::AuthClient,
}

/// Build the full application router (web UI + REST API + MCP + static).
/// Guests are let in: they see projects shared with their groups.
pub fn app(pool: SqlitePool, crm: CrmLink) -> Router {
    app_with_auth(pool, crm, tiny_auth_client::AuthClient::from_env().with_guests())
}

/// [`app`] behind a given auth client (tests use a fake tiny-auth).
pub fn app_with_auth(pool: SqlitePool, crm: CrmLink, auth: tiny_auth_client::AuthClient) -> Router {
    let state = AppState { pool: pool.clone(), crm: crm.clone(), auth: auth.clone() };

    // MCP server: a fresh handle per client session, all sharing the state.
    let mcp_state = state.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok::<mcp::ProjectsMcp, std::io::Error>(mcp::ProjectsMcp::new(mcp_state.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("projects")),
    );

    Router::new()
        .merge(web::router())
        .nest("/api/v1", api::router())
        .nest_service("/mcp", mcp_service)
        // Shared suite assets + app picker (tiny-ui, ADRs 3 and 8)
        .merge(tiny_ui::suite_routes())
        // Stack auth (ADR 17): validates session cookies / bearer tokens
        // against tiny-auth; fails closed. Disabled when TINY_AUTH_URL
        // is unset (local dev without the auth app).
        .layer(axum::middleware::from_fn_with_state(auth, tiny_auth_client::auth_mw))
        // Nothing gets past this one while the org doesn't use the app
        // (ADR 97), so it comes after every route.
        .layer(axum::middleware::from_fn_with_state("projects", tiny_ui::features_mw))
        // Dev toolbar (ADR 19): fixed bottom bar on every page when
        // TINY_DEV=1 — dev-mode indicator + per-app tools. Injected
        // into HTML responses only; JSON/partials pass through.
        .layer(axum::middleware::from_fn_with_state(
            tiny_ui::DevToolbar::from_env("tiny-projects", vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health")]),
            tiny_ui::dev_toolbar_mw,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// The sqlx migrator for this app's migrations (see tiny-crm::migrator).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!()
}

/// Like [`spawn_ephemeral`], behind a given auth client (tests).
pub async fn spawn_ephemeral_with_auth(
    pool: SqlitePool,
    crm: CrmLink,
    auth: tiny_auth_client::AuthClient,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app_with_auth(pool, crm, auth)).await;
    });
    Ok((addr, handle))
}

/// Spawn the app without sign-in (tests) on an ephemeral localhost port, wired to the given CRM
/// link. Returns the bound address and the server task handle.
pub async fn spawn_ephemeral(pool: SqlitePool, crm: CrmLink) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn_ephemeral_with_auth(pool, crm, tiny_auth_client::AuthClient::disabled().with_guests()).await
}
