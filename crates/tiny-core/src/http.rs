//! Shared error type for suite-internal HTTP API *clients*.
//!
//! Client crates (like `tiny-crm-client`) map their HTTP library's errors
//! into this enum, so calling code across the suite handles interop
//! failures uniformly.

use std::fmt;

#[derive(Debug)]
pub enum ApiError {
    /// The request never completed (DNS, connection refused, timeout, ...).
    Transport(String),
    /// The server answered with a non-success status code.
    Status { status: u16, body: String },
    /// The response body could not be decoded into the expected type.
    Decode(String),
}

impl ApiError {
    /// The HTTP status code, if the server responded.
    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Status { status, .. } => Some(*status),
            _ => None,
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Transport(msg) => write!(f, "transport error: {msg}"),
            ApiError::Status { status, body } => write!(f, "API returned HTTP {status}: {body}"),
            ApiError::Decode(msg) => write!(f, "failed to decode API response: {msg}"),
        }
    }
}

impl std::error::Error for ApiError {}
