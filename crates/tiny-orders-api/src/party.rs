//! The parties of an invoice (ADR 40): the seller, from tiny-orders'
//! settings, and the buyer, from tiny-crm's billing details. Shared by
//! the issue checks, the snapshot and (step 3) the e-invoice.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::types::{is_plausible_email, ValidationError};

pub const MAX_FIELD: usize = 200;
pub const MAX_FOOTER: usize = 2000;
pub const MAX_PAYMENT_DAYS: i64 = 365;

/// The seller settings (one row; ADR 40). Empty strings are "not set".
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
#[serde(default)]
pub struct Seller {
    pub name: String,
    pub street: String,
    pub postcode: String,
    pub city: String,
    /// ISO 3166-1 alpha-2, e.g. `DE`.
    pub country: String,
    pub vat_id: String,
    pub tax_number: String,
    /// The seller's electronic address (BT-34).
    pub email: String,
    pub phone: String,
    pub account_holder: String,
    pub iban: String,
    pub bic: String,
    /// Days until an invoice is due, when the buyer has no terms.
    pub payment_terms_days: Option<i64>,
    pub footer: String,
    /// Kleinunternehmer (§ 19 UStG): no VAT on any invoice.
    pub small_business: bool,
    /// The tiny-crm mailbox invoices are sent from (ADR 43).
    pub send_mailbox_id: Option<i64>,
}

/// The buyer as an invoice names it (ADR 40).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct Party {
    pub name: String,
    /// The person the invoice is addressed to ("Attn."), if any.
    pub attention: String,
    pub street: String,
    pub postcode: String,
    pub city: String,
    pub country: String,
    pub vat_id: String,
    /// The buyer's electronic address (BT-49).
    pub email: String,
    /// BT-10: the Leitweg-ID for public-sector buyers, else any reference.
    pub buyer_reference: String,
    pub payment_terms_days: Option<i64>,
}

/// Two capital letters.
pub fn is_country_code(s: &str) -> bool {
    s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase())
}

/// A VAT ID's shape: country prefix, then 2 to 13 letters or digits.
pub fn is_vat_id(s: &str) -> bool {
    let s = s.replace(' ', "");
    s.len() >= 4
        && s.len() <= 15
        && s.as_bytes()[..2].iter().all(|b| b.is_ascii_uppercase())
        && s[2..].bytes().all(|b| b.is_ascii_alphanumeric())
}

/// An IBAN with valid mod-97 check digits (spaces allowed).
pub fn is_iban(s: &str) -> bool {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_uppercase();
    if s.len() < 15 || s.len() > 34 || !s.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    if !s.as_bytes()[..2].iter().all(|b| b.is_ascii_uppercase()) || !s.as_bytes()[2..4].iter().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let rearranged = format!("{}{}", &s[4..], &s[..4]);
    let mut rem: u32 = 0;
    for c in rearranged.chars() {
        let v = c.to_digit(36).expect("alphanumeric");
        for d in v.to_string().chars() {
            rem = (rem * 10 + d.to_digit(10).expect("digit")) % 97;
        }
    }
    rem == 1
}

