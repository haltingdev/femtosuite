//! tiny-orders binary: configuration + startup. All application logic
//! lives in the library (`tiny_orders`).
//!
//! Configuration via environment variables:
//!   TINY_DB                  SQLite URL       (default: sqlite:tiny-orders.db)
//!   TINY_ADDR                bind address     (default: 127.0.0.1:3002)
//!   TINY_CRM_URL             tiny-crm API     (default: http://127.0.0.1:3000)
//!   TINY_ALLOW_INTERNAL_HOSTS  1: order sources may be inside the server's own network (default: refused)
//!   RUST_LOG                 log filter       (default: info)
//!
//! External order sources are NOT configured via env (ADR 18) — manage
//! them in the web UI at /sources or via the REST API.

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tiny_core::telemetry::init_tracing();

    // ADR 21: fail closed — without TINY_AUTH_URL, refuse to start
    // unless TINY_DEV=1 explicitly permits auth-off local dev.
    if let Err(msg) = tiny_auth_client::startup_auth_guard() {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }
    // Org language, time zone and currency from tiny-auth (plan settings.md).
    tiny_auth_client::AuthClient::from_env().spawn_org_refresh();

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-orders.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3002");
    // ADR 24: dev mode (auth off, sign-in links on pages) only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_orders::migrator()).await?;
    // Ingest tokens from before they were hashed: they keep working.
    let hashed = tiny_orders::db::hash_plain_ingest_tokens(&pool).await?;
    if hashed > 0 {
        tracing::info!("hashed {hashed} stored ingest token(s)");
    }
    let crm = tiny_orders::crm::CrmLink::from_env();
    // Recurring invoices are drafted by a job in the process (plan
    // reminders-recurring.md, R3).
    tiny_orders::recurring::spawn_job(tiny_orders::AppState {
        pool: pool.clone(),
        crm: crm.clone(),
        auth: tiny_auth_client::AuthClient::from_env(),
        internal_hosts: tiny_core::net::InternalHosts::from_env(),
        books_url: tiny_orders::books_url_from_env(),
    });
    let app = tiny_orders::app(pool, crm);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-orders listening on http://{addr}");
    tracing::info!("  web UI  http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP     http://{addr}/mcp");
    tracing::info!("  CRM link {}", tiny_core::config::service_url("TINY_CRM_URL", "http://127.0.0.1:3000"));
    tracing::info!("  order sources managed at http://{addr}/sources (ADR 18)");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
