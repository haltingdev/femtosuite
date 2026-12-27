//! tiny-files library: documents and files, separated from the binary
//! so tests can boot a real server in-process (ADR 36).
//!
//! One router serves:
//!   - the web UI                    at /
//!   - the REST API (JSON)           at /api/v1
//!   - the MCP server                at /mcp
//!   - folder sync for desktop apps  at /remote.php/dav

pub mod access;
pub mod api;
pub mod db;
pub mod i18n;
pub mod mcp;
pub mod names;
pub mod service;
pub mod store;
pub mod sync;
pub mod thumb;
pub mod upload;
pub mod web;

use std::sync::Arc;

use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

pub use store::BlobStore;

/// The quota of an instance whose operator set none: 50 GB.
pub const DEFAULT_QUOTA_BYTES: i64 = 50_000_000_000;
/// The largest file when `TINY_FILES_MAX_MB` is unset: 1 GB.
pub const DEFAULT_MAX_FILE_BYTES: i64 = 1_000_000_000;

/// Limits from the environment. The defaults keep one account from
/// filling the disk or bucket; the operator can lift each of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// `TINY_FILES_MAX_MB` (default 1000, i.e. 1 GB).
    pub max_file_bytes: i64,
    /// `TINY_FILES_QUOTA_GB` (default 50; `0`: none).
    pub quota_bytes: Option<i64>,
    /// `TINY_FILES_TRASH_DAYS` (default 30): how long a deleted file
    /// can be restored.
    pub trash_days: i64,
    /// `TINY_FILES_GUEST_UPLOADS=1`: guests may add files and versions
    /// to the folders shared with them. Off by default: a guest is the
    /// account the operator knows least.
    pub guest_uploads: bool,
}

impl Limits {
    pub fn from_env() -> Self {
        Self::from_lookup(tiny_core::config::get)
    }

