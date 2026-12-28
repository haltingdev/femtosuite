//! Receipts billed on to a customer (ADR 102): one line of an invoice per
//! receipt of tiny-books. The line is the only place that says so.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{is_currency, ValidationError, MAX_TEXT, MAX_UNIT_PRICE_CENTS};

/// The `source_kind` of a line that bills a receipt on; its only source
/// id is the receipt's.
pub const RECEIPT_SOURCE: &str = "receipt";

/// `POST /api/v1/receipt-lines`: a receipt becomes a line of an open
/// draft (`invoice_id`), or of a new one for a company or contact.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct BillReceipt {
    /// A tiny-books id (loose, ADR 5).
    pub receipt_id: i64,
    /// What the customer reads.
    pub text: String,
    /// Before the invoice's tax. Negative: a supplier's credit passed on.
    pub net_cents: i64,
    /// ISO 4217; an open draft must be in the same one.
    pub currency: String,
    #[serde(default)]
    pub invoice_id: Option<i64>,
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub crm_contact_id: Option<i64>,
}

impl BillReceipt {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.invoice_id.is_none() && self.crm_company_id.is_none() && self.crm_contact_id.is_none() {
            return Err(ValidationError::new("invoice-recipient-required"));
        }
        if self.receipt_id <= 0 || self.net_cents == 0 || self.net_cents.unsigned_abs() > MAX_UNIT_PRICE_CENTS as u64 {
            return Err(ValidationError::new("receipt-line-invalid"));
        }
        if self.text.trim().is_empty() || self.text.trim().chars().count() > MAX_TEXT {
            return Err(ValidationError::new("receipt-line-text").arg("max", MAX_TEXT.to_string()));
        }
        if !is_currency(&self.currency) {
            return Err(ValidationError::new("currency-invalid"));
        }
        Ok(())
    }
}

/// The invoice a receipt is billed on.
/// `GET /api/v1/receipt-lines/{receipt_id}` answers it, or `null`.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, JsonSchema, PartialEq)]
pub struct BilledReceipt {
    pub receipt_id: i64,
    pub invoice_id: i64,
    /// `None` for a draft.
    pub number: Option<String>,
    /// The invoice's status.
    pub status: String,
    /// The line's amount as it is now, in the invoice's currency.
    pub net_cents: i64,
    pub currency: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_needs_a_target_a_text_and_an_amount() {
        let ok = BillReceipt {
            receipt_id: 3,
            text: "Server".into(),
            net_cents: 1_000,
            currency: "EUR".into(),
            invoice_id: Some(1),
            ..Default::default()
        };
        assert!(ok.validate().is_ok());
        assert!(BillReceipt { net_cents: -1_000, ..ok.clone() }.validate().is_ok(), "a supplier's credit");
        for (bad, code) in [
            (BillReceipt { invoice_id: None, ..ok.clone() }, "invoice-recipient-required"),
            (BillReceipt { net_cents: 0, ..ok.clone() }, "receipt-line-invalid"),
            (BillReceipt { net_cents: i64::MIN, ..ok.clone() }, "receipt-line-invalid"),
            (BillReceipt { text: " ".into(), ..ok.clone() }, "receipt-line-text"),
            (BillReceipt { currency: "euro".into(), ..ok }, "currency-invalid"),
        ] {
            assert_eq!(bad.validate().unwrap_err().code, code);
        }
    }
}
