//! Billing details of a company or contact (ADR 40): what an invoice
//! needs of its buyer. Kept in a table of their own, with their own
//! endpoints, so the company and contact contracts stay as they are.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::types::{is_plausible_email, ValidationError};

pub const MAX_BILLING_FIELD: usize = 200;
pub const MAX_PAYMENT_DAYS: i64 = 365;

/// Empty strings are "not set"; an empty `name` means the company's or
/// contact's own name.
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
#[serde(default)]
pub struct BillingDetails {
    /// The name on invoices, if not the company's or contact's.
    pub name: String,
    pub street: String,
    pub postcode: String,
    pub city: String,
    /// ISO 3166-1 alpha-2, e.g. `DE`.
    pub country: String,
    pub vat_id: String,
    /// Where invoices go (the buyer's electronic address, BT-49).
    pub invoice_email: String,
    pub payment_terms_days: Option<i64>,
    /// BT-10: the Leitweg-ID for public-sector buyers, else any reference.
    pub buyer_reference: String,
}

/// Two capital letters.
pub fn is_country_code(s: &str) -> bool {
    s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase())
}

/// A VAT ID's shape: country prefix, then 2 to 13 letters or digits.
pub fn is_vat_id(s: &str) -> bool {
    s.len() >= 4
        && s.len() <= 15
        && s.as_bytes()[..2].iter().all(|b| b.is_ascii_uppercase())
        && s[2..].bytes().all(|b| b.is_ascii_alphanumeric())
}

impl BillingDetails {
    /// Trimmed, codes in capitals, VAT ID without spaces.
    pub fn normalized(mut self) -> Self {
        for f in [&mut self.name, &mut self.street, &mut self.postcode, &mut self.city, &mut self.invoice_email, &mut self.buyer_reference]
        {
            *f = f.trim().to_string();
        }
        self.country = self.country.trim().to_uppercase();
        self.vat_id = self.vat_id.replace(' ', "").to_uppercase();
        self
    }

    pub fn is_empty(&self) -> bool {
        *self == BillingDetails::default()
    }

    /// Shape checks; whether an invoice can be issued is tiny-orders'
    /// question (ADR 40).
    pub fn validate(&self) -> Result<(), ValidationError> {
        let fields = [&self.name, &self.street, &self.postcode, &self.city, &self.invoice_email, &self.buyer_reference];
        if fields.iter().any(|f| f.chars().count() > MAX_BILLING_FIELD) {
            return Err(ValidationError::new("billing-field-too-long").arg("max", MAX_BILLING_FIELD.to_string()));
        }
        if !self.country.is_empty() && !is_country_code(&self.country) {
            return Err(ValidationError::new("country-invalid"));
        }
        if !self.vat_id.is_empty() && !is_vat_id(&self.vat_id) {
            return Err(ValidationError::new("vat-id-invalid"));
        }
        if !self.invoice_email.is_empty() && !is_plausible_email(&self.invoice_email) {
            return Err(ValidationError::new("invoice-email-invalid"));
        }
        if self.payment_terms_days.is_some_and(|d| !(0..=MAX_PAYMENT_DAYS).contains(&d)) {
            return Err(ValidationError::new("payment-terms-invalid").arg("max", MAX_PAYMENT_DAYS.to_string()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn billing_details_are_normalized_and_checked() {
        let b = BillingDetails { country: " fr".into(), vat_id: "fr 12 345678901".into(), ..Default::default() }.normalized();
        assert_eq!((b.country.as_str(), b.vat_id.as_str()), ("FR", "FR12345678901"));
        assert!(b.validate().is_ok());
        assert!(BillingDetails::default().validate().is_ok() && BillingDetails::default().is_empty());
        let bad = |b: BillingDetails| b.validate().unwrap_err().code;
        assert_eq!(bad(BillingDetails { country: "France".into(), ..Default::default() }), "country-invalid");
        assert_eq!(bad(BillingDetails { vat_id: "12345".into(), ..Default::default() }), "vat-id-invalid");
        assert_eq!(bad(BillingDetails { invoice_email: "nope".into(), ..Default::default() }), "invoice-email-invalid");
        assert_eq!(bad(BillingDetails { payment_terms_days: Some(-1), ..Default::default() }), "payment-terms-invalid");
    }
}
