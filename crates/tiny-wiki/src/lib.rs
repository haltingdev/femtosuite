//! tiny-wiki library: the team wiki, separated from the binary so tests
//! can boot a real server in-process.
//!
//! One router serves:
//!   - the web UI                    at /
//!   - public share links            at /s/{token} (no sign-in)
//!   - the REST API (JSON)           at /api/v1
//!   - the MCP server                at /mcp

pub mod access;
pub mod api;
pub mod db;
pub mod i18n;
pub mod links;
pub mod markdown;
pub mod mcp;
pub mod service;
pub mod starters;
pub mod web;

use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

use links::SuiteLinks;

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub links: SuiteLinks,
    /// tiny-auth, for the group directory (page access).
    pub auth: tiny_auth_client::AuthClient,
}

/// Build the full application router.
pub fn app(pool: SqlitePool, links: SuiteLinks) -> Router {
    // Every read filters by the caller's groups (access.rs), so guests
    // may come in (ADR 37).
    app_with_auth(pool, links, tiny_auth_client::AuthClient::from_env().with_guests())
}

/// Like [`app`], with an explicit auth client (tests).
pub fn app_with_auth(pool: SqlitePool, links: SuiteLinks, auth: tiny_auth_client::AuthClient) -> Router {
    let state = AppState { pool: pool.clone(), links: links.clone(), auth: auth.clone() };

    let mcp_state = state.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok::<mcp::WikiMcp, std::io::Error>(mcp::WikiMcp::new(mcp_state.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("wiki")),
    );

    Router::new()
        .merge(web::router())
        .nest("/api/v1", api::router())
        .nest_service("/mcp", mcp_service)
        .merge(tiny_ui::suite_routes())
        // Stack auth (ADR 17); share links under /s/ are public by
        // design and check their own token.
        .layer(axum::middleware::from_fn_with_state(auth.with_open_prefix("/s/"), tiny_auth_client::auth_mw))
        // Nothing gets past this one while the org doesn't use the app
        // (ADR 97), so it comes after every route.
        .layer(axum::middleware::from_fn_with_state("wiki", tiny_ui::features_mw))
        .layer(axum::middleware::from_fn_with_state(
            tiny_ui::DevToolbar::from_env("tiny-wiki", vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health")]),
            tiny_ui::dev_toolbar_mw,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// The sqlx migrator for this app's migrations.
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!()
}

/// Empty the trash of pages older than 30 days, now and then daily.
pub fn spawn_trash_purge(pool: SqlitePool) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(24 * 3600));
        loop {
            tick.tick().await;
            match db::purge_trash(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(target: "audit", log = "audit", event = "page.purged", count = n, "removed pages from the trash"),
                Err(e) => tracing::warn!("trash purge failed: {e}"),
            }
        }
    });
}

/// Like [`spawn_ephemeral`], behind a given auth client (tests).
pub async fn spawn_ephemeral_with_auth(
    pool: SqlitePool,
    links: SuiteLinks,
    auth: tiny_auth_client::AuthClient,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app_with_auth(pool, links, auth)).await;
    });
    Ok((addr, handle))
}

/// Spawn the app without sign-in (tests) on an ephemeral localhost port.
pub async fn spawn_ephemeral(pool: SqlitePool, links: SuiteLinks) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn_ephemeral_with_auth(pool, links, tiny_auth_client::AuthClient::disabled().with_guests()).await
}
