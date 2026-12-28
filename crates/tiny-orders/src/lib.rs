//! tiny-orders library: the application itself, separated from the
//! binary so integration tests can embed and drive a real server
//! in-process (see `tests/`).
//!
//! One router serves three interfaces backed by the same SQLite database:
//!   - server-rendered web UI        at /
//!   - REST API (JSON)               at /api/v1
//!   - MCP server (streamable HTTP)  at /mcp
//!
//! Additionally the app talks to:
//!   - external order sources (ADR 18): orders arrive by fetch
//!     (GET {base_url}/orders on a configured source) or by push
//!     (external systems POST to /api/v1/sources/{id}/ingest with the
//!     source's ingest token) — the external system is the source of
//!     truth; sources are configured via the UI/REST API, stored in
//!     the database
//!   - tiny-crm's REST API (via `CrmLink`) to match orders to contacts
//!     by email at ingest time and resolve customer names at read time

pub mod api;
pub mod bank;
pub mod billing;
pub mod clock;
pub mod crm;
pub mod db;
pub mod einvoice;
pub mod external;
pub mod i18n;
pub mod invoices;
pub mod mcp;
pub mod pdf;
pub mod quote_links;
pub mod quotes;
pub mod rates;
pub mod receipt_lines;
pub mod recurring;
pub mod web;
pub mod zugferd;

use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

use crm::CrmLink;
use tiny_core::net::InternalHosts;

/// The request's caller, as resolved by the stack auth middleware
/// (ADR 24). Handlers take it as an extractor.
pub type CallerExt = Option<axum::Extension<tiny_auth_client::Caller>>;

/// Require a capability (fails closed when no caller is resolved).
pub fn require_capability(caller: &CallerExt, capability: &str) -> tiny_core::error::AppResult<()> {
    tiny_auth_client::require_capability(caller.as_ref().map(|c| &c.0), capability)
}

/// The capability a status change needs: `paid` records a payment
/// (plan B20), everything else is issuing.
pub fn status_capability(to: &str) -> &'static str {
    if to == "paid" {
        "orders.payments.record"
    } else {
        "orders.invoices.issue"
    }
}

/// Whether the caller may change the settings: seller details and
/// sending (ADR 40, 43; `orders.settings.manage`, plan settings.md).
/// Everyone else reads them.
pub fn can_manage_settings(caller: &CallerExt) -> bool {
    caller.as_ref().is_some_and(|c| c.0.can("orders.settings.manage"))
}

/// Whether the caller may create, change and delete invoices
/// (ADR 37); everyone else reads them.
pub fn can_issue(caller: &CallerExt) -> bool {
    caller.as_ref().is_some_and(|c| c.0.can("orders.invoices.issue"))
}

/// Whether the caller may change service types, rates and rounding
/// (plan B22).
pub fn can_manage_rates(caller: &CallerExt) -> bool {
    caller.as_ref().is_some_and(|c| c.0.can("orders.rates.manage"))
}

/// Whether the caller may write quotes: create, change, finalise and
/// delete drafts (plan quotes.md, Q11). Everyone else reads them.
pub fn can_manage_quotes(caller: &CallerExt) -> bool {
    caller.as_ref().is_some_and(|c| c.0.can("orders.quotes.manage"))
}

/// Whether the caller sees bill rates (B22): who changes them, and who
/// writes invoices or quotes. Other members don't see prices.
pub fn can_read_rates(caller: &CallerExt) -> bool {
    can_manage_rates(caller) || can_issue(caller) || can_manage_quotes(caller)
}

/// `can_read_rates`, as a 403 (401 without a caller).
pub fn require_rates_read(caller: &CallerExt) -> tiny_core::error::AppResult<()> {
    match caller {
        Some(_) if can_read_rates(caller) => Ok(()),
        _ => crate::require_capability(caller, "orders.rates.manage"),
    }
}

/// Whether the caller may record and delete payments (plan B20).
pub fn can_record_payments(caller: &CallerExt) -> bool {
    caller.as_ref().is_some_and(|c| c.0.can("orders.payments.record"))
}

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub crm: CrmLink,
    /// tiny-auth, for the org logo issued invoices carry (plan
    /// settings.md, step 6).
    pub auth: tiny_auth_client::AuthClient,
    /// `TINY_ALLOW_INTERNAL_HOSTS`: whether an order source may be
    /// inside the server's own network (default: refused).
    pub internal_hosts: InternalHosts,
    /// tiny-books, which takes the outgoing bank transactions (ADR 98).
    pub books_url: String,
}

