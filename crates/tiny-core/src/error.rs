//! Shared server-side error type for all suite apps.
//! Rendered as a JSON error body by the REST APIs.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// A failure with a stable machine-readable `code` plus arguments
/// (i18n plan step 5, decision 4). Contract crates carry their own
/// copy of this exact shape (`ValidationError`) so they stay free of
/// suite dependencies — the identical field names let every renderer
/// treat both the same way: `tr.t_code(err.code, &err.args)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeError {
    /// Stable kebab-case code; also the Fluent message key.
    pub code: &'static str,
    /// Message variables (name → value).
    pub args: Vec<(String, String)>,
}

impl CodeError {
    pub fn new(code: &'static str) -> Self {
        Self { code, args: Vec::new() }
    }

    pub fn arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.push((name.to_string(), value.into()));
        self
    }
}

impl std::fmt::Display for CodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code)
    }
}

impl std::error::Error for CodeError {}

#[derive(Debug)]
pub enum AppError {
    NotFound(String),
    BadRequest(String),
    /// 400 with a stable machine-readable `code` next to the English
    /// `message` (i18n plan step 5): `{"error": ..., "code": ...}`.
    /// `args` are the message variables, so a web page can render the
    /// code in the reader's language ([`AppError::localized`]).
    BadRequestCode {
        code: String,
        args: Vec<(String, String)>,
        message: String,
    },
    /// 401 — authentication missing or invalid (used by suite auth).
    Unauthorized(String),
    /// 401 with a stable `code`, like [`AppError::BadRequestCode`].
    UnauthorizedCode {
        code: String,
        args: Vec<(String, String)>,
        message: String,
    },
    /// 403 — authenticated but not allowed.
    Forbidden(String),
    /// 409 — the record changed since the caller read it.
    Conflict(String),
    /// 409 with a stable `code`, like [`AppError::BadRequestCode`].
    ConflictCode {
        code: String,
        args: Vec<(String, String)>,
        message: String,
    },
    /// 503 — another app is needed to answer and can't be reached.
    Unavailable(String),
    Internal(anyhow::Error),
}

impl AppError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        AppError::BadRequest(msg.into())
    }

    /// 400 from a coded error: the code travels to API clients, the
    /// message is the caller-rendered (English) text.
    pub fn bad_request_code(code: &str, message: impl Into<String>) -> Self {
        AppError::BadRequestCode { code: code.to_string(), args: Vec::new(), message: message.into() }
    }

    /// 400 from a coded error with message variables.
    pub fn bad_request_coded(code: &str, args: Vec<(String, String)>, message: impl Into<String>) -> Self {
        AppError::BadRequestCode { code: code.to_string(), args, message: message.into() }
    }

    /// 401 from a coded error with message variables.
    pub fn unauthorized_coded(code: &str, args: Vec<(String, String)>, message: impl Into<String>) -> Self {
        AppError::UnauthorizedCode { code: code.to_string(), args, message: message.into() }
    }

    /// 409 from a coded error with message variables.
    pub fn conflict_coded(code: &str, args: Vec<(String, String)>, message: impl Into<String>) -> Self {
        AppError::ConflictCode { code: code.to_string(), args, message: message.into() }
    }

    /// The stable code, for coded errors.
    pub fn code(&self) -> Option<&str> {
        match self {
            AppError::BadRequestCode { code, .. } | AppError::UnauthorizedCode { code, .. } | AppError::ConflictCode { code, .. } => {
                Some(code)
            }
            _ => None,
        }
    }

    /// The error for a person reading a web page: coded errors in the
    /// reader's language, others as their (English) text.
    pub fn localized(&self, tr: &crate::i18n::Tr) -> String {
        match self {
            AppError::BadRequestCode { code, args, .. }
            | AppError::UnauthorizedCode { code, args, .. }
            | AppError::ConflictCode { code, args, .. } => tr.t_code(code, args),
            other => other.to_string(),
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::NotFound(m) => write!(f, "{m}"),
            AppError::BadRequest(m) => write!(f, "{m}"),
            AppError::BadRequestCode { message, .. } => write!(f, "{message}"),
            AppError::Unauthorized(m) => write!(f, "{m}"),
            AppError::UnauthorizedCode { message, .. } => write!(f, "{message}"),
            AppError::Forbidden(m) => write!(f, "{m}"),
            AppError::Conflict(m) => write!(f, "{m}"),
            AppError::ConflictCode { message, .. } => write!(f, "{message}"),
            AppError::Unavailable(m) => write!(f, "{m}"),
            AppError::Internal(e) => write!(f, "{e:#}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::RowNotFound => AppError::NotFound("row not found".to_string()),
            other => AppError::Internal(anyhow::Error::new(other)),
        }
    }
}

impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        AppError::Internal(e)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match &self {
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, m.clone()),
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, m.clone()),
            AppError::BadRequestCode { code, message, .. } => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": message, "code": code }))).into_response()
            }
            AppError::ConflictCode { code, message, .. } => {
                return (StatusCode::CONFLICT, Json(json!({ "error": message, "code": code }))).into_response()
            }
            AppError::UnauthorizedCode { code, message, .. } => {
                return (StatusCode::UNAUTHORIZED, Json(json!({ "error": message, "code": code }))).into_response()
            }
            AppError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, m.clone()),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, m.clone()),
            AppError::Conflict(m) => (StatusCode::CONFLICT, m.clone()),
            AppError::Unavailable(m) => (StatusCode::SERVICE_UNAVAILABLE, m.clone()),
            AppError::Internal(e) => {
                tracing::error!("internal error: {e:#}");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal server error".to_string())
            }
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

pub type AppResult<T> = Result<T, AppError>;
