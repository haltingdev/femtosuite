//! tiny-files binary: configuration + startup.
//!
//! Configuration via environment variables:
//!   TINY_DB               SQLite URL        (default: sqlite:tiny-files.db)
//!   TINY_ADDR             bind address      (default: 127.0.0.1:3006)
//!   TINY_FILES_S3_*       S3 storage        (see store.rs); else
//!   TINY_FILES_DIR        local folder      (default in dev mode:
//!                         tiny-files-data; otherwise one of the two
//!                         is required)
//!   TINY_FILES_MAX_MB     largest upload    (default: 1000, 1 GB)
//!   TINY_FILES_TMP_DIR    upload staging    (default: system temp)
//!   TINY_FILES_QUOTA_GB   total storage     (default: 50; 0: no limit)
//!   TINY_FILES_GUEST_UPLOADS=1  guests may upload (default: they may not)
//!   TINY_FILES_TRASH_DAYS days in the trash (default: 30)
//!   RUST_LOG              log filter        (default: info)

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

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-files.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3006");
    // ADR 24: dev mode only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_files::migrator()).await?;
    let store = tiny_files::BlobStore::from_env()?.for_instance(&pool).await?;
    let limits = tiny_files::Limits::from_env();
    tracing::info!(
        "tiny-files storage: {} (max file {} bytes, quota {:?}, guest uploads {})",
        store.location,
        limits.max_file_bytes,
        limits.quota_bytes,
        if limits.guest_uploads { "on" } else { "off" }
    );
    if let Some(warning) = limits.over_quota_warning(tiny_files::db::used_bytes(&pool).await?) {
        tracing::warn!("{warning}");
    }
    let state = tiny_files::AppState::new(pool, store, limits);
    // Before the first request: names are unique in a folder (ADR 80).
    tiny_files::service::number_duplicates(&state).await?;
    tiny_files::service::spawn_housekeeping(state.clone());
    let app = tiny_files::app(state);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-files listening on http://{addr}");
    tracing::info!("  web UI   http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP      http://{addr}/mcp");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
