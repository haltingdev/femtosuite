//! Web UI: Form inputs.

use super::*;

// ---- Form inputs ----

#[derive(Deserialize)]
pub(super) struct MessageForm {
    pub(super) body: String,
    #[serde(default = "default_direction")]
    pub(super) direction: String,
}

#[derive(Deserialize)]
pub(super) struct StatusForm {
    pub(super) status: String,
}

#[derive(Deserialize)]
pub(super) struct EditQuery {
    pub(super) edit: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct DeleteForm {
    pub(super) next: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct TicketEditInput {
    pub(super) subject: String,
    pub(super) contact_id: Option<String>,
    #[serde(default)]
    pub(super) category_id: Option<String>,
    #[serde(default)]
    pub(super) priority: Option<String>,
    /// Comma-separated tag names.
    #[serde(default)]
    pub(super) tags: String,
    pub(super) next: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ContactEditInput {
    pub(super) name: String,
    pub(super) company_id: Option<String>,
    #[serde(default)]
    pub(super) email: String,
    #[serde(default)]
    pub(super) phone: String,
    #[serde(default)]
    pub(super) notes: String,
    /// Comma-separated tag names.
    #[serde(default)]
    pub(super) tags: String,
    pub(super) next: Option<String>,
    #[serde(flatten)]
    pub(super) billing: BillingInput,
}

#[derive(Deserialize)]
pub(super) struct DealEditInput {
    pub(super) title: String,
    pub(super) contact_id: Option<String>,
    #[serde(default)]
    pub(super) value: String,
    /// ISO 4217 code from the currency picker; empty falls back to the
    /// server default (`TINY_DEFAULT_CURRENCY`, else EUR).
    #[serde(default)]
    pub(super) currency: String,
    pub(super) stage: String,
    /// Comma-separated tag names.
    #[serde(default)]
    pub(super) tags: String,
    pub(super) next: Option<String>,
}

pub(super) fn default_direction() -> String {
    "outbound".to_string()
}

pub(super) fn parse_optional_id(value: &Option<String>) -> Option<i64> {
    value.as_deref().filter(|s| !s.trim().is_empty()).and_then(|s| s.trim().parse::<i64>().ok())
}

#[derive(Deserialize)]
pub(super) struct CompanyEditInput {
    pub(super) name: String,
    /// Comma-separated tag names (the company's type and more).
    #[serde(default)]
    pub(super) tags: String,
    /// Only on the edit form.
    #[serde(default)]
    pub(super) primary_contact_id: Option<String>,
    pub(super) next: Option<String>,
    #[serde(flatten)]
    pub(super) billing: BillingInput,
}

/// The billing section of the company and contact edit forms (ADR 40).
/// Absent on the "new" forms, where every field stays empty.
#[derive(Deserialize, Default, Clone)]
pub(super) struct BillingInput {
    #[serde(default)]
    pub(super) billing_name: String,
    #[serde(default)]
    pub(super) billing_street: String,
    #[serde(default)]
    pub(super) billing_postcode: String,
    #[serde(default)]
    pub(super) billing_city: String,
    #[serde(default)]
    pub(super) billing_country: String,
    #[serde(default)]
    pub(super) billing_vat_id: String,
    #[serde(default)]
    pub(super) billing_email: String,
    #[serde(default)]
    pub(super) billing_terms: String,
    #[serde(default)]
    pub(super) billing_reference: String,
}

impl BillingInput {
    /// The form as typed back, and the details it describes.
    pub(super) fn parse(&self) -> (BillingForm, Result<BillingDetails, ValidationError>) {
        let form = BillingForm {
            name: self.billing_name.clone(),
            street: self.billing_street.clone(),
            postcode: self.billing_postcode.clone(),
            city: self.billing_city.clone(),
            country: self.billing_country.clone(),
            vat_id: self.billing_vat_id.clone(),
            email: self.billing_email.clone(),
            terms: self.billing_terms.trim().to_string(),
            reference: self.billing_reference.clone(),
        };
        let terms = if form.terms.is_empty() {
            Ok(None)
        } else {
            form.terms
                .parse::<i64>()
                .map(Some)
                .map_err(|_| ValidationError::new("payment-terms-invalid").arg("max", MAX_PAYMENT_DAYS.to_string()))
        };
        let details = terms.and_then(|payment_terms_days| {
            let b = BillingDetails {
                name: form.name.clone(),
                street: form.street.clone(),
                postcode: form.postcode.clone(),
                city: form.city.clone(),
                country: form.country.clone(),
                vat_id: form.vat_id.clone(),
                invoice_email: form.email.clone(),
                payment_terms_days,
                buyer_reference: form.reference.clone(),
            }
            .normalized();
            b.validate().map(|_| b)
        });
        (form, details)
    }
}
