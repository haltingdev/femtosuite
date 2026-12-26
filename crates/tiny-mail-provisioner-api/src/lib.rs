//! The mail provisioning contract, version 1 (docs/spec/mail-provisioner.md,
//! ADR 82): what tiny-mail asks a service that creates email addresses,
//! and what that service answers. Fields and codes one side doesn't know
//! are kept as they are, never an error.

use serde::{Deserialize, Serialize};

/// The version of the contract these types are for.
pub const CONTRACT: u32 = 1;

pub const STATE_PENDING: &str = "pending";
pub const STATE_READY: &str = "ready";
pub const STATE_FAILED: &str = "failed";
/// Addresses only.
pub const STATE_DELETING: &str = "deleting";

pub const PASSWORD_NONE: &str = "none";
/// Accepted, not in force yet.
pub const PASSWORD_PENDING: &str = "pending";
pub const PASSWORD_SET: &str = "set";

pub const REASON_OWNERSHIP: &str = "ownership";
pub const REASON_WAITING: &str = "waiting";
pub const REASON_BY_HAND: &str = "by_hand";
pub const REASON_PROVIDER_REFUSED: &str = "provider_refused";
pub const REASON_SPAM: &str = "spam";

pub const PURPOSE_OWNERSHIP: &str = "ownership";
pub const PURPOSE_RECEIVING: &str = "receiving";
pub const PURPOSE_SPF: &str = "spf";
pub const PURPOSE_DKIM: &str = "dkim";

pub const ERR_UNAUTHORIZED: &str = "unauthorized";
pub const ERR_LIMIT_REACHED: &str = "limit_reached";
pub const ERR_NOT_FOUND: &str = "not_found";
pub const ERR_DOMAIN_TAKEN: &str = "domain_taken";
pub const ERR_DOMAIN_NOT_READY: &str = "domain_not_ready";
pub const ERR_DOMAIN_HAS_ADDRESSES: &str = "domain_has_addresses";
pub const ERR_ADDRESS_WITHHELD: &str = "address_withheld";
pub const ERR_INVALID: &str = "invalid";
pub const ERR_TOO_MANY_REQUESTS: &str = "too_many_requests";
pub const ERR_UNAVAILABLE: &str = "unavailable";

/// `GET /v1/status`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Status {
    pub contract: u32,
    pub addresses: Quota,
    /// Where the org can change what it has.
    #[serde(default)]
    pub more_url: Option<String>,
    /// When the addresses will be deleted with their mail (RFC 3339).
    #[serde(default)]
    pub ends_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Quota {
    /// `None`: no limit.
    pub limit: Option<u32>,
    pub used: u32,
}

/// A server for mail programs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
    /// `tls` or `starttls`.
    pub security: String,
}

/// A DNS record the org has to set.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    /// `ownership`, `receiving`, `spf` or `dkim`.
    pub purpose: String,
    /// `MX`, `TXT` or `CNAME`.
    pub kind: String,
    /// The full name.
    pub name: String,
    #[serde(default)]
    pub priority: Option<u16>,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Domain {
    pub name: String,
    pub state: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub records: Vec<Record>,
    #[serde(default)]
    pub imap: Option<Server>,
    #[serde(default)]
    pub smtp: Option<Server>,
    #[serde(default)]
    pub webmail_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Address {
    pub name: String,
    pub address: String,
    /// The user name for IMAP and SMTP; `None` while `pending`.
    #[serde(default)]
    pub login: Option<String>,
    pub state: String,
    #[serde(default)]
    pub reason: Option<String>,
    pub password: String,
    #[serde(default = "yes")]
    pub sending: bool,
}

fn yes() -> bool {
    true
}

/// `PUT …/addresses/{name}/password`.
#[derive(Clone, Serialize, Deserialize)]
pub struct SetPassword {
    pub password: String,
}

/// Never print one, not even while debugging.
impl std::fmt::Debug for SetPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SetPassword(…)")
    }
}

/// Every answer that isn't a success.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ErrorBody {
    pub error: String,
}

/// Whether this can be the part before the `@`: 1–64 of `a-z`, `0-9`,
/// `.`, `_`, `-`, a letter or digit at both ends, no two dots in a row.
pub fn is_valid_name(name: &str) -> bool {
    let edge = |b: Option<u8>| b.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    name.len() <= 64
        && edge(name.bytes().next())
        && edge(name.bytes().last())
        && !name.contains("..")
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_".contains(&b))
}

/// Whether this is a password as the app makes them. A service has to
/// accept every one of these.
pub fn is_valid_password(password: &str) -> bool {
    let has = |f: fn(&u8) -> bool| password.as_bytes().iter().any(f);
    password.len() == 24
        && password.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && has(u8::is_ascii_uppercase)
        && has(u8::is_ascii_lowercase)
        && has(u8::is_ascii_digit)
        && has(|b| *b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for ok in ["a", "anna", "anna.b", "a_b-c", "7"] {
            assert!(is_valid_name(ok), "{ok}");
        }
        for bad in ["", ".a", "a.", "a..b", "Anna", "anna@x", "a/b", "ä", "a b", &"a".repeat(65)] {
            assert!(!is_valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn passwords() {
        assert!(is_valid_password("abcdefghijklmnopqrstuA-1"));
        for bad in ["", "abcdefghijklmnopqrstuvA1", "abcdefghijklmnopqrstu-1", "abcdefghijklmnopqrst A-1"] {
            assert!(!is_valid_password(bad), "{bad}");
        }
        assert!(!format!("{:?}", SetPassword { password: "secret".into() }).contains("secret"));
    }

    #[test]
    fn what_a_newer_service_adds_is_ignored() {
        let a: Address =
            serde_json::from_str(r#"{"name":"a","address":"a@b.example","state":"odd","password":"none","aliases":[]}"#).unwrap();
        assert_eq!((a.state.as_str(), a.login, a.sending), ("odd", None, true));
    }
}
