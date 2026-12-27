//! tiny-calendar binary: configuration + startup.
//!
//! Configuration via environment variables:
//!   TINY_DB            SQLite URL        (default: sqlite:tiny-calendar.db)
//!   TINY_ADDR          bind address      (default: 127.0.0.1:3008)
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

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-calendar.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3008");
    // ADR 24: dev mode only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_calendar::migrator()).await?;
    let auth = tiny_auth_client::AuthClient::from_env();
    let state = tiny_calendar::AppState { auth, ..tiny_calendar::AppState::new(pool) };
    tiny_calendar::service::spawn_purge(state.clone());
    tiny_calendar::reminders::spawn(state.clone());
    tiny_calendar::invitations::spawn(state.clone());
    let app = tiny_calendar::app(state);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-calendar listening on http://{addr}");
    tracing::info!("  web UI   http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP      http://{addr}/mcp");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
