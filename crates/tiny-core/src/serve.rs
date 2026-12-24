//! Serving an app, with a drain on shutdown (ADR 73).
//!
//! The serving itself is fundament's (`fundament_core::serve`). On
//! SIGTERM or Ctrl-C the app
//!
//! 1. answers its health check with 503 at once ([`Draining`]);
//! 2. keeps serving for `TINY_SHUTDOWN_DELAY_SECS` (5; 0 with
//!    `TINY_DEV=1`), so a proxy that watches the health check can move
//!    traffic away;
//! 3. stops accepting and lets requests in flight finish, for at most
//!    `TINY_SHUTDOWN_GRACE_SECS` (15);
//! 4. waits up to [`BACKGROUND_WAIT`] for background work that said it
//!    is [`busy`] (a mail being sent), and gives back the job leases
//!    this process holds (ADR 70).
//!
//! Every response gets the security headers of [`crate::headers`].
//!
//! It speaks HTTP/1.1 and is meant to stand behind a reverse proxy.
//! Handlers read the peer address from
//! `axum::extract::ConnectInfo<std::net::SocketAddr>`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use tokio::net::TcpListener;

pub use fundament_core::serve::{Drain, Shutdown};

/// How long the process waits at its end for work that is [`busy`].
pub const BACKGROUND_WAIT: Duration = Duration::from_secs(5);

/// Serve `app` until SIGTERM or Ctrl-C, then drain as the module docs
/// say, with the timing from the environment.
pub async fn serve(listener: TcpListener, app: Router) -> std::io::Result<()> {
    serve_with(listener, app, Shutdown::new(), drain_from_env()).await
}

/// [`serve`] with a given shutdown state and timing (tests, and
/// whoever stops the app by [`Shutdown::trigger`]).
pub async fn serve_with(listener: TcpListener, app: Router, shutdown: Shutdown, drain: Drain) -> std::io::Result<()> {
    // The health check reads it from the request ([`Draining`]).
    let app = app.layer(axum::Extension(shutdown.clone())).layer(axum::middleware::from_fn(crate::headers::security_headers));
    let served = fundament_core::serve(listener, app, shutdown, drain).await;
    wait_for_background(BACKGROUND_WAIT).await;
    crate::lease::release_all().await;
    served
}

/// The drain's timing: `TINY_SHUTDOWN_DELAY_SECS` and
/// `TINY_SHUTDOWN_GRACE_SECS`. In dev mode nothing watches the health
/// check, so Ctrl-C doesn't wait.
pub fn drain_from_env() -> Drain {
    let default_delay: u64 = if crate::config::dev_mode() { 0 } else { 5 };
    Drain {
        delay: Duration::from_secs(crate::config::parse_or("TINY_SHUTDOWN_DELAY_SECS", default_delay)),
        grace: Duration::from_secs(crate::config::parse_or("TINY_SHUTDOWN_GRACE_SECS", 15)),
    }
}

/// Whether the app serving this request is shutting down. Never fails:
/// an app served without [`serve`] (tests) is never draining.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draining(pub bool);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Draining {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Draining(parts.extensions.get::<Shutdown>().is_some_and(Shutdown::is_draining)))
    }
}

static BUSY: AtomicUsize = AtomicUsize::new(0);

/// Held by background work the process should not exit in the middle
/// of, such as sending a mail. [`serve`] waits for it at the end, but
/// no longer than [`BACKGROUND_WAIT`]: the work must stay safe to cut.
#[must_use = "the work counts as busy until this is dropped"]
pub struct Busy(());

/// Mark background work as running until the returned value is dropped.
pub fn busy() -> Busy {
    BUSY.fetch_add(1, Ordering::SeqCst);
    Busy(())
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn wait_for_background(at_most: Duration) {
    let waited = tokio::time::timeout(at_most, async {
        while BUSY.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    if waited.is_err() {
        tracing::warn!("background work still running at shutdown; exiting anyway");
    }
}
