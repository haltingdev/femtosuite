//! The mailbox slots of [`crate::secrets`]: one per mailbox and field.

pub use crate::secrets::{SecretError, SecretKey};

/// Where a mailbox's secret `field` is stored.
pub fn slot(mailbox_id: i64, field: &str) -> String {
    format!("mailbox:{mailbox_id}:{field}")
}

/// Seal with an optional key: empty input stays empty (no secret).
pub fn seal_opt(key: Option<&SecretKey>, mailbox_id: i64, field: &str, plain: &str) -> Result<String, SecretError> {
    crate::secrets::seal_opt(key, &slot(mailbox_id, field), plain)
}

/// Open with an optional key: empty stays empty.
pub fn open_opt(key: Option<&SecretKey>, mailbox_id: i64, field: &str, sealed: &str) -> Result<String, SecretError> {
    crate::secrets::open_opt(key, &slot(mailbox_id, field), sealed)
}
