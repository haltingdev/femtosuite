//! API contract types for tiny-mail (ADR 1, ADR 4, ADR 77), shared by
//! the server and `tiny-mail-client`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The provider id for "not in the list": the org enters every record.
pub const OTHER_PROVIDER: &str = "other";
/// The provider id for domains whose addresses are created in the suite
/// (ADR 82). Only there when the instance has a service for it.
pub const INCLUDED_PROVIDER: &str = "included";
/// Most records of one kind in a [`Setup`].
pub const MAX_RECORDS: usize = 10;
/// Longest value of a record, in bytes (a 4096-bit DKIM key fits).
pub const MAX_VALUE: usize = 1000;

// ---- Values ----

pub const STATUS_SETUP: &str = "setup";
pub const STATUS_CONNECTED: &str = "connected";
pub const STATUS_BROKEN: &str = "broken";

/// Proves that the domain is the org's; only for [`INCLUDED_PROVIDER`].
pub const PURPOSE_OWNERSHIP: &str = "ownership";
pub const PURPOSE_RECEIVING: &str = "receiving";
pub const PURPOSE_SPF: &str = "spf";
pub const PURPOSE_DKIM: &str = "dkim";
pub const PURPOSE_DMARC: &str = "dmarc";

pub const STATE_OK: &str = "ok";
pub const STATE_MISSING: &str = "missing";
pub const STATE_WRONG: &str = "wrong";
pub const STATE_UNKNOWN: &str = "unknown";

/// Where mail goes: a mail server and its priority.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct MxRecord {
    /// Lower numbers are tried first.
    pub priority: u16,
    pub host: String,
}

/// A DKIM record as the provider gives it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct DkimRecord {
    /// The name below the domain, e.g. `key1._domainkey`.
    pub name: String,
    /// `cname` (an alias for the provider's record) or `txt` (the key itself).
    pub kind: String,
    pub value: String,
}

/// Which provider the domain uses, and what only the org knows. What
/// the provider's preset already holds is ignored.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Setup {
    /// An id from `GET /api/v1/providers`; `other` for any provider.
    pub provider: String,
    #[serde(default)]
    pub mx: Vec<MxRecord>,
    /// SPF terms, e.g. `include:spf.example.com`.
    #[serde(default)]
    pub spf: Vec<String>,
    #[serde(default)]
    pub dkim: Vec<DkimRecord>,
}

impl Setup {
    /// Shape and limits. Whether host names are real ones, the server
    /// checks.
    pub fn validate(&self) -> Result<(), ValidationError> {
        for (kind, n) in [("MX", self.mx.len()), ("SPF", self.spf.len()), ("DKIM", self.dkim.len())] {
            if n > MAX_RECORDS {
                return Err(ValidationError::new("too-many-records").arg("kind", kind).arg("max", MAX_RECORDS.to_string()));
            }
        }
        for term in &self.spf {
            let printable = !term.is_empty() && term.len() <= 255 && term.bytes().all(|b| b.is_ascii_graphic());
            // `all` ends a record, and the version starts it: neither lets anyone send.
            let bare = term.trim_start_matches(['+', '-', '~', '?']).to_ascii_lowercase();
            if !printable || bare == "all" || bare.starts_with("v=") {
                return Err(ValidationError::new("spf-invalid").arg("value", term));
            }
        }
        for d in &self.dkim {
            let fits = d.value.len() <= MAX_VALUE && d.value.bytes().all(|b| b.is_ascii_graphic() || b == b' ');
            let kind_ok = match d.kind.as_str() {
                "cname" => !d.value.is_empty() && !d.value.contains(' '),
                "txt" => d.value.split(';').any(|t| t.trim().strip_prefix("p=").is_some_and(|key| !key.trim().is_empty())),
                _ => false,
            };
            if !fits || !kind_ok {
                return Err(ValidationError::new("dkim-invalid").arg("value", &d.name));
            }
        }
        Ok(())
    }
}

/// `POST /api/v1/domains`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NewDomain {
    pub name: String,
    #[serde(flatten)]
    pub setup: Setup,
}

/// One record as a DNS form asks for it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct DnsRecord {
    /// The full name, e.g. `_dmarc.example.com`.
    pub name: String,
    /// `MX`, `TXT` or `CNAME`.
    pub kind: String,
    pub priority: Option<u16>,
    pub value: String,
}

/// How one purpose stands.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct RecordCheck {
    /// `ownership`, `receiving`, `spf`, `dkim` or `dmarc`.
    pub purpose: String,
    /// The full name the records are at.
    pub name: String,
    /// `ok`, `missing`, `wrong` or `unknown` (the lookup failed).
    pub state: String,
    /// Records to add.
    pub set: Vec<DnsRecord>,
    /// Records that have to go.
    pub remove: Vec<DnsRecord>,
}

/// A mail domain and what the last check found.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Domain {
    pub id: i64,
    /// As in DNS (umlauts as punycode).
    pub name: String,
    pub display_name: String,
    pub setup: Setup,
    /// `setup`, `connected`, or `broken`: it was connected, and a record
    /// that was right is missing or wrong now.
    pub status: String,
    /// Where mail goes today: `here`, `nowhere`, `elsewhere` or `unknown`.
    pub delivery: String,
    pub checks: Vec<RecordCheck>,
    /// Only for [`INCLUDED_PROVIDER`].
    #[serde(default)]
    pub service: Option<DomainService>,
    pub checked_at: Option<String>,
    pub connected_at: Option<String>,
    pub broken_since: Option<String>,
    pub created_at: String,
}

