//! tiny-time binary: configuration + startup.
//!
//! Configuration via environment variables:
//!   TINY_DB            SQLite URL        (default: sqlite:tiny-time.db)
//!   TINY_ADDR          bind address      (default: 127.0.0.1:3004)
//!   TINY_PROJECTS_URL  tiny-projects     (default: http://127.0.0.1:3001)
//!   TINY_CRM_URL       tiny-crm          (default: http://127.0.0.1:3000)
//!   TINY_ORDERS_URL    tiny-orders       (default: http://127.0.0.1:3002)
//!   RUST_LOG           log filter        (default: info)

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tiny_core::telemetry::init_tracing();

    // ADR 21: fail closed without TINY_AUTH_URL unless TINY_DEV=1.
    if let Err(msg) = tiny_auth_client::startup_auth_guard() {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }
    // Org language, time zone and currency from tiny-auth (plan settings.md).
    tiny_auth_client::AuthClient::from_env().spawn_org_refresh();

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-time.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3004");
    // ADR 24: dev mode only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_time::migrator()).await?;
    let projects = tiny_core::config::service_url("TINY_PROJECTS_URL", "http://127.0.0.1:3001");
    let crm = tiny_core::config::service_url("TINY_CRM_URL", "http://127.0.0.1:3000");
    let orders = tiny_core::config::service_url("TINY_ORDERS_URL", "http://127.0.0.1:3002");
    let state = tiny_time::AppState { auth: tiny_auth_client::AuthClient::from_env(), ..tiny_time::AppState::new(pool, projects) }
        .with_crm(crm)
        .with_orders(orders);
    tiny_time::roster::spawn_notices(state.clone());
    let app = tiny_time::app(state);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-time listening on http://{addr}");
    tracing::info!("  web UI   http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP      http://{addr}/mcp");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
