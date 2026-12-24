//! Logging setup shared by all suite apps (ADR 73).
//!
//! The subscriber is fundament's (`fundament_core::telemetry`): one
//! line per event on stdout, colours only on a terminal, the filter
//! from `RUST_LOG` (default `info`). `TINY_LOG_FORMAT=json` writes one
//! JSON object per line, for log collectors.
//!
//! Lines don't show the module they come from. What a line belongs to
//! is a field instead: audit events carry `log="audit"`, the mail
//! poller's `log="mail"`, next to the `target:` of the same name that
//! `RUST_LOG` filters by (`RUST_LOG=warn,audit=info`). A test keeps the
//! two together (`tests/log_fields.rs`).

use fundament_core::telemetry::LogFormat;

/// Initialize logging from `RUST_LOG` and `TINY_LOG_FORMAT`.
pub fn init_tracing() {
    let format = crate::config::get("TINY_LOG_FORMAT").map(|v| LogFormat::parse(v.trim())).unwrap_or(LogFormat::Text);
    fundament_core::telemetry::init(format);
}
