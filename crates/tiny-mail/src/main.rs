//! tiny-mail binary: configuration + startup.
//!
//! Configuration via environment variables:
//!   TINY_DB            SQLite URL        (default: sqlite:tiny-mail.db)
//!   TINY_ADDR          bind address      (default: 127.0.0.1:3007)
//!   RUST_LOG           log filter        (default: info)
//!   TINY_MAIL_PROVISIONER_URL, TINY_MAIL_PROVISIONER_TOKEN
//!                      service that creates email addresses (ADR 82);
//!                      both, or neither (default: no such pages)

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

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-mail.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3007");
    // ADR 24: dev mode only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let provisioner = match tiny_mail_provisioner_client::Provisioner::from_env() {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(1);
        }
    };

    let pool = tiny_core::db::init_pool(&db_url, tiny_mail::migrator()).await?;
    let dns = tiny_mail_core::domain::SystemDns::new()?;
    let state = tiny_mail::AppState::new(pool, std::sync::Arc::new(dns))
        .with_auth(tiny_auth_client::AuthClient::from_env())
        .with_provisioner(provisioner);
    tiny_mail::service::spawn_checks(state.clone());
    let app = tiny_mail::app(state);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-mail listening on http://{addr}");
    tracing::info!("  web UI   http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP      http://{addr}/mcp");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
