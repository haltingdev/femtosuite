//! Credentials at rest (mailbox logins, API keys of integrations), sealed
//! by [`tiny_core::seal`] under a key derived from `TINY_CRM_SECRET_KEY`
//! (one per instance). Slots are e.g. `mailbox:<id>:<field>` or
//! `brevo:api_key`. Losing the key means re-entering the passwords, not
//! losing mail.

use tiny_core::seal::Sealer;

const ENV: &str = "TINY_CRM_SECRET_KEY";
/// Dates from when only mailboxes had secrets. It is part of the key:
/// changing it would lose every stored value.
const LABEL: &str = "tiny-crm mailbox secrets v1";

/// The instance's secret key. `Debug` never shows it.
#[derive(Clone)]
pub struct SecretKey(Sealer);

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretKey(***)")
    }
}

/// Why a secret could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    /// `TINY_CRM_SECRET_KEY` is not set.
    NoKey,
    /// Wrong key, a tampered value, or a value moved to another row.
    Undecryptable,
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoKey => f.write_str("TINY_CRM_SECRET_KEY is not set"),
            Self::Undecryptable => f.write_str("a stored secret cannot be decrypted (was TINY_CRM_SECRET_KEY changed?); re-enter it"),
        }
    }
}

impl std::error::Error for SecretError {}

impl SecretKey {
    /// Derive the key from the configured value (at least
    /// [`tiny_core::seal::MIN_KEY_LEN`] characters, e.g. `openssl rand -base64 32`).
    pub fn from_config(value: &str) -> Result<Self, String> {
        Sealer::new(ENV, LABEL, value).map(Self)
    }

    /// From the environment: `Ok(None)` when unset.
    pub fn from_env() -> Result<Option<Self>, String> {
        Ok(Sealer::from_env(ENV, LABEL)?.map(Self))
    }

    /// Seal `plain` for `slot`.
    pub fn seal(&self, slot: &str, plain: &str) -> String {
        self.0.seal(slot, plain)
    }

    /// Open a sealed value.
    pub fn open(&self, slot: &str, sealed: &str) -> Result<String, SecretError> {
        self.0.open(slot, sealed).ok_or(SecretError::Undecryptable)
    }
}

/// Seal with an optional key: empty input stays empty (no secret).
pub fn seal_opt(key: Option<&SecretKey>, slot: &str, plain: &str) -> Result<String, SecretError> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    Ok(key.ok_or(SecretError::NoKey)?.seal(slot, plain))
}

/// Open with an optional key: empty stays empty.
pub fn open_opt(key: Option<&SecretKey>, slot: &str, sealed: &str) -> Result<String, SecretError> {
    if sealed.is_empty() {
        return Ok(String::new());
    }
    key.ok_or(SecretError::NoKey)?.open(slot, sealed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &str) -> SecretKey {
        SecretKey::from_config(s).unwrap()
    }

    const K: &str = "0123456789abcdef0123456789abcdef-test";

    #[test]
    fn round_trip_and_fresh_nonces() {
        let k = key(K);
        let a = k.seal("mailbox:1:imap_password", "hunter2");
        let b = k.seal("mailbox:1:imap_password", "hunter2");
        assert_ne!(a, b, "fresh nonce per seal");
        assert!(a.starts_with("v1:") && !a.contains("hunter2"));
        assert_eq!(k.open("mailbox:1:imap_password", &a).unwrap(), "hunter2");
    }

    #[test]
    fn bound_to_row_field_and_key() {
        let k = key(K);
        let sealed = k.seal("mailbox:1:imap_password", "hunter2");
        assert_eq!(k.open("mailbox:2:imap_password", &sealed), Err(SecretError::Undecryptable));
        assert_eq!(k.open("mailbox:1:smtp_password", &sealed), Err(SecretError::Undecryptable));
        let other = key("another-key-that-is-long-enough-0123456789");
        assert_eq!(other.open("mailbox:1:imap_password", &sealed), Err(SecretError::Undecryptable));
        let mut tampered = sealed.clone();
        tampered.pop();
        tampered.push(if sealed.ends_with('A') { 'B' } else { 'A' });
        assert_eq!(k.open("mailbox:1:imap_password", &tampered), Err(SecretError::Undecryptable));
        assert_eq!(k.open("mailbox:1:imap_password", "hunter2"), Err(SecretError::Undecryptable));
    }

    #[test]
    fn short_keys_are_refused_and_debug_hides_the_key() {
        assert!(SecretKey::from_config("short").is_err());
        assert_eq!(format!("{:?}", key(K)), "SecretKey(***)");
    }

    #[test]
    fn optional_helpers() {
        assert_eq!(seal_opt(None, "f", ""), Ok(String::new()));
        assert_eq!(seal_opt(None, "f", "x"), Err(SecretError::NoKey));
        assert_eq!(open_opt(None, "f", "v1:abc"), Err(SecretError::NoKey));
        let k = key(K);
        let s = seal_opt(Some(&k), "f", "x").unwrap();
        assert_eq!(open_opt(Some(&k), "f", &s), Ok("x".into()));
    }

    /// Sealed by the version that knew only mailboxes (before the slots):
    /// stored credentials must keep opening.
    #[test]
    fn values_from_before_the_slots_still_open() {
        let sealed = "v1:+gMs19UaVi19T0csS6WW/BFArO2dnHW3ejnb1pNT0eWc4+Q=";
        assert_eq!(key(K).open(&crate::mail::secrets::slot(7, "imap_password"), sealed).unwrap(), "hunter2");
    }
}
