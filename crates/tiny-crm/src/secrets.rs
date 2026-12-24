//! Credentials at rest (mailbox logins, API keys of integrations):
//! ChaCha20-Poly1305 under a key derived from `TINY_CRM_SECRET_KEY` (one
//! per instance).
//!
//! Passwords and tokens are needed in clear to log in, so they can't be
//! hashed. Each value is sealed with a fresh random nonce and bound to
//! its slot, the place it is stored in (associated data, e.g.
//! `mailbox:<id>:<field>` or `brevo:api_key`), so a ciphertext copied
//! into another row or column does not decrypt.
//! Stored form: `v1:` + base64(nonce ‖ ciphertext). Losing the key
//! means re-entering the passwords, not losing mail.
//!
//! A slot's name must never change: values stored under it would no
//! longer open.

use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rand::RngCore;
use sha2::{Digest, Sha256};

/// Minimum length of `TINY_CRM_SECRET_KEY`.
pub const MIN_KEY_LEN: usize = 32;

/// The instance's secret key. `Debug` never shows it.
#[derive(Clone)]
pub struct SecretKey(Key);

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
    /// [`MIN_KEY_LEN`] characters, e.g. `openssl rand -base64 32`).
    pub fn from_config(value: &str) -> Result<Self, String> {
        let value = value.trim();
        if value.len() < MIN_KEY_LEN {
            return Err(format!(
                "TINY_CRM_SECRET_KEY must be at least {MIN_KEY_LEN} characters (generate one with `openssl rand -base64 32`)"
            ));
        }
        let mut h = Sha256::new();
        // The label dates from when only mailboxes had secrets. It is part
        // of the key: changing it would lose every stored value.
        h.update(b"tiny-crm mailbox secrets v1\0");
        h.update(value.as_bytes());
        Ok(Self(Key::clone_from_slice(&h.finalize())))
    }

    /// From the environment: `Ok(None)` when unset.
    pub fn from_env() -> Result<Option<Self>, String> {
        match tiny_core::config::get("TINY_CRM_SECRET_KEY") {
            Some(v) if !v.trim().is_empty() => Self::from_config(&v).map(Some),
            _ => Ok(None),
        }
    }

    /// Seal `plain` for `slot`.
    pub fn seal(&self, slot: &str, plain: &str) -> String {
        let cipher = ChaCha20Poly1305::new(&self.0);
        let mut nonce = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce);
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain.as_bytes(), aad: slot.as_bytes() })
            .expect("chacha20poly1305 encryption cannot fail for in-memory input");
        let mut out = nonce.to_vec();
        out.extend_from_slice(&ct);
        format!("v1:{}", base64::engine::general_purpose::STANDARD.encode(out))
    }

    /// Open a sealed value.
    pub fn open(&self, slot: &str, sealed: &str) -> Result<String, SecretError> {
        let b64 = sealed.strip_prefix("v1:").ok_or(SecretError::Undecryptable)?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| SecretError::Undecryptable)?;
        if bytes.len() < 12 + 16 {
            return Err(SecretError::Undecryptable);
        }
        let (nonce, ct) = bytes.split_at(12);
        let plain = ChaCha20Poly1305::new(&self.0)
            .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad: slot.as_bytes() })
            .map_err(|_| SecretError::Undecryptable)?;
        String::from_utf8(plain).map_err(|_| SecretError::Undecryptable)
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
