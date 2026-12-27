//! tiny-auth library: the stack's auth authority, separated from the
//! binary so integration tests can embed and drive a real server
//! in-process (see `tests/`).
//!
//! One router serves two interfaces backed by the same SQLite database:
//!   - server-rendered web UI   at /        (login, redeem, admin)
//!   - REST API (JSON)          at /api/v1  (request-link, redeem,
//!     session, logout, admin)
//!
//! Other suite apps validate session cookies against this app's
//! `GET /api/v1/session` endpoint (via `tiny-auth-client`); auth fails
//! closed when tiny-auth is unreachable (ADR 17).

pub mod api;
pub mod app_passwords;
pub mod db;
pub mod i18n;
pub mod mailer;
pub mod org;
pub mod service;
pub mod tokens;
pub mod web;

use axum::Router;
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

use mailer::Mailer;
pub use tiny_core::error::AppError;

/// Runtime configuration for tiny-auth, from `TINY_*` env vars.
#[derive(Clone)]
pub struct AuthConfig {
    /// `TINY_ADMIN_EMAIL` — bootstraps the initial admin on an empty
    /// user table (invite-only beyond that).
    pub admin_email: Option<String>,
    /// `TINY_AUTH_PUBLIC_URL` — browser-facing base URL, used to build
    /// magic links.
    pub public_url: String,
    /// Add `Secure` to the session cookie. Defaults to on when
    /// `TINY_AUTH_PUBLIC_URL` is https; `TINY_COOKIE_SECURE=1|0`
    /// overrides (ADR 23).
    pub cookie_secure: bool,
    /// `TINY_COOKIE_DOMAIN` — e.g. `example.com`: the session cookie
    /// is sent to every subdomain, so one login covers apps on
    /// different hostnames (`crm.example.com`, `auth.example.com`).
    /// Unset = host-only cookie (fine when all apps share one host,
    /// like localhost with different ports). ADR 23.
    pub cookie_domain: Option<String>,
    /// Session lifetime in days (default 30).
    pub session_ttl_days: i64,
    /// Magic link/code lifetime in minutes (default 15).
    pub token_ttl_minutes: i64,
    /// Invite link/code lifetime in hours (`TINY_INVITE_TTL_HOURS`,
    /// default 72) — invitees rarely read mail within minutes.
    pub invite_ttl_hours: i64,
    /// `TINY_STACK_SECRET` — lets other apps read the user directory
    /// (`GET /api/v1/users`: id, email, name). Never accepted for the
    /// admin endpoints (ADR 24).
    pub stack_secret: Option<String>,
    /// `TINY_STACK_SECRET_PREVIOUS` — the secret before the last
    /// change, still accepted from apps that weren't restarted yet
    /// (ADR 68). Never sent.
    pub stack_secret_previous: Option<String>,
}

impl AuthConfig {
    pub fn from_env() -> Self {
        let public_url = tiny_core::config::service_url("TINY_AUTH_PUBLIC_URL", "http://127.0.0.1:3003");
        Self {
            admin_email: tiny_core::config::get("TINY_ADMIN_EMAIL").filter(|e| !e.trim().is_empty()),
            public_url: public_url.clone(),
            cookie_secure: match tiny_core::config::get("TINY_COOKIE_SECURE").as_deref() {
                Some("1") => true,
                Some("0") => false,
                _ => public_url.starts_with("https://"),
            },
            cookie_domain: tiny_core::config::get("TINY_COOKIE_DOMAIN")
                .map(|d| d.trim().trim_start_matches('.').to_ascii_lowercase())
                .filter(|d| !d.is_empty()),
            session_ttl_days: tiny_core::config::parse_or("TINY_SESSION_TTL_DAYS", 30),
            token_ttl_minutes: tiny_core::config::parse_or("TINY_TOKEN_TTL_MINUTES", 15),
            invite_ttl_hours: tiny_core::config::parse_or("TINY_INVITE_TTL_HOURS", 72),
            stack_secret: tiny_core::config::get("TINY_STACK_SECRET").filter(|s| !s.trim().is_empty()),
            stack_secret_previous: tiny_core::config::previous_stack_secret_from_env(),
        }
    }
}

