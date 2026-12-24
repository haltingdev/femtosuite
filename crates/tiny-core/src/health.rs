//! Suite-wide health check response.
//!
//! Every app exposes `GET /api/v1/health` returning this shape, so suite
//! tooling (and other apps) can check any app uniformly. While the app
//! shuts down the answer is 503 with `status: "draining"`
//! ([`crate::serve`]), so a proxy stops sending it requests.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub app: String,
}

impl HealthResponse {
    pub fn ok(app: &str) -> Self {
        Self { status: "ok".to_string(), app: app.to_string() }
    }

    /// The health check's answer for `app`: 200 and `ok`, or 503 and
    /// `draining` once shutdown began.
    pub fn answer(app: &str, draining: crate::serve::Draining) -> (axum::http::StatusCode, axum::Json<Self>) {
        if draining.0 {
            (axum::http::StatusCode::SERVICE_UNAVAILABLE, axum::Json(Self { status: "draining".to_string(), app: app.to_string() }))
        } else {
            (axum::http::StatusCode::OK, axum::Json(Self::ok(app)))
        }
    }
}
