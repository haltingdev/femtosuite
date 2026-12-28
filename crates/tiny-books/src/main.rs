//! tiny-books binary: configuration + startup.
//!
//! Configuration via environment variables:
//!   TINY_DB            SQLite URL        (default: sqlite:tiny-books.db)
//!   TINY_ADDR          bind address      (default: 127.0.0.1:3009)
//!   TINY_FILES_URL     tiny-files, which keeps the originals
//!                                        (default: http://127.0.0.1:3006)
//!   TINY_PROJECTS_URL  tiny-projects     (default: http://127.0.0.1:3001)
//!   TINY_ORDERS_URL    tiny-orders, for billing receipts on
//!                                        (default: http://127.0.0.1:3002)
//!   TINY_CRM_URL       tiny-crm, for the customers
//!                                        (default: http://127.0.0.1:3000)
//!   TINY_BOOKS_SECRET_KEY  seals the key of the provider that reads receipts
//!                      and the password of the mailbox they come from
//!                      (at least 32 characters; required once one of them
//!                      is stored)
//!   TINY_MAIL_POLL_SECS  how often that mailbox is read (default: 60)
//!   TINY_ALLOW_INTERNAL_HOSTS  1: both may be at an address in the
//!                      server's own network (default: refused)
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
    let reading = match tiny_books::reading::Reading::from_env() {
        Ok(reading) => reading,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(1);
        }
    };
    let state = tiny_books::AppState::from_env(pool).with_reading(reading);
    if let Err(msg) = tiny_books::reading::startup_check(&state).await {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }
    if let Err(msg) = tiny_books::mailbox::startup_check(&state).await {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }
    tiny_books::mailbox::spawn_poller(state.clone());
    let app = tiny_books::app(state);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-books listening on http://{addr}");
    tracing::info!("  web UI   http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP      http://{addr}/mcp");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