impl AuthConfig {
    /// Whether another app of the stack sent this request.
    pub fn stack_caller(&self, headers: &axum::http::HeaderMap) -> bool {
        tiny_core::security::is_stack_request(headers, self.stack_secret.as_deref(), self.stack_secret_previous.as_deref())
    }

    /// Check settings that would silently break sign-in: a cookie
    /// domain must contain tiny-auth's own public host, or browsers
    /// drop the cookie.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(domain) = &self.cookie_domain {
            let host = tiny_core::security::http_origin(&self.public_url)
                .map(|o| o.1)
                .ok_or_else(|| format!("TINY_AUTH_PUBLIC_URL is not a URL: {}", self.public_url))?;
            if host != *domain && !host.ends_with(&format!(".{domain}")) {
                return Err(format!(
                    "TINY_COOKIE_DOMAIN={domain} does not contain tiny-auth's public host \
                     {host}; browsers would reject the session cookie"
                ));
            }
        }
        Ok(())
    }

    /// The attributes every session `Set-Cookie` carries.
    pub fn cookie_attributes(&self) -> String {
        let mut attrs = "; Path=/; HttpOnly; SameSite=Lax".to_string();
        if let Some(domain) = &self.cookie_domain {
            attrs.push_str(&format!("; Domain={domain}"));
        }
        if self.cookie_secure {
            attrs.push_str("; Secure");
        }
        attrs
    }
}

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub mailer: Mailer,
    pub config: AuthConfig,
    /// Dev toolbar handle (ADR 19): service::request_link publishes
    /// the latest dev-mode magic link here; the middleware renders it.
    pub dev_toolbar: tiny_ui::DevToolbar,
}

/// Build the full application router (web UI + REST API + static).
pub fn app(pool: SqlitePool, mailer: Mailer, config: AuthConfig, dev_toolbar: tiny_ui::DevToolbar) -> Router {
    let state = AppState { pool, mailer, config, dev_toolbar: dev_toolbar.clone() };

    Router::new()
        .merge(web::router())
        // Shared suite assets + app picker + language switch
        // (tiny-ui, ADRs 3 and 8, i18n step 2): the sign-in page uses
        // them, so they are open to everyone.
        .merge(tiny_ui::suite_public_routes())
        // The rest of the shared routes (search, commands, panels) ask
        // other apps on a user's behalf: signed-in users only.
        .merge(tiny_ui::suite_signed_in_routes().route_layer(axum::middleware::from_fn(web::require_session_mw)))
        // User display preferences (i18n step 3): inject the session
        // user's locale/time zone as internal headers on the web and
        // shared routes — NOT the API (machine interfaces stay
        // English). axum layers only apply to routes added before.
        .layer(axum::middleware::from_fn_with_state(state.clone(), web::prefs_mw))
        // The pages act on the session cookie, and signing in sets it:
        // a state-changing request must come from tiny-auth's own
        // pages (ADR 59). The API below is exempt: it only accepts
        // bearer tokens, which no other site can attach.
        .layer(axum::middleware::from_fn(tiny_core::security::same_origin_mw))
        .nest("/api/v1", api::router())
        // Dev toolbar (ADR 19): shows the latest dev-mode magic link
        // (published by service::request_link) on every page.
        .layer(axum::middleware::from_fn_with_state(dev_toolbar, tiny_ui::dev_toolbar_mw))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// The address a request came from, as the key of the sign-in link
/// limit (ADR 59). The peer address comes from the server
/// (`tiny_core::serve::serve` puts it on every request). Never fails: a request without a known address is
/// counted as `unknown`, together with every other such request.
pub struct ClientAddr(pub String);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for ClientAddr {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<axum::extract::ConnectInfo<std::net::SocketAddr>>().map(|c| c.0.ip());
        let forwarded = parts.headers.get("x-forwarded-for").and_then(|v| v.to_str().ok());
        Ok(ClientAddr(client_key(peer, forwarded)))
    }
}

