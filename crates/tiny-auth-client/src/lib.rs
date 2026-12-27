//! Session validation client + axum middleware for tiny-auth (ADR 17).
//!
//! Every suite app mounts [`auth_mw`] to enforce the stack's auth:
//!
//! - `GET /api/v1/health` and `/static/*` stay open (the app picker's
//!   availability checks depend on health).
//! - Machine-to-machine calls within the stack authenticate with the
//!   stack secret (`Authorization: Bearer <TINY_STACK_SECRET>`).
//! - Everything else needs a valid session: the `tiny_session` cookie
//!   (browser) or a bearer token (API/MCP clients), validated against
//!   tiny-auth's `GET /api/v1/session` with a short positive/negative
//!   cache.
//! - A state-changing request that rides on the session cookie must
//!   come from the app's own pages (`Sec-Fetch-Site: same-origin`, or
//!   an `Origin` naming the app); otherwise 403 (ADR 59). Bearer
//!   tokens are exempt.
//! - Auth **fails closed**: when tiny-auth is unreachable, requests are
//!   rejected (unlike data interop, which degrades gracefully).
//! - Failures return 401 JSON for `/api/*` and `/mcp`, and redirect
//!   browser requests to tiny-auth's login page with a `next` URL.
//!
//! Auth is opt-in per process: without `TINY_AUTH_URL` the middleware
//! is disabled (local development without the auth app).

mod caller;
mod client;
mod device;
mod middleware;

pub use caller::{require_admin, require_capability, Caller};
pub use client::{startup_auth_guard, AuthClient};
pub use device::DeviceRefusal;
pub use middleware::{auth_mw, refuse_guest};

/// The API contract types, re-exported for convenience.
pub use tiny_auth_api as api;
