//! tiny-crm library: the application itself, separated from the binary
//! so that integration tests (and other suite apps) can embed and drive
//! a real server in-process.
//!
//! One router serves three interfaces backed by the same SQLite database:
//!   - server-rendered web UI        at /
//!   - REST API (JSON)               at /api/v1
//!   - MCP server (streamable HTTP)  at /mcp

pub mod api;
pub mod consent;
pub mod db;
pub mod i18n;
pub mod import;
pub mod inbox;
pub mod integrations;
pub mod mail;
pub mod mcp;
pub mod orders;
pub mod projects;
pub mod secrets;
pub mod web;

use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

use integrations::Integrations;
use orders::OrdersLink;

/// Currency for new deals when none is given: the org's (tiny-auth,
/// plan settings.md), else `TINY_DEFAULT_CURRENCY`, else EUR. Server
/// configuration, so it lives here and not in the contract crate (ADR 4).
pub fn default_deal_currency() -> String {
    tiny_core::org::default_currency()
}
use projects::ProjectsLink;

/// The request's caller, as resolved by the stack auth middleware
/// (ADR 24). Handlers take it as an extractor.
pub type CallerExt = Option<axum::Extension<tiny_auth_client::Caller>>;

/// Require a capability (plan permissions.md; admins have all, fails
/// closed when no caller is resolved).
pub fn require_capability(caller: &CallerExt, capability: &str) -> tiny_core::error::AppResult<()> {
    tiny_auth_client::require_capability(caller.as_ref().map(|c| &c.0), capability)
}

/// Which tickets the caller may see (one rule for every read path).
pub fn viewer(caller: &CallerExt) -> db::Viewer {
    db::Viewer::from_caller(caller.as_ref().map(|c| &c.0))
}

/// The caller's audit label (`email`, `stack`, `dev`; empty if none).
pub fn caller_label(caller: &CallerExt) -> String {
    caller.as_ref().map(|c| c.0.label()).unwrap_or_default()
}

/// Who is acting, for message authors and the ticket history.
pub fn author(caller: &CallerExt) -> mail::outbox::Author {
    mail::outbox::Author::from_caller(caller.as_ref().map(|c| &c.0))
}

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub projects: ProjectsLink,
    pub orders: OrdersLink,
    pub mail: mail::MailSettings,
    pub integrations: Integrations,
    /// tiny-auth: the group directory and the mailbox member conversion.
    pub auth: tiny_auth_client::AuthClient,
}

/// Build the full application router (web UI + REST API + MCP + static),
/// with mail settings from the environment.
pub fn app(pool: SqlitePool, projects: ProjectsLink, orders: OrdersLink) -> Router {
    let settings = mail::MailSettings::from_env().unwrap_or_else(|e| panic!("mail settings: {e}"));
    app_with_mail(pool, projects, orders, settings)
}

/// [`app`] with explicit mail settings (tests, custom wiring).
pub fn app_with_mail(pool: SqlitePool, projects: ProjectsLink, orders: OrdersLink, mail_settings: mail::MailSettings) -> Router {
    let integrations = Integrations::from_env(&mail_settings);
    app_with(pool, projects, orders, mail_settings, integrations, tiny_auth_client::AuthClient::from_env())
}

/// [`app_with_mail`] with explicit integrations (their workers have to
/// be the same values) and stack auth client.
pub fn app_with(
    pool: SqlitePool,
    projects: ProjectsLink,
    orders: OrdersLink,
    mail_settings: mail::MailSettings,
    integrations: Integrations,
    auth: tiny_auth_client::AuthClient,
) -> Router {
    let dev_items = {
        let mut items = vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health")];
        if mail_settings.dev {
            items.push(tiny_ui::DevToolbarItem::new("simulate mail", "/dev/mail"));
        }
        items
    };
    let integration_routes = integrations.routes();
    let state = AppState {
        pool: pool.clone(),
        projects: projects.clone(),
        orders: orders.clone(),
        mail: mail_settings,
        integrations,
        auth: auth.clone(),
    };

    // MCP server: a fresh CrmMcp handle per client session, all sharing
    // the pool and the projects link.
    let mcp_pool = pool.clone();
    let mcp_projects = projects.clone();
    let mcp_mail = state.mail.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok::<mcp::CrmMcp, std::io::Error>(mcp::CrmMcp::new(mcp_pool.clone(), mcp_projects.clone(), mcp_mail.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("crm")),
    );

    Router::new()
        .merge(web::router())
        .merge(integration_routes)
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
        .layer(axum::middleware::from_fn_with_state("crm", tiny_ui::features_mw))
        // Dev toolbar (ADR 19): fixed bottom bar on every page when
        // TINY_DEV=1 — dev-mode indicator + per-app tools. Injected
        // into HTML responses only; JSON/partials pass through.
        .layer(axum::middleware::from_fn_with_state(tiny_ui::DevToolbar::from_env("tiny-crm", dev_items), tiny_ui::dev_toolbar_mw))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// The sqlx migrator for this app's migrations.
///
/// Exposed so tests and tooling can initialize a database exactly like
/// the binary does (the `sqlx::migrate!` macro resolves relative to
/// this crate, which is why it lives here).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!()
}

/// Spawn the app on an ephemeral localhost port, wired to the given
/// projects link. Returns the bound address and the server task handle.
pub async fn spawn_ephemeral(
    pool: SqlitePool,
    projects: ProjectsLink,
    orders: OrdersLink,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let mail_settings = mail::MailSettings::from_env().map_err(std::io::Error::other)?;
    let integrations = Integrations::from_env(&mail_settings);
    let router = app_with(pool, projects, orders, mail_settings, integrations, tiny_auth_client::AuthClient::disabled());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok((addr, handle))
}

/// [`spawn_ephemeral`] with explicit mail settings, no peer apps.
pub async fn spawn_ephemeral_with_mail(
    pool: SqlitePool,
    mail_settings: mail::MailSettings,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn_ephemeral_with_auth(pool, mail_settings, tiny_auth_client::AuthClient::disabled()).await
}

/// [`spawn_ephemeral_with_mail`] with an explicit auth client (tests
/// that need a non-admin caller, e.g. the stack secret).
pub async fn spawn_ephemeral_with_auth(
    pool: SqlitePool,
    mail_settings: mail::MailSettings,
    auth: tiny_auth_client::AuthClient,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let integrations = Integrations::from_env(&mail_settings);
    spawn_ephemeral_with_integrations(pool, mail_settings, integrations, auth).await
}

/// [`spawn_ephemeral_with_auth`] with explicit integrations.
pub async fn spawn_ephemeral_with_integrations(
    pool: SqlitePool,
    mail_settings: mail::MailSettings,
    integrations: Integrations,
    auth: tiny_auth_client::AuthClient,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let router =
        app_with(pool, ProjectsLink::new("http://127.0.0.1:1"), OrdersLink::new("http://127.0.0.1:1"), mail_settings, integrations, auth);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok((addr, handle))
}