/// The client address of a request with socket peer `peer` and the
/// `X-Forwarded-For` header `forwarded`.
///
/// A proxy in front of tiny-auth connects from the same machine or
/// the stack's private network and appends the address it saw to
/// `X-Forwarded-For`; only then is the header believed, and only its
/// last entry, the one that proxy wrote. A client connecting directly
/// from a public address is counted by that address whatever headers
/// it sends. IPv6 addresses are counted by their /64, the size of
/// network one customer usually gets.
pub fn client_key(peer: Option<std::net::IpAddr>, forwarded: Option<&str>) -> String {
    use std::net::IpAddr;
    fn canonical(ip: IpAddr) -> IpAddr {
        match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            v4 => v4,
        }
    }
    fn is_proxy(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
            // Loopback and unique local addresses (fc00::/7).
            IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
        }
    }
    let Some(peer) = peer.map(canonical) else {
        return "unknown".to_string();
    };
    let forwarded = forwarded.and_then(|v| v.rsplit(',').next()).and_then(|v| v.trim().parse::<IpAddr>().ok()).map(canonical);
    let ip = match forwarded {
        Some(client) if is_proxy(peer) => client,
        _ => peer,
    };
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
    }
}

/// The sqlx migrator for this app's migrations.
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!()
}

/// Spawn the app on an ephemeral localhost port (tests). Returns the
/// bound address and the server task handle. Like
/// `tiny_core::serve::serve` in the binary, it tells the handlers each
/// connection's peer address ([`ClientAddr`]).
pub async fn spawn_ephemeral(
    pool: SqlitePool,
    mailer: Mailer,
    config: AuthConfig,
    dev_toolbar: tiny_ui::DevToolbar,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let service = app(pool, mailer, config, dev_toolbar).into_make_service_with_connect_info::<std::net::SocketAddr>();
        let _ = axum::serve(listener, service).await;
    });
    Ok((addr, handle))
}

#[cfg(test)]
mod client_key_tests {
    use super::client_key;

    fn key(peer: &str, forwarded: Option<&str>) -> String {
        client_key(Some(peer.parse().unwrap()), forwarded)
    }

    #[test]
    fn a_direct_client_is_its_own_address_whatever_it_claims() {
        assert_eq!(key("203.0.113.7", None), "203.0.113.7");
        assert_eq!(key("203.0.113.7", Some("198.51.100.1")), "203.0.113.7");
    }

    #[test]
    fn a_proxy_is_believed_for_the_entry_it_wrote() {
        assert_eq!(key("127.0.0.1", Some("198.51.100.1")), "198.51.100.1");
        assert_eq!(key("172.18.0.4", Some("10.9.9.9, 198.51.100.1")), "198.51.100.1");
        assert_eq!(key("::1", Some("spoofed, 198.51.100.1")), "198.51.100.1");
        // Nothing usable from the proxy: the proxy itself.
        assert_eq!(key("127.0.0.1", Some("198.51.100.1, nonsense")), "127.0.0.1");
        assert_eq!(key("127.0.0.1", None), "127.0.0.1");
    }

    #[test]
    fn ipv6_counts_by_network() {
        assert_eq!(key("2001:db8:1:2:aaaa::1", None), key("2001:db8:1:2:bbbb::2", None));
        assert_ne!(key("2001:db8:1:2::1", None), key("2001:db8:1:3::1", None));
        assert_eq!(key("::ffff:203.0.113.7", None), "203.0.113.7");
    }

    #[test]
    fn no_peer_is_one_shared_key() {
        assert_eq!(client_key(None, Some("198.51.100.1")), "unknown");
    }
}
