//! Token generation and hashing helpers.
//!
//! Raw tokens exist only in cookies and email links; the database
//! stores SHA-256 hashes, so a database leak doesn't leak usable
//! credentials.

use sha2::{Digest, Sha256};
pub use tiny_core::web::random_token;

/// A 6-digit numeric code (autofill-friendly on macOS/iOS with
/// `autocomplete="one-time-code"`). Delegates to
/// `fundament_auth::token::random_code`.
pub fn random_code() -> String {
    fundament_auth::token::random_code()
}

/// SHA-256 hex digest of a token or code. Delegates to
/// `fundament_auth::token::hash`.
pub fn sha256_hex(input: &str) -> String {
    fundament_auth::token::hash(input)
}

/// SHA-256 hex digest of any bytes (e.g. the org logo's version).
pub fn sha256_bytes_hex(input: &[u8]) -> String {
    let digest = Sha256::digest(input);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}
