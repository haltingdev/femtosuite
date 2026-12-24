//! tiny-wiki binary: configuration + startup.
//!
//! Configuration via environment variables:
//!   TINY_DB       SQLite URL       (default: sqlite:tiny-wiki.db)
//!   TINY_ADDR     bind address     (default: 127.0.0.1:3005)
//!   TINY_*_URL    the other apps   (link names, ADR 14)
//!   RUST_LOG      log filter       (default: info)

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

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-wiki.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3005");
    // ADR 24: dev mode only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_wiki::migrator()).await?;
    // Share tokens are stored hashed (ADR 68).
    let hashed = tiny_wiki::db::hash_plain_share_tokens(&pool).await?;
    if hashed > 0 {
        tracing::info!("hashed the tokens of {hashed} share links");
    }
    tiny_wiki::spawn_trash_purge(pool.clone());
    let app = tiny_wiki::app(pool, tiny_wiki::links::SuiteLinks::from_env());

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-wiki listening on http://{addr}");
    tracing::info!("  web UI   http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP      http://{addr}/mcp");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
