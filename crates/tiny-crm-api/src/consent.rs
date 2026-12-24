//! Marketing consent of contacts (plan integrations.md, step 2).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::ValidationError;

/// Nobody recorded anything: no marketing mail.
pub const CONSENT_UNKNOWN: &str = "unknown";
/// Agreed to marketing mail, with a source as proof.
pub const CONSENT_AGREED: &str = "agreed";
/// Doesn't want marketing mail (any more).
pub const CONSENT_UNSUBSCRIBED: &str = "unsubscribed";
pub const CONSENT_STATUSES: &[&str] = &[CONSENT_UNKNOWN, CONSENT_AGREED, CONSENT_UNSUBSCRIBED];

pub const MAX_CONSENT_SOURCE: usize = 200;

pub(crate) fn default_consent() -> String {
    CONSENT_UNKNOWN.to_string()
}

/// `PUT /api/v1/contacts/{id}/consent`: record a change. It goes to every
/// contact with the same email address, since consent is for an address.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct SetConsent {
    /// `unknown`, `agreed` or `unsubscribed`.
    pub status: String,
    /// The day the person agreed or unsubscribed (YYYY-MM-DD), not in
    /// the future; omitted = not known.
    #[serde(default)]
    pub happened_on: Option<String>,
    /// Where it comes from ("trade fair form 2026"); required for `agreed`.
    #[serde(default)]
    pub source: String,
}

impl SetConsent {
    /// Shape checks; the server checks the date.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !CONSENT_STATUSES.contains(&self.status.as_str()) {
            return Err(ValidationError::new("consent-status-invalid").arg("allowed", CONSENT_STATUSES.join(", ")));
        }
        if self.status == CONSENT_AGREED && self.source.trim().is_empty() {
            return Err(ValidationError::new("consent-source-required"));
        }
        if self.source.trim().chars().count() > MAX_CONSENT_SOURCE {
            return Err(ValidationError::new("consent-source-too-long").arg("max", MAX_CONSENT_SOURCE.to_string()));
        }
        Ok(())
    }
}

/// One recorded change (`GET /api/v1/contacts/{id}/consent`, newest first).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct ConsentEvent {
    pub id: i64,
    pub contact_id: i64,
    pub status: String,
    pub happened_on: Option<String>,
    pub source: String,
    /// The contact's address at that time.
    pub email: String,
    pub actor_user_id: Option<i64>,
    pub actor_label: String,
    /// `manual`, `import`, an integration's id (`brevo`: unsubscribed
    /// there) or `address`
    /// (taken over from another contact with the same address).
    pub origin: String,
    pub created_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agreeing_needs_a_source() {
        let c = |status: &str, source: &str| SetConsent { status: status.into(), source: source.into(), ..Default::default() }.validate();
        assert!(c("agreed", "Messe 2026").is_ok());
        assert_eq!(c("agreed", " ").unwrap_err().code, "consent-source-required");
        assert!(c("unsubscribed", "").is_ok());
        assert_eq!(c("yes", "x").unwrap_err().code, "consent-status-invalid");
        assert_eq!(c("agreed", &"x".repeat(MAX_CONSENT_SOURCE + 1)).unwrap_err().code, "consent-source-too-long");
    }
}