    /// [`Limits::from_env`] over any source of settings (tests).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let parsed = |k: &str| get(k).and_then(|v| v.trim().parse::<f64>().ok());
        let num = |k: &str| parsed(k).filter(|v| *v > 0.0);
        let quota_bytes = match parsed("TINY_FILES_QUOTA_GB") {
            // Only a plain 0 lifts the quota: a typo must not.
            Some(0.0) => None,
            Some(gb) if gb > 0.0 => Some((gb * 1e9) as i64),
            _ => Some(DEFAULT_QUOTA_BYTES),
        };
        Self {
            max_file_bytes: num("TINY_FILES_MAX_MB").map(|mb| (mb * 1e6) as i64).unwrap_or(DEFAULT_MAX_FILE_BYTES),
            quota_bytes,
            trash_days: num("TINY_FILES_TRASH_DAYS").map(|d| d as i64).unwrap_or(30),
            // On only with exactly `1`, like every switch (`config::flag`).
            guest_uploads: get("TINY_FILES_GUEST_UPLOADS").as_deref() == Some("1"),
        }
    }

    /// The most one upload request may carry. A form may hold several
    /// files; each is checked against the per-file limit while it
    /// streams in. Only the upload routes take this much: everything
    /// else keeps axum's default (2 MB), since forms and JSON are read
    /// into memory whole.
    pub fn upload_body_bytes(&self) -> usize {
        usize::try_from(self.max_file_bytes).unwrap_or(0).saturating_mul(20).saturating_add(1 << 20)
    }

    /// No quota, 30 days of trash, no uploads by guests (tests).
    pub fn with_max_bytes(max_file_bytes: i64) -> Self {
        Self { max_file_bytes, quota_bytes: None, trash_days: 30, guest_uploads: false }
    }

    /// What to tell the operator at startup when the instance already
    /// holds more than its quota: every upload of new content will be
    /// refused, which an update that brought the default quota would
    /// otherwise do without a trace.
    pub fn over_quota_warning(&self, used_bytes: i64) -> Option<String> {
        let quota = self.quota_bytes.filter(|q| used_bytes > *q)?;
        Some(format!(
            "tiny-files holds {} but its quota is {}: uploads of new content are refused. \
             Set TINY_FILES_QUOTA_GB to a higher number of GB (0 for no quota; unset, it is {} GB) and restart.",
            tiny_files_api::human_size(used_bytes, false),
            tiny_files_api::human_size(quota, false),
            DEFAULT_QUOTA_BYTES / 1_000_000_000,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(vars: &[(&str, &str)]) -> Limits {
        Limits::from_lookup(|k| vars.iter().find(|(name, _)| *name == k).map(|(_, v)| v.to_string()))
    }

    #[test]
    fn the_defaults_keep_one_account_from_filling_the_store() {
        let l = limits(&[]);
        assert_eq!(l.quota_bytes, Some(50_000_000_000));
        assert_eq!(l.max_file_bytes, 1_000_000_000);
        assert!(!l.guest_uploads);
        assert_eq!(l.trash_days, 30);
    }

    #[test]
    fn the_operator_can_lift_each_limit() {
        let l = limits(&[("TINY_FILES_QUOTA_GB", "0"), ("TINY_FILES_MAX_MB", "5000"), ("TINY_FILES_GUEST_UPLOADS", "1")]);
        assert_eq!(l.quota_bytes, None, "0 means no quota");
        assert_eq!(l.max_file_bytes, 5_000_000_000);
        assert!(l.guest_uploads);
        assert_eq!(limits(&[("TINY_FILES_QUOTA_GB", " 0.0 ")]).quota_bytes, None);
        // An explicit quota is kept as it was.
        assert_eq!(limits(&[("TINY_FILES_QUOTA_GB", "200")]).quota_bytes, Some(200_000_000_000));
        assert_eq!(limits(&[("TINY_FILES_QUOTA_GB", "0.5")]).quota_bytes, Some(500_000_000));
    }

    #[test]
    fn a_value_that_is_no_number_does_not_lift_a_limit() {
        for bad in ["none", "-1", "50GB"] {
            assert_eq!(limits(&[("TINY_FILES_QUOTA_GB", bad)]).quota_bytes, Some(DEFAULT_QUOTA_BYTES), "{bad}");
        }
        assert_eq!(limits(&[("TINY_FILES_MAX_MB", "0")]).max_file_bytes, DEFAULT_MAX_FILE_BYTES);
        // Only `1` turns the switch on.
        for off in ["0", "true", "yes", ""] {
            assert!(!limits(&[("TINY_FILES_GUEST_UPLOADS", off)]).guest_uploads, "{off}");
        }
    }

    #[test]
    fn startup_warns_when_the_store_is_over_its_quota() {
        let l = limits(&[]);
        assert_eq!(l.over_quota_warning(49_000_000_000), None);
        let warning = l.over_quota_warning(62_000_000_000).unwrap();
        assert!(warning.contains("62.0 GB") && warning.contains("50.0 GB") && warning.contains("TINY_FILES_QUOTA_GB"), "{warning}");
        assert_eq!(limits(&[("TINY_FILES_QUOTA_GB", "0")]).over_quota_warning(i64::MAX), None);
    }
}

/// Shared state for all request handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub store: BlobStore,
    pub limits: Limits,
    /// tiny-auth, for the group directory (folder access pickers).
    pub auth: tiny_auth_client::AuthClient,
    /// Asks the other apps who may read a record (attachments).
    pub records: access::Records,
}

impl AppState {
    /// State without a group directory; [`app`] and [`app_with_auth`]
    /// fill it from the auth client they mount.
    pub fn new(pool: SqlitePool, store: BlobStore, limits: Limits) -> Self {
        Self { pool, store, limits, auth: tiny_auth_client::AuthClient::disabled(), records: access::Records::default() }
    }
}

/// Build the full application router.
pub fn app(state: AppState) -> Router {
    // Every read filters by the caller's groups (access.rs), so guests
    // may come in (ADR 37).
    app_with_auth(state, tiny_auth_client::AuthClient::from_env().with_guests())
}

/// Like [`app`], with an explicit auth client (tests).
pub fn app_with_auth(state: AppState, auth: tiny_auth_client::AuthClient) -> Router {
    let state = AppState { auth: auth.clone(), ..state };
    let mcp_state = state.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok::<mcp::FilesMcp, std::io::Error>(mcp::FilesMcp::new(mcp_state.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default().with_allowed_hosts(tiny_core::mcp::allowed_hosts("files")),
    );
    // /mcp is not axum's to limit: rmcp caps a request at 4 MiB itself.
    Router::new()
        .merge(web::router(&state.limits))
        .nest("/api/v1", api::router(&state.limits))
        .nest_service("/mcp", mcp_service)
        .merge(tiny_ui::suite_routes())
        .layer(axum::middleware::from_fn(api::not_modified))
        // The attachments panel on the other apps' record pages posts
        // uploads and removals straight here (ADR 45): those routes
        // take the suite apps' origins, everything else only this
        // app's own (ADR 59).
        .layer(axum::middleware::from_fn_with_state(auth.with_suite_writes("/attach/"), tiny_auth_client::auth_mw))
        // After that layer, so not behind it: these paths take a device
        // password and nothing else (ADR 84).
        .merge(sync::router())
        // Nothing gets past this one while the org doesn't use the app
        // (ADR 97), so it comes after every route.
        .layer(axum::middleware::from_fn_with_state("files", tiny_ui::features_mw))
        .layer(axum::middleware::from_fn_with_state(
            tiny_ui::DevToolbar::from_env("tiny-files", vec![tiny_ui::DevToolbarItem::new("health", "/api/v1/health")]),
            tiny_ui::dev_toolbar_mw,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// The sqlx migrator for this app's migrations.
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!()
}

/// Spawn the app on an ephemeral localhost port.
pub async fn spawn_ephemeral(state: AppState) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn_router(app_with_auth(state, tiny_auth_client::AuthClient::disabled().with_guests())).await
}

/// Like [`spawn_ephemeral`], behind a given auth client (tests).
pub async fn spawn_ephemeral_with_auth(
    state: AppState,
    auth: tiny_auth_client::AuthClient,
) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    spawn_router(app_with_auth(state, auth)).await
}

async fn spawn_router(router: Router) -> std::io::Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>()).await;
    });
    Ok((addr, handle))
}