/// What the service that creates the addresses says about a domain.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct DomainService {
    /// `pending`, `ready` (addresses can be created) or `failed`.
    pub state: String,
    pub reason: Option<String>,
    pub imap: Option<MailServer>,
    pub smtp: Option<MailServer>,
    /// Where people read mail with the address and its password.
    pub webmail_url: Option<String>,
}

/// A server for mail programs.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct MailServer {
    pub host: String,
    pub port: u16,
    /// `tls` (from the start) or `starttls`.
    pub security: String,
}

/// A provider we know the records of (`GET /api/v1/providers`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Provider {
    pub id: String,
    pub name: String,
    /// What the org has to enter, because it differs per domain: `mx`,
    /// `spf`, `dkim`.
    pub asks: Vec<String>,
    pub imap: Option<MailServer>,
    pub smtp: Option<MailServer>,
}

// ---- Addresses (ADR 82) ----

pub const HOLDER_PERSON: &str = "person";
pub const HOLDER_TEAM: &str = "team";

/// What the org may create.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Offer {
    /// `None`: no limit.
    pub limit: Option<u32>,
    pub used: u32,
    /// Where the org can change that.
    pub more_url: Option<String>,
    /// When all addresses will be deleted with their mail.
    pub ends_at: Option<String>,
}

/// `GET /api/v1/addresses`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct AddressList {
    pub offer: Offer,
    pub addresses: Vec<Address>,
}

/// An email address on one of the org's domains.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Address {
    /// As in DNS (umlauts in the domain as punycode).
    pub address: String,
    pub display_address: String,
    pub domain_id: i64,
    /// `pending`, `ready`, `failed` or `deleting`.
    pub state: String,
    pub reason: Option<String>,
    /// `None`: not given to anyone.
    pub holder: Option<Holder>,
    /// `none` (its holder hasn't set one), `pending` or `set`.
    pub password: String,
    /// `false`: the provider has stopped its outgoing mail.
    pub sending: bool,
    /// The user name for mail programs.
    pub login: Option<String>,
}

/// Who an address was given to.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Holder {
    /// `person` or `team` (a shared mailbox in tiny-crm).
    pub kind: String,
    /// Only for a person.
    pub user_id: Option<i64>,
    /// Empty when the person is gone.
    pub name: String,
    /// `none`, `waiting` or `connected`; only for the team.
    pub mailbox: Option<String>,
}

/// To whom an address goes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct GiveTo {
    /// `person` or `team`.
    pub kind: String,
    #[serde(default)]
    pub user_id: Option<i64>,
}

/// `POST /api/v1/addresses`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NewAddress {
    pub domain_id: i64,
    /// The part before the `@`.
    pub name: String,
    pub holder: GiveTo,
}

/// An address after a change, and whether its person got a mail about it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ChangedAddress {
    pub address: Address,
    /// `None`: there was nobody to tell.
    pub told: Option<bool>,
}

/// The answer to setting a password: the only time it is shown.
#[derive(Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NewPassword {
    pub address: Address,
    pub password: String,
}

/// Without the password: this may end up in a log.
impl std::fmt::Debug for NewPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewPassword").field("address", &self.address.address).finish_non_exhaustive()
    }
}

/// `POST /api/v1/addresses/{address}/delete`. Its mail goes too, for good.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct DeleteAddress {
    /// The address once more, so nobody deletes one by accident.
    pub confirm: String,
}

/// A validation failure with a stable code (same shape as in the other
/// contract crates; the ftl key equals the code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub code: &'static str,
    pub args: Vec<(String, String)>,
}

impl ValidationError {
    pub fn new(code: &'static str) -> Self {
        Self { code, args: Vec::new() }
    }

    pub fn arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.push((name.to_string(), value.into()));
        self
    }
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)
    }
}

impl std::error::Error for ValidationError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn spf(term: &str) -> Setup {
        Setup { spf: vec![term.into()], ..Default::default() }
    }

    fn dkim(kind: &str, value: &str) -> Setup {
        Setup { dkim: vec![DkimRecord { name: "k1._domainkey".into(), kind: kind.into(), value: value.into() }], ..Default::default() }
    }

    #[test]
    fn spf_terms_name_a_sender() {
        assert!(spf("include:spf.example.com").validate().is_ok());
        assert!(spf("ip4:192.0.2.0/24").validate().is_ok());
        for bad in ["", "~all", "all", "v=spf1", "include:a b", "include:ä.example"] {
            assert_eq!(spf(bad).validate().unwrap_err().code, "spf-invalid", "{bad:?}");
        }
    }

    #[test]
    fn dkim_records_hold_a_key_or_an_alias() {
        assert!(dkim("cname", "k1.mail.example").validate().is_ok());
        assert!(dkim("txt", "v=DKIM1; k=rsa; p=MIGf MA0").validate().is_ok());
        for (kind, value) in [("cname", ""), ("cname", "a b"), ("txt", "v=DKIM1; p="), ("txt", "hello"), ("mx", "x"), ("txt", "p=a\nb")] {
            assert_eq!(dkim(kind, value).validate().unwrap_err().code, "dkim-invalid", "{kind} {value:?}");
        }
    }

    #[test]
    fn a_new_domain_is_flat_json() {
        let d: NewDomain = serde_json::from_str(r#"{"name":"example.com","provider":"other","spf":["mx"]}"#).unwrap();
        assert_eq!((d.name.as_str(), d.setup.provider.as_str(), d.setup.spf.len()), ("example.com", "other", 1));
    }
}
