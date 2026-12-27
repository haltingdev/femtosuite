//! Seals what an app has to store but nobody may read (ADR 24, 32, 95).
//! The cipher is ChaCha20-Poly1305, and its key is derived from a value in
//! the app's environment.
//!
//! Passwords and tokens for other services are needed in clear to log
//! in, so they can't be hashed. Each value is sealed with a fresh random
//! nonce and bound to its slot, the place it is stored in (associated
//! data, e.g. `mailbox:<id>:<field>`), so a ciphertext copied into
//! another row or column does not open.
//! Stored form: `v1:` + base64(nonce ‖ ciphertext).
//!
//! Neither a slot's name nor an app's label may ever change: values
//! stored under them would no longer open.

use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rand::RngCore;
use sha2::{Digest, Sha256};

/// Minimum length of a configured secret.
pub const MIN_KEY_LEN: usize = 32;

/// Seals and opens an app's stored credentials. `Debug` never shows the key.
#[derive(Clone)]
pub struct Sealer(Key);

impl std::fmt::Debug for Sealer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sealer(***)")
    }
}

impl Sealer {
    /// Derive the key from the value of the environment variable `name`.
    /// `label` keeps apart the keys of apps that were given the same value.
    pub fn new(name: &str, label: &str, value: &str) -> Result<Self, String> {
        let value = value.trim();
        if value.len() < MIN_KEY_LEN {
            return Err(format!("{name} must be at least {MIN_KEY_LEN} characters (generate one with `openssl rand -base64 32`)"));
        }
        let mut h = Sha256::new();
        h.update(label.as_bytes());
        h.update(b"\0");
        h.update(value.as_bytes());
        Ok(Self(Key::clone_from_slice(&h.finalize())))
    }

    /// From the environment: `Ok(None)` when unset.
    pub fn from_env(name: &str, label: &str) -> Result<Option<Self>, String> {
        match crate::config::get(name) {
            Some(v) if !v.trim().is_empty() => Self::new(name, label, &v).map(Some),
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

    /// Open a sealed value. `None`: another key, a changed value, or one
    /// from another slot.
    pub fn open(&self, slot: &str, sealed: &str) -> Option<String> {
        let bytes = base64::engine::general_purpose::STANDARD.decode(sealed.strip_prefix("v1:")?).ok()?;
        if bytes.len() < 12 + 16 {
            return None;
        }
        let (nonce, ct) = bytes.split_at(12);
        let plain = ChaCha20Poly1305::new(&self.0).decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad: slot.as_bytes() }).ok()?;
        String::from_utf8(plain).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALUE: &str = "0123456789abcdef0123456789abcdef-test";

    #[test]
    fn a_value_opens_only_where_it_belongs() {
        let key = |label: &str| Sealer::new("X", label, VALUE).unwrap();
        let sealed = key("one app").seal("a:1", "hunter2");
        assert!(!sealed.contains("hunter2"));
        assert_ne!(sealed, key("one app").seal("a:1", "hunter2"), "a fresh nonce each time");
        assert_eq!(key("one app").open("a:1", &sealed).as_deref(), Some("hunter2"));
        assert_eq!(key("one app").open("a:2", &sealed), None);
        assert_eq!(key("another app").open("a:1", &sealed), None);
        assert_eq!(key("one app").open("a:1", "hunter2"), None);
        assert!(Sealer::new("X", "one app", "short").unwrap_err().starts_with("X must be"));
        assert_eq!(format!("{:?}", key("one app")), "Sealer(***)");
    }
}
