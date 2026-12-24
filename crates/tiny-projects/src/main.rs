//! tiny-projects binary: configuration + startup. All application logic
//! lives in the library (`tiny_projects`).
//!
//! Configuration via environment variables:
//!   TINY_DB       SQLite URL       (default: sqlite:tiny-projects.db)
//!   TINY_ADDR     bind address     (default: 127.0.0.1:3001)
//!   TINY_CRM_URL  tiny-crm API     (default: http://127.0.0.1:3000)
//!   RUST_LOG      log filter       (default: info)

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

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-projects.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3001");
    // ADR 24: dev mode (auth off, sign-in links on pages) only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_projects::migrator()).await?;
    let crm = tiny_projects::crm::CrmLink::from_env();
    let app = tiny_projects::app(pool, crm);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-projects listening on http://{addr}");
    tracing::info!("  web UI  http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP     http://{addr}/mcp");
    tracing::info!("  CRM link {}", tiny_core::config::service_url("TINY_CRM_URL", "http://127.0.0.1:3000"));
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
