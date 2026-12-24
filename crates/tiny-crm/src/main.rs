//! tiny-crm binary: configuration + startup. All application logic
//! lives in the library (`tiny_crm`).
//!
//! Configuration via environment variables:
//!   TINY_DB           SQLite URL       (default: sqlite:tiny-crm.db)
//!   TINY_ADDR         bind address     (default: 127.0.0.1:3000)
//!   TINY_PROJECTS_URL tiny-projects API (default: http://127.0.0.1:3001)
//!   TINY_ORDERS_URL   tiny-orders API   (default: http://127.0.0.1:3002)
//!   TINY_MAIL_DIR     old raw .eml files, imported at start (default: mail)
//!   TINY_MAIL_POLL_SECS  IMAP poll interval (default: 60)
//!   TINY_MAIL_DAILY_MAX_MAILS  mails one mailbox stores per day (default: 5000; 0: no limit)
//!   TINY_MAIL_DAILY_MAX_BYTES  and their size together (default: 1073741824; 0: no limit)
//!   TINY_MAIL_AUTHSERV_ID  authserv-id of the mailboxes' receiving server, whose
//!                     Authentication-Results decide whether a mail is a team
//!                     member's (`mx.example.com`, or per mailbox
//!                     `support@example.com=mx.example.com`; several with commas)
//!   TINY_ALLOW_INTERNAL_HOSTS  1: mailboxes may use servers inside the server's
//!                     own network (default: refused)
//!   TINY_CRM_SECRET_KEY  seals mailbox credentials and API keys
//!                     (≥ 32 chars; required once one is stored)
//!   TINY_CRM_PUBLIC_URL  browser-facing URL, for the OAuth redirect
//!   RUST_LOG          log filter       (default: info)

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

    let db_url = tiny_core::config::env_or("TINY_DB", "sqlite:tiny-crm.db");
    let addr = tiny_core::config::env_or("TINY_ADDR", "127.0.0.1:3000");
    // ADR 24: dev mode (auth off, sign-in links on pages) only on loopback.
    if let Err(msg) = tiny_core::security::dev_bind_guard(&addr) {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }

    let pool = tiny_core::db::init_pool(&db_url, tiny_crm::migrator()).await?;
    let projects = tiny_crm::projects::ProjectsLink::from_env();
    let orders = tiny_crm::orders::OrdersLink::from_env();

    // Tickets from email: mailbox credentials need TINY_CRM_SECRET_KEY
    // as soon as one is stored — fail loudly, like ADR 21.
    let mail = match tiny_crm::mail::MailSettings::from_env() {
        Ok(m) => m,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(1);
        }
    };
    let integrations = tiny_crm::integrations::Integrations::from_env(&mail);
    if let Err(msg) = tiny_crm::mail::startup_secret_guard(&pool, mail.secret_key.as_ref()).await {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }
    if let Err(msg) = integrations.startup_checks(&pool).await {
        eprintln!("error: {msg}");
        std::process::exit(1);
    }
    if mail.secret_key.is_none() {
        tracing::warn!("TINY_CRM_SECRET_KEY is not set: mailbox passwords and API keys cannot be saved");
    }
    tiny_crm::mail::fetch::spawn_poller(pool.clone(), mail.clone());
    tiny_crm::mail::outbox::spawn_worker(pool.clone(), mail.clone());
    integrations.spawn_workers(&pool);
    tiny_crm::mail::spawn_staff_refresh(mail.staff.clone(), tiny_auth_client::AuthClient::from_env());
    tracing::info!("  mail poller every {}s", mail.poll_secs);
    let app = tiny_crm::app_with(pool, projects, orders, mail, integrations, tiny_auth_client::AuthClient::from_env());

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("tiny-crm listening on http://{addr}");
    tracing::info!("  web UI  http://{addr}/");
    tracing::info!("  REST API http://{addr}/api/v1/health");
    tracing::info!("  MCP     http://{addr}/mcp");
    tracing::info!("  projects link {}", tiny_core::config::service_url("TINY_PROJECTS_URL", "http://127.0.0.1:3001"));
    tracing::info!("  orders link {}", tiny_core::config::service_url("TINY_ORDERS_URL", "http://127.0.0.1:3002"));
    tiny_core::serve::serve(listener, app).await?;
    Ok(())
}