/// A BIC: 8 or 11 letters and digits.
pub fn is_bic(s: &str) -> bool {
    (s.len() == 8 || s.len() == 11) && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

impl Seller {
    /// The seller as stored: trimmed, IBAN without spaces, codes in
    /// capitals.
    pub fn normalized(mut self) -> Self {
        for f in [
            &mut self.name,
            &mut self.street,
            &mut self.postcode,
            &mut self.city,
            &mut self.email,
            &mut self.phone,
            &mut self.account_holder,
            &mut self.tax_number,
        ] {
            *f = f.trim().to_string();
        }
        self.country = self.country.trim().to_uppercase();
        self.vat_id = self.vat_id.replace(' ', "").to_uppercase();
        self.iban = self.iban.split_whitespace().collect::<String>().to_uppercase();
        self.bic = self.bic.trim().to_uppercase();
        self.footer = self.footer.trim().to_string();
        self
    }

    /// Shape checks on save; completeness is checked on issue.
    pub fn validate(&self) -> Result<(), ValidationError> {
        let long = [&self.name, &self.street, &self.postcode, &self.city, &self.email, &self.phone, &self.account_holder, &self.tax_number];
        if long.iter().any(|f| f.chars().count() > MAX_FIELD) {
            return Err(ValidationError::new("field-too-long").arg("max", MAX_FIELD.to_string()));
        }
        if self.footer.chars().count() > MAX_FOOTER {
            return Err(ValidationError::new("footer-too-long").arg("max", MAX_FOOTER.to_string()));
        }
        if !self.country.is_empty() && !is_country_code(&self.country) {
            return Err(ValidationError::new("country-invalid"));
        }
        if !self.vat_id.is_empty() && !is_vat_id(&self.vat_id) {
            return Err(ValidationError::new("vat-id-invalid"));
        }
        if !self.email.is_empty() && !is_plausible_email(&self.email) {
            return Err(ValidationError::new("email-invalid").arg("value", self.email.as_str()));
        }
        if !self.iban.is_empty() && !is_iban(&self.iban) {
            return Err(ValidationError::new("iban-invalid"));
        }
        if !self.bic.is_empty() && !is_bic(&self.bic) {
            return Err(ValidationError::new("bic-invalid"));
        }
        if self.payment_terms_days.is_some_and(|d| !(0..=MAX_PAYMENT_DAYS).contains(&d)) {
            return Err(ValidationError::new("payment-terms-invalid").arg("max", MAX_PAYMENT_DAYS.to_string()));
        }
        Ok(())
    }
}

/// What an e-invoice needs of both parties (plan B15, ADR 40). The
/// first gap wins; each code names the part that is missing.
pub fn check_parties(seller: &Seller, buyer: &Party, tax_case: &str) -> Result<(), ValidationError> {
    let blank = |s: &str| s.trim().is_empty();
    if blank(&seller.name) {
        return Err(ValidationError::new("seller-name-missing"));
    }
    if blank(&seller.street) || blank(&seller.postcode) || blank(&seller.city) || !is_country_code(&seller.country) {
        return Err(ValidationError::new("seller-address-missing"));
    }
    if blank(&seller.vat_id) && blank(&seller.tax_number) {
        return Err(ValidationError::new("seller-tax-id-missing"));
    }
    if !is_plausible_email(&seller.email) {
        return Err(ValidationError::new("seller-email-missing"));
    }
    // XRechnung wants a seller contact with a phone number (BR-DE-6).
    if blank(&seller.phone) {
        return Err(ValidationError::new("seller-phone-missing"));
    }
    // Tax-free supplies abroad name the seller's VAT ID (BR-IC-2, BR-G-2).
    if matches!(tax_case, "intra_community" | "export") && !is_vat_id(&seller.vat_id) {
        return Err(ValidationError::new("seller-vat-id-missing"));
    }
    if !is_iban(&seller.iban) {
        return Err(ValidationError::new("seller-bank-missing"));
    }
    if seller.small_business != (tax_case == "small_business") {
        return Err(ValidationError::new(if seller.small_business { "seller-small-business" } else { "seller-not-small-business" }));
    }
    if blank(&buyer.name) || blank(&buyer.street) || blank(&buyer.postcode) || blank(&buyer.city) || !is_country_code(&buyer.country) {
        return Err(ValidationError::new("buyer-address-missing"));
    }
    if !is_plausible_email(&buyer.email) {
        return Err(ValidationError::new("buyer-email-missing"));
    }
    if matches!(tax_case, "reverse_charge" | "intra_community") && !is_vat_id(&buyer.vat_id) {
        return Err(ValidationError::new("buyer-vat-id-missing"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seller() -> Seller {
        Seller {
            name: "Tiny GmbH".into(),
            street: "Hauptstr. 1".into(),
            postcode: "10115".into(),
            city: "Berlin".into(),
            country: "DE".into(),
            vat_id: "DE123456789".into(),
            email: "billing@tiny.test".into(),
            phone: "+49 30 1234567".into(),
            iban: "DE89370400440532013000".into(),
            ..Default::default()
        }
    }

    fn buyer() -> Party {
        Party {
            name: "Acme SARL".into(),
            street: "1 rue de la Paix".into(),
            postcode: "75002".into(),
            city: "Paris".into(),
            country: "FR".into(),
            email: "ap@acme.test".into(),
            ..Default::default()
        }
    }

    #[test]
    fn ibans_are_checked_by_their_digits() {
        assert!(is_iban("DE89 3704 0044 0532 0130 00"));
        assert!(is_iban("GB82WEST12345698765432"));
        assert!(!is_iban("DE89370400440532013001"), "wrong check digits");
        assert!(!is_iban("DE89"));
        assert!(is_vat_id("DE123456789") && is_vat_id("FR 12 345678901") && !is_vat_id("123456789"));
        assert!(is_bic("COBADEFFXXX") && is_bic("COBADEFF") && !is_bic("COBADE"));
    }

    #[test]
    fn issuing_names_the_missing_part() {
        assert!(check_parties(&seller(), &buyer(), "standard").is_ok());
        let code = |s: Seller, b: Party, case: &str| check_parties(&s, &b, case).unwrap_err().code;
        assert_eq!(code(Seller { iban: String::new(), ..seller() }, buyer(), "standard"), "seller-bank-missing");
        assert_eq!(code(Seller { vat_id: String::new(), ..seller() }, buyer(), "standard"), "seller-tax-id-missing");
        assert!(
            check_parties(&Seller { vat_id: String::new(), tax_number: "12/345/67890".into(), ..seller() }, &buyer(), "standard").is_ok()
        );
        assert_eq!(code(seller(), Party { city: String::new(), ..buyer() }, "standard"), "buyer-address-missing");
        assert_eq!(code(seller(), Party { email: String::new(), ..buyer() }, "standard"), "buyer-email-missing");
        assert_eq!(code(seller(), buyer(), "intra_community"), "buyer-vat-id-missing");
        assert!(check_parties(&seller(), &Party { vat_id: "FR12345678901".into(), ..buyer() }, "intra_community").is_ok());
        assert_eq!(code(seller(), buyer(), "small_business"), "seller-not-small-business");
        assert_eq!(code(Seller { small_business: true, ..seller() }, buyer(), "standard"), "seller-small-business");
    }

    #[test]
    fn settings_are_normalized_and_shape_checked() {
        let s = Seller { iban: "de89 3704 0044 0532 0130 00".into(), country: " de".into(), vat_id: "de 123456789".into(), ..seller() }
            .normalized();
        assert_eq!((s.iban.as_str(), s.country.as_str(), s.vat_id.as_str()), ("DE89370400440532013000", "DE", "DE123456789"));
        assert!(s.validate().is_ok());
        assert_eq!(Seller { iban: "DE00123".into(), ..seller() }.validate().unwrap_err().code, "iban-invalid");
        assert_eq!(Seller { country: "Deutschland".into(), ..seller() }.validate().unwrap_err().code, "country-invalid");
        assert!(Seller::default().validate().is_ok(), "an empty seller can be saved");
    }
}
