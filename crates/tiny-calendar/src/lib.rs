//! tiny-calendar library, separated from the binary so tests can boot a
//! real server in-process (ADR 79). Appointments of people and teams
//! (plan calendar.md).
//!
//! One router serves:
//!   - the web UI                    at /
//!   - the REST API (JSON)           at /api/v1
//!   - the MCP server                at /mcp
//!   - calendars to subscribe to     at /feed (without signing in)
//!   - booking pages                 at /book (without signing in)
//!   - calendar programs (CalDAV)    at /dav (with an app password)

pub mod access;
pub mod api;
pub mod booking;
pub mod convert;
pub mod dav;
pub mod db;
pub mod feeds;
pub mod i18n;
pub mod invitations;
pub mod mcp;
pub mod outside;
pub mod person;
pub mod reminders;
pub mod service;
pub mod suite;
pub mod web;

use std::sync::Arc;

use axum::routing::any;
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

/// Where people and their programs reach the calendar.
pub fn public_url() -> String {
    let own = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "calendar");
    own.map(|a| a.public_url.trim_end_matches('/').to_string()).unwrap_or_default()
}

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    /// tiny-auth: sessions, the names of people, and groups.
    pub auth: tiny_auth_client::AuthClient,
    /// Where the other apps are (`suite`).
    pub apps: Arc<[tiny_core::config::SuiteApp]>,
    /// How calendars people keep elsewhere are read.
    pub outside: outside::Settings,
    /// How often someone outside used a booking page lately.
    pub visits: booking::Visits,
}

impl AppState {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            auth: tiny_auth_client::AuthClient::disabled(),
            apps: tiny_core::config::suite_apps().into(),
            outside: outside::Settings::new(None, tiny_core::net::InternalHosts::Refuse),
            visits: booking::Visits::default(),
        }
    }
}

/// Build the full application router. Guests get in: every read filters
/// by who asks (`access`).
pub fn app(state: AppState) -> Router {
    app_with_auth(state, tiny_auth_client::AuthClient::from_env().with_guests())
}

/// Like [`app`], with an explicit auth client (tests).
pub fn app_with_auth(state: AppState, auth: tiny_auth_client::AuthClient) -> Router {
    let state = AppState { auth: auth.clone(), ..state };
    let mcp_state = state.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok::<mcp::CalendarMcp, std::io::Error>(mcp::CalendarMcp::new(mcp_state.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("calendar")),
    );
    Router::new()
        .merge(web::router())
        .nest("/api/v1", api::router())
        .nest_service("/mcp", mcp_service)
        .merge(tiny_ui::suite_routes())
        .route("/.well-known/caldav", any(dav::discover))
        .route("/dav/", any(dav::handle))
        .route("/dav/{*path}", any(dav::handle))
        // Subscriptions and answers to invitations check the token in
        // their address (ADR 91, ADR 93), and
        // calendar programs sign in with an app password (ADR 92).
        .layer(axum::middleware::from_fn_with_state(
            auth.with_open_prefix(feeds::PREFIX)
                .with_open_prefix(invitations::PREFIX)
                .with_open_prefix(booking::PREFIX)
                .with_open_prefix(dav::PREFIX)
                .with_open_prefix(dav::WELL_KNOWN),
            tiny_auth_client::auth_mw,
        ))
        // Nothing gets past this one while the org doesn't use the app
        // (ADR 97), so it comes after every route.
        .layer(axum::middleware::from_fn_with_state("calendar", tiny_ui::features_mw))
        .layer(axum::middleware::from_fn_with_state(
            tiny_ui::DevToolbar::from_env("tiny-calendar", vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health")]),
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
        // With the address of each client, as `tiny_core::serve` does.
        let _ = axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>()).await;
    });
    Ok((addr, handle))
}
