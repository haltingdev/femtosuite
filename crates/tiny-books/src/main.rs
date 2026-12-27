//! tiny-books binary: configuration + startup.
//!
//! Configuration via environment variables:
//!   TINY_DB            SQLite URL        (default: sqlite:tiny-books.db)
//!   TINY_ADDR          bind address      (default: 127.0.0.1:3009)
//!   TINY_FILES_URL     tiny-files, which keeps the originals
//!                                        (default: http://127.0.0.1:3006)
//!   TINY_PROJECTS_URL  tiny-projects     (default: http://127.0.0.1:3001)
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

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-books.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3009");
    // ADR 24: dev mode only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_books::migrator()).await?;
    match tiny_books::db::delete_unfinished(&pool).await? {
        0 => {}
        n => tracing::warn!("removed {n} receipt(s) whose file never arrived"),
    }
    let app = tiny_books::app(tiny_books::AppState::from_env(pool));

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-books listening on http://{addr}");
    tracing::info!("  web UI   http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP      http://{addr}/mcp");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