/// `TINY_BOOKS_URL`.
pub fn books_url_from_env() -> String {
    tiny_core::config::service_url("TINY_BOOKS_URL", "http://127.0.0.1:3009")
}

/// Build the full application router (web UI + REST API + MCP + static).
/// Guests are not let in (plan permissions.md step 5).
pub fn app(pool: SqlitePool, crm: CrmLink) -> Router {
    app_with_auth(pool, crm, tiny_auth_client::AuthClient::from_env())
}

/// [`app`] behind a given auth client (tests use a fake tiny-auth).
pub fn app_with_auth(pool: SqlitePool, crm: CrmLink, auth: tiny_auth_client::AuthClient) -> Router {
    app_with(pool, crm, auth, InternalHosts::from_env(), books_url_from_env())
}

/// [`app_with_auth`] with the rule for order sources and tiny-books given
/// instead of read from the environment (tests fetch from fake shops on
/// loopback, and write into no tiny-books that happens to run).
pub fn app_with(
    pool: SqlitePool,
    crm: CrmLink,
    auth: tiny_auth_client::AuthClient,
    internal_hosts: InternalHosts,
    books_url: String,
) -> Router {
    let state = AppState { pool: pool.clone(), crm: crm.clone(), auth: auth.clone(), internal_hosts, books_url };

    // MCP server: a fresh handle per client session, all sharing state.
    let mcp_pool = pool.clone();
    let mcp_crm = crm.clone();
    let mcp_auth = auth.clone();
    let mcp_service = StreamableHttpService::new(
        move || {
            Ok::<mcp::OrdersMcp, std::io::Error>(mcp::OrdersMcp::new(mcp_pool.clone(), mcp_crm.clone(), mcp_auth.clone(), internal_hosts))
        },
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("orders")),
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
        // Push ingest endpoint (ADR 18): mounted AFTER the auth layer
        // so external systems can reach it without a stack session.
        // axum only applies `layer` to routes added BEFORE it; this
        // handler authenticates callers with the source's ingest
        // token itself. (Verified by tests/ingest_auth.rs.)
        .route("/api/v1/sources/{id}/ingest", axum::routing::post(api::ingest_orders))
        // Nothing gets past this one while the org doesn't use the app
        // (ADR 97), so it comes after every route.
        .layer(axum::middleware::from_fn_with_state("orders", tiny_ui::features_mw))
        // Dev toolbar (ADR 19): fixed bottom bar on every page when
        // TINY_DEV=1 — dev-mode indicator + per-app tools. Injected
        // into HTML responses only; JSON/partials pass through.
        .layer(axum::middleware::from_fn_with_state(
            tiny_ui::DevToolbar::from_env(
                "tiny-orders",
                vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health"), tiny_ui::DevToolbarItem::new("sources", "/sources")],
            ),
            tiny_ui::dev_toolbar_mw,
        ))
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

/// Like [`spawn_ephemeral`], behind a given auth client (tests).
pub async fn spawn_ephemeral_with_auth(
    pool: SqlitePool,
    crm: CrmLink,
    auth: tiny_auth_client::AuthClient,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn_ephemeral_with(pool, crm, auth, InternalHosts::from_env()).await
}

/// Like [`spawn_ephemeral_with_auth`], with a tiny-books (tests).
pub async fn spawn_ephemeral_with_books(
    pool: SqlitePool,
    crm: CrmLink,
    auth: tiny_auth_client::AuthClient,
    books_url: &str,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn(app_with(pool, crm, auth, InternalHosts::from_env(), books_url.to_string())).await
}

/// Like [`spawn_ephemeral_with_auth`], with the rule for order sources
/// given (tests that fetch from a fake shop on loopback allow it).
pub async fn spawn_ephemeral_with(
    pool: SqlitePool,
    crm: CrmLink,
    auth: tiny_auth_client::AuthClient,
    internal_hosts: InternalHosts,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    // Nobody listens on port 9.
    spawn(app_with(pool, crm, auth, internal_hosts, "http://127.0.0.1:9".into())).await
}

async fn spawn(router: Router) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok((addr, handle))
}

/// Spawn the app without sign-in (tests) on an ephemeral localhost port. Returns the bound
/// address and the server task handle.
pub async fn spawn_ephemeral(pool: SqlitePool, crm: CrmLink) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn_ephemeral_with_auth(pool, crm, tiny_auth_client::AuthClient::disabled()).await
}
