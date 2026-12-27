//! tiny-auth binary: configuration + startup. All application logic
//! lives in the library (`tiny_auth`).
//!
//! Configuration via environment variables:
//!   TINY_DB                 SQLite URL   (default: sqlite:tiny-auth.db)
//!   TINY_ADDR               bind address (default: 127.0.0.1:3003)
//!   TINY_ADMIN_EMAIL        initial admin, bootstrapped on an empty
//!                           user table (accounts are invite-only)
//!   TINY_SWITCHED_OFF       apps and areas a new org starts without, such
//!                           as wiki,crm.deals; read until the first
//!                           account exists (ADR 97)
//!   TINY_STACK_SECRET       only checked for the public placeholder;
//!                           tiny-auth itself never accepts it (ADR 24)
//!   TINY_AUTH_PUBLIC_URL    browser-facing base URL for magic links
//!                           (default: http://127.0.0.1:3003)
//!   TINY_SMTP_HOST/PORT/USER/PASS/FROM
//!                           mail delivery; without SMTP, mails are
//!                           logged and shown in the web UI (dev mode)
//!   TINY_SMTP_TLS           starttls | tls | none (default: none for a
//!                           stack-local host, otherwise starttls)
//!   TINY_COOKIE_SECURE=1    mark the session cookie `Secure` (HTTPS)
//!   TINY_SESSION_TTL_DAYS   session lifetime   (default: 30)
//!   TINY_TOKEN_TTL_MINUTES  magic link/code lifetime (default: 15)
//!   TINY_INVITE_TTL_HOURS   invite link/code lifetime (default: 72)
//!   TINY_COOKIE_DOMAIN      share the session cookie across subdomains
//!   RUST_LOG                log filter         (default: info)

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tiny_core::telemetry::init_tracing();
    if let Err(msg) = tiny_core::security::stack_secret_guard() {
        tracing::error!("{msg}");
        std::process::exit(1);
    }

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-auth.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3003");
    // ADR 24: dev mode (auth off, sign-in links on pages) only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_auth::migrator()).await?;
    let mailer = match tiny_auth::mailer::Mailer::from_env() {
        Ok(m) => m,
        Err(msg) => {
            eprintln!("tiny-auth: {msg}");
            std::process::exit(1);
        }
    };
    let config = tiny_auth::AuthConfig::from_env();
    if let Err(msg) = config.validate() {
        tracing::error!("{msg}");
        std::process::exit(1);
    }
    // What a new org starts without, before it has an admin (ADR 97).
    tiny_auth::org::first_start(&pool).await?;
    // The org's language, time zone and currency for this process's
    // fallbacks (plan settings.md, step 3).
    tiny_auth::org::publish(&pool, &config.public_url).await?;
    if mailer.is_dev() {
        // Explicit dev mode (TINY_DEV=1, no SMTP): mails are logged
        // and shown in the web UI / dev toolbar.
        let admin_hint = config.admin_email.clone().unwrap_or_else(|| "<TINY_ADMIN_EMAIL unset>".to_string());
        tracing::info!(
            "dev mode (TINY_DEV=1): mails are logged and shown in the web UI / \
             dev toolbar. To get a FRESH sign-in link, open {}/login and enter \
             the admin email ({}) — the link and code are shown on the page. \
             Links found in older log entries are expired.",
            config.public_url,
            admin_hint
        );
    } else if !mailer.is_configured() {
        // No SMTP and no TINY_DEV: delivery is disabled — say so
        // loudly; sign-in links cannot reach anyone (ADR 21).
        tracing::warn!(
            "mail delivery is DISABLED (no TINY_SMTP_HOST, TINY_DEV not set): \
             sign-in links and invites cannot be delivered. Set TINY_SMTP_HOST \
             for real mail, or TINY_DEV=1 for local dev mode."
        );
    }

    // Dev toolbar (ADR 19): one handle shared by the bootstrap state
    // and the server, so the bootstrap link shows in the toolbar too.
    let dev_toolbar = tiny_ui::DevToolbar::from_env(
        "tiny-auth",
        vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health"), tiny_ui::DevToolbarItem::new("admin", "/admin")],
    );

    // Bootstrap the initial admin on an empty user table.
    let state =
        tiny_auth::AppState { pool: pool.clone(), mailer: mailer.clone(), config: config.clone(), dev_toolbar: dev_toolbar.clone() };
    tiny_auth::service::bootstrap_admin(&state).await?;

    let app = tiny_auth::app(pool, mailer, config, dev_toolbar);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-auth listening on http://{addr}");
    tracing::info!("  web UI  http://{addr}/login");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
