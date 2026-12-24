//! Quotes (plan quotes.md, ADR 64): what is offered to a customer
//! before there is an invoice. They share the line type, the tax cases
//! and the totals with invoices, but are documents of their own: a
//! number `AN-…`, versions, and a date they are valid until.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::invoice::{check_exemption_reasons, is_currency, price_lines, validate_lines, LineInput, PricedLine, TaxGroup, TAX_CASES};
use crate::party::{Seller, MAX_FIELD};
use crate::types::{is_valid_date, ValidationError};

/// What a quote's status can be (Q3). "Expired" is not one of them: it
/// is an open quote past its date, see [`Quote::is_expired`].
pub const QUOTE_STATUSES: &[&str] = &["draft", "open", "accepted", "declined", "replaced"];
/// What the list can be filtered by.
pub const QUOTE_FILTERS: &[&str] = &["draft", "open", "expired", "accepted", "declined", "replaced"];

pub const MAX_QUOTE_TEXT: usize = 4000;
/// Days a quote is valid when the settings say nothing (Q5).
pub const DEFAULT_QUOTE_VALID_DAYS: i64 = 30;
pub const MAX_QUOTE_VALID_DAYS: i64 = 365;

/// A quote, or one version of it.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct Quote {
    pub id: i64,
    /// `AN-2027-0004`, given on finalising (Q2). All versions share it;
    /// a new version's draft has it already.
    pub number: Option<String>,
    /// 1 for the first one.
    pub version: i64,
    /// The version this one takes the place of.
    pub replaces_id: Option<i64>,
    /// One of [`QUOTE_STATUSES`].
    pub status: String,
    /// What the quote is about; printed on it.
    pub title: String,
    /// The recipient: a tiny-crm company and/or contact (loose ids).
    pub crm_company_id: Option<i64>,
    pub crm_contact_id: Option<i64>,
    /// ISO 4217.
    pub currency: String,
    /// One of `TAX_CASES`.
    pub tax_case: String,
    /// `YYYY-MM-DD`. A draft may leave it open; finalising then sets it.
    pub valid_until: Option<String>,
    /// Free text before and after the lines.
    pub text_before: String,
    pub text_after: String,
    pub net_cents: i64,
    pub tax_cents: i64,
    /// The gross total.
    pub amount_cents: i64,
    /// JSON written on finalising: seller, recipient and totals as they
    /// were. Stays in tiny-orders.
    #[serde(skip)]
    pub snapshot: Option<String>,
    /// `YYYY-MM-DD`; `None` for drafts.
    pub finalised_on: Option<String>,
    pub created_by: String,
    pub created_at: String,
    /// The customer's answer: the day (`YYYY-MM-DD`), a note, and who
    /// recorded it (Q6). Empty while there is none.
    #[serde(default)]
    pub answered_on: Option<String>,
    #[serde(default)]
    pub answer_note: String,
    #[serde(default)]
    pub answered_by: String,
    /// The tiny-crm deal it belongs to (loose id).
    #[serde(default)]
    pub crm_deal_id: Option<i64>,
    /// The tiny-projects project made from it (loose id), shared by all
    /// versions.
    #[serde(default)]
    pub project_id: Option<i64>,
}

impl Quote {
    /// `AN-2027-0004`, `AN-2027-0004-2` for later versions, `#<id>` for
    /// a draft without a number.
    pub fn display_number(&self) -> String {
        match &self.number {
            Some(n) if self.version > 1 => format!("{n}-{}", self.version),
            Some(n) => n.clone(),
            None => format!("#{}", self.id),
        }
    }

    /// Open, and past the date it is valid until. The day itself counts.
    pub fn is_expired(&self, today: &str) -> bool {
        self.status == "open" && self.valid_until.as_deref().is_some_and(|d| d < today)
    }

    /// Drafts only: what a customer may have in hand is locked (Q4).
    pub fn validate_edit(&self) -> Result<(), ValidationError> {
        if self.status != "draft" {
            return Err(ValidationError::new("quote-locked").arg("number", self.display_number()));
        }
        Ok(())
    }

    /// A new version can follow an open or a declined quote.
    pub fn validate_new_version(&self) -> Result<(), ValidationError> {
        match self.status.as_str() {
            "open" | "declined" => Ok(()),
            _ => Err(ValidationError::new("quote-no-new-version").arg("number", self.display_number())),
        }
    }

    /// An open quote can go out until it expires, an accepted one again
    /// at any time. (A draft is finalised first.)
    pub fn validate_send(&self, today: &str) -> Result<(), ValidationError> {
        if self.is_expired(today) {
            return Err(ValidationError::new("quote-send-expired").arg("number", self.display_number()));
        }
        match self.status.as_str() {
            "open" | "accepted" => Ok(()),
            _ => Err(ValidationError::new("quote-send-status").arg("number", self.display_number())),
        }
    }

    /// Whether this answer fits (Q5, Q6): only on an open quote, on a
    /// day from its date until today. A yes after the validity needs
    /// `accept_expired`.
    pub fn check_answer(&self, input: &AnswerQuote, today: &str) -> Result<(), ValidationError> {
        input.validate()?;
        if self.status != "open" {
            return Err(ValidationError::new("quote-not-open").arg("number", self.display_number()));
        }
        let day = input.answered_on.as_deref().unwrap_or(today);
        if day > today || self.finalised_on.as_deref().is_some_and(|f| day < f) {
            return Err(ValidationError::new("quote-answer-date-range"));
        }
        let late = self.valid_until.as_deref().is_some_and(|until| day > until);
        if input.answer == "accepted" && late && !input.accept_expired {
            return Err(ValidationError::new("quote-accept-expired"));
        }
        Ok(())
    }

    /// Only a recorded answer can be taken back.
    pub fn validate_undo_answer(&self) -> Result<(), ValidationError> {
        match self.status.as_str() {
            "accepted" | "declined" => Ok(()),
            _ => Err(ValidationError::new("quote-not-answered").arg("number", self.display_number())),
        }
    }

    pub fn validate_project(&self) -> Result<(), ValidationError> {
        if self.status != "accepted" {
            return Err(ValidationError::new("quote-project-not-accepted").arg("number", self.display_number()));
        }
        Ok(())
    }

    pub fn validate_invoice(&self) -> Result<(), ValidationError> {
        if self.status != "accepted" {
            return Err(ValidationError::new("quote-not-accepted").arg("number", self.display_number()));
        }
        Ok(())
    }
}

/// A stored line: an invoice line without a source.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct QuoteLine {
    pub id: i64,
    pub quote_id: i64,
    pub position: i64,
    pub text: String,
    /// Thousandths: 1500 = 1.5.
    pub quantity_milli: i64,
    /// `h`, `pcs`, `day` or `flat`.
    pub unit: String,
    pub unit_price_cents: i64,
    /// EN 16931 category: S, Z, E, AE, K, G or O.
    pub tax_category: String,
    /// Hundredths of a percent: 1900 = 19 %.
    pub tax_rate_bp: i64,
    pub exemption_reason: String,
    pub net_cents: i64,
    pub service_type_id: Option<i64>,
    pub rate_id: Option<i64>,
}

impl From<&QuoteLine> for PricedLine {
    fn from(l: &QuoteLine) -> Self {
        PricedLine {
            position: l.position,
            text: l.text.clone(),
            quantity_milli: l.quantity_milli,
            unit: l.unit.clone(),
            unit_price_cents: l.unit_price_cents,
            tax_category: l.tax_category.clone(),
            tax_rate_bp: l.tax_rate_bp,
            exemption_reason: l.exemption_reason.clone(),
            source_kind: String::new(),
            source_ids: String::new(),
            net_cents: l.net_cents,
            service_type_id: l.service_type_id,
            rate_id: l.rate_id,
        }
    }
}

/// `POST /api/v1/quotes`: starts a draft. Texts and tax case come from
/// the settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreateQuote {
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub crm_contact_id: Option<i64>,
    #[serde(default)]
    pub title: String,
    /// ISO 4217; the org's currency when left out.
    #[serde(default)]
    pub currency: Option<String>,
    /// The tiny-crm deal it is for.
    #[serde(default)]
    pub crm_deal_id: Option<i64>,
}

/// A new draft with its content in one go (the MCP tool). What is left
/// out comes from the settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreateQuoteDraft {
    #[serde(flatten)]
    pub start: CreateQuote,
    /// `YYYY-MM-DD`; left out, finalising sets it from the settings.
    #[serde(default)]
    pub valid_until: Option<String>,
    #[serde(default)]
    pub text_before: Option<String>,
    #[serde(default)]
    pub text_after: Option<String>,
    #[serde(default)]
    pub lines: Vec<LineInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QuoteIdParam {
    pub quote_id: i64,
}

/// The hour budget of a project made from these lines, in minutes: the
/// sum of the lines in hours, `None` without any (Q9).
pub fn hour_budget<'a>(lines: impl IntoIterator<Item = &'a QuoteLine>) -> Option<i64> {
    let milli: i64 = lines.into_iter().filter(|l| l.unit == "h").map(|l| l.quantity_milli).sum();
    (milli > 0).then_some(milli * 60 / 1000)
}

/// A draft's whole content: `PUT /api/v1/quotes/{id}` replaces the
/// header and all lines. Only drafts can be changed.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct QuoteDraft {
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub crm_contact_id: Option<i64>,
    #[serde(default)]
    pub title: String,
    /// ISO 4217, e.g. `EUR`.
    pub currency: String,
    pub tax_case: String,
    /// `YYYY-MM-DD`; left out, finalising sets it from the settings.
    #[serde(default)]
    pub valid_until: Option<String>,
    #[serde(default)]
    pub text_before: String,
    #[serde(default)]
    pub text_after: String,
    /// A line's source is ignored: quotes have none.
    #[serde(default)]
    pub lines: Vec<LineInput>,
}

fn check_text(text: &str) -> Result<(), ValidationError> {
    if text.chars().count() > MAX_QUOTE_TEXT {
        return Err(ValidationError::new("quote-text-too-long").arg("max", MAX_QUOTE_TEXT.to_string()));
    }
    Ok(())
}

impl QuoteDraft {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.title.chars().count() > MAX_FIELD {
            return Err(ValidationError::new("field-too-long").arg("max", MAX_FIELD.to_string()));
        }
        if !is_currency(&self.currency) {
            return Err(ValidationError::new("currency-invalid"));
        }
        if !TAX_CASES.contains(&self.tax_case.as_str()) {
            return Err(ValidationError::new("tax-case-invalid").arg("allowed", TAX_CASES.join(", ")));
        }
        if self.valid_until.as_deref().is_some_and(|d| !is_valid_date(d)) {
            return Err(ValidationError::new("quote-valid-until-invalid"));
        }
        check_text(&self.text_before)?;
        check_text(&self.text_after)?;
        validate_lines(&self.lines)
    }

    /// The lines with their tax and net worked out, ready to store.
    pub fn priced_lines(&self) -> Vec<PricedLine> {
        price_lines(&self.tax_case, &self.lines)
    }
}

/// What a quote needs before it is finalised. Less than an invoice: no
/// service period, and nothing only the e-invoice asks for. The first
/// failure wins.
pub fn check_finalise(quote: &Quote, lines: &[QuoteLine], seller: &Seller, today: &str) -> Result<(), ValidationError> {
    if quote.crm_company_id.is_none() && quote.crm_contact_id.is_none() {
        return Err(ValidationError::new("quote-recipient-required"));
    }
    if lines.is_empty() {
        return Err(ValidationError::new("quote-lines-required"));
    }
    if quote.valid_until.as_deref().is_some_and(|d| d < today) {
        return Err(ValidationError::new("quote-valid-until-past"));
    }
    check_exemption_reasons(&quote.tax_case, lines.iter().map(|l| (l.position, l.tax_category.as_str(), l.exemption_reason.as_str())))?;
    if seller.name.trim().is_empty() {
        return Err(ValidationError::new("seller-name-missing"));
    }
    // Else the invoice made from it could not have the same total.
    if seller.small_business != (quote.tax_case == "small_business") {
        return Err(ValidationError::new(if seller.small_business { "seller-small-business" } else { "seller-not-small-business" }));
    }
    Ok(())
}

/// `POST /api/v1/quotes/{id}/send`: to the contact's address, else the
/// customer's invoice email, unless `to` is given.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SendQuote {
    #[serde(default)]
    pub to: Option<String>,
    /// Move the quote's deal to `proposal`, if it isn't that far (Q10).
    #[serde(default)]
    pub update_deal: bool,
}

/// One attempt to send a quote by email.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct QuoteSend {
    pub id: i64,
    pub quote_id: i64,
    pub sent_at: String,
    pub to_email: String,
    pub ok: bool,
    pub message_id: String,
    pub error: String,
    pub sent_by: String,
    /// With `update_deal`: whether tiny-crm took the new stage. Only in
    /// the answer to sending; left out when there was nothing to change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[sqlx(default)]
    pub deal_updated: Option<bool>,
}

/// What a customer can say to a quote.
pub const QUOTE_ANSWERS: &[&str] = &["accepted", "declined"];

/// `POST /api/v1/quotes/{id}/answer` (Q6).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AnswerQuote {
    /// `accepted` or `declined`.
    pub answer: String,
    /// The day of the answer (`YYYY-MM-DD`); today when left out.
    #[serde(default)]
    pub answered_on: Option<String>,
    /// How it came, e.g. "by phone".
    #[serde(default)]
    pub note: String,
    /// Accept although the quote was no longer valid that day (Q5).
    #[serde(default)]
    pub accept_expired: bool,
    /// On a yes, move the quote's deal to `won` (Q10).
    #[serde(default)]
    pub update_deal: bool,
}

impl AnswerQuote {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !QUOTE_ANSWERS.contains(&self.answer.as_str()) {
            return Err(ValidationError::new("status-invalid").arg("allowed", QUOTE_ANSWERS.join(", ")));
        }
        if self.answered_on.as_deref().is_some_and(|d| !is_valid_date(d)) {
            return Err(ValidationError::new("quote-answer-date-invalid"));
        }
        check_text(&self.note)
    }
}

/// What new quotes start with (part of the settings).
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
#[serde(default)]
pub struct QuoteDefaults {
    /// Days a quote is valid after finalising; 30 when not set.
    pub quote_valid_days: Option<i64>,
    pub quote_text_before: String,
    pub quote_text_after: String,
}

impl QuoteDefaults {
    pub fn normalized(mut self) -> Self {
        self.quote_text_before = self.quote_text_before.trim().to_string();
        self.quote_text_after = self.quote_text_after.trim().to_string();
        self
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.quote_valid_days.is_some_and(|d| !(1..=MAX_QUOTE_VALID_DAYS).contains(&d)) {
            return Err(ValidationError::new("quote-valid-days-invalid").arg("max", MAX_QUOTE_VALID_DAYS.to_string()));
        }
        check_text(&self.quote_text_before)?;
        check_text(&self.quote_text_after)
    }

    pub fn valid_days(&self) -> i64 {
        self.quote_valid_days.unwrap_or(DEFAULT_QUOTE_VALID_DAYS)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ListQuotesParams {
    /// Optional filter: draft, open, expired, accepted, declined or
    /// replaced. `open` leaves out the expired ones.
    #[serde(default)]
    pub status: Option<String>,
    /// Only quotes for this tiny-crm deal.
    #[serde(default)]
    pub crm_deal_id: Option<i64>,
}

impl ListQuotesParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        match &self.status {
            Some(s) if !QUOTE_FILTERS.contains(&s.as_str()) => {
                Err(ValidationError::new("status-invalid").arg("allowed", QUOTE_FILTERS.join(", ")))
            }
            _ => Ok(()),
        }
    }
}

/// A quote with what is resolved or computed when it is read.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QuoteView {
    #[serde(flatten)]
    pub quote: Quote,
    /// The number with its version, `#<id>` for a draft without one.
    pub display_number: String,
    /// Open, but past `valid_until`.
    pub expired: bool,
    /// The recipient's names: as finalised, for a draft from tiny-crm.
    /// `None` when unlinked or tiny-crm was unreachable.
    pub company_name: Option<String>,
    pub contact_name: Option<String>,
}

/// A quote with its lines, tax groups and all versions (the quote page).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QuoteDetail {
    #[serde(flatten)]
    pub quote: QuoteView,
    pub lines: Vec<QuoteLine>,
    pub groups: Vec<TaxGroup>,
    /// Every version with the same number, this one included, oldest first.
    pub versions: Vec<QuoteVersion>,
    /// Attempts to send it, oldest first.
    #[serde(default)]
    pub sends: Vec<QuoteSend>,
    /// Invoices made from it, oldest first; at most one is not cancelled.
    #[serde(default)]
    pub invoices: Vec<QuoteInvoice>,
    /// With `update_deal` in an answer: whether tiny-crm took the new
    /// stage. Left out when there was nothing to change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deal_updated: Option<bool>,
}

/// An invoice made from a quote.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct QuoteInvoice {
    pub id: i64,
    /// `None` for a draft.
    pub number: Option<String>,
    pub status: String,
}

/// One version in a quote's history.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct QuoteVersion {
    pub id: i64,
    pub version: i64,
    pub display_number: String,
    pub status: String,
    pub finalised_on: Option<String>,
    pub valid_until: Option<String>,
    pub amount_cents: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote() -> Quote {
        Quote {
            id: 7,
            number: None,
            version: 1,
            replaces_id: None,
            status: "draft".into(),
            title: String::new(),
            crm_company_id: Some(1),
            crm_contact_id: None,
            currency: "EUR".into(),
            tax_case: "standard".into(),
            valid_until: None,
            text_before: String::new(),
            text_after: String::new(),
            net_cents: 0,
            tax_cents: 0,
            amount_cents: 0,
            snapshot: None,
            finalised_on: None,
            created_by: String::new(),
            created_at: String::new(),
            answered_on: None,
            answer_note: String::new(),
            answered_by: String::new(),
            crm_deal_id: None,
            project_id: None,
        }
    }

    fn line(category: &str, reason: &str) -> QuoteLine {
        QuoteLine {
            id: 1,
            quote_id: 7,
            position: 1,
            text: "Work".into(),
            quantity_milli: 1000,
            unit: "h".into(),
            unit_price_cents: 100,
            tax_category: category.into(),
            tax_rate_bp: 0,
            exemption_reason: reason.into(),
            net_cents: 100,
            service_type_id: None,
            rate_id: None,
        }
    }

    #[test]
    fn versions_show_in_the_number() {
        let q = quote();
        assert_eq!(q.display_number(), "#7");
        let q = Quote { number: Some("AN-2027-0004".into()), ..q };
        assert_eq!(q.display_number(), "AN-2027-0004");
        assert_eq!(Quote { version: 2, ..q }.display_number(), "AN-2027-0004-2");
    }

    #[test]
    fn a_quote_expires_the_day_after() {
        let q = Quote { status: "open".into(), valid_until: Some("2027-01-31".into()), ..quote() };
        assert!(!q.is_expired("2027-01-31"));
        assert!(q.is_expired("2027-02-01"));
        assert!(!Quote { status: "accepted".into(), ..q }.is_expired("2027-02-01"), "only open quotes expire");
    }

    #[test]
    fn finalising_names_what_is_missing() {
        let seller = Seller { name: "Tiny GmbH".into(), ..Default::default() };
        let code = |q: Quote, l: &[QuoteLine], s: &Seller| check_finalise(&q, l, s, "2027-01-10").map_err(|e| e.code);
        let ok = [line("S", "")];
        assert_eq!(code(quote(), &ok, &seller), Ok(()));
        assert_eq!(code(Quote { crm_company_id: None, ..quote() }, &ok, &seller), Err("quote-recipient-required"));
        assert_eq!(code(quote(), &[], &seller), Err("quote-lines-required"));
        assert_eq!(code(Quote { valid_until: Some("2027-01-09".into()), ..quote() }, &ok, &seller), Err("quote-valid-until-past"));
        assert_eq!(code(Quote { valid_until: Some("2027-01-10".into()), ..quote() }, &ok, &seller), Ok(()));
        assert_eq!(code(quote(), &[line("E", " ")], &seller), Err("line-exemption-reason-required"));
        assert_eq!(code(quote(), &ok, &Seller::default()), Err("seller-name-missing"));
        assert_eq!(code(Quote { tax_case: "small_business".into(), ..quote() }, &ok, &seller), Err("seller-not-small-business"));
        assert_eq!(code(quote(), &ok, &Seller { small_business: true, ..seller.clone() }), Err("seller-small-business"));
    }

    #[test]
    fn a_project_gets_the_hours_as_budget() {
        let flat = QuoteLine { unit: "flat".into(), ..line("S", "") };
        assert_eq!(hour_budget(&[]), None);
        assert_eq!(hour_budget([&flat]), None);
        assert_eq!(hour_budget(&[line("S", ""), flat, QuoteLine { quantity_milli: 2500, ..line("S", "") }]), Some(210));
    }

    #[test]
    fn only_open_and_declined_quotes_get_a_new_version() {
        let can = |s: &str| Quote { status: s.into(), ..quote() }.validate_new_version().is_ok();
        assert_eq!(QUOTE_STATUSES.iter().filter(|s| can(s)).collect::<Vec<_>>(), [&"open", &"declined"]);
    }
}
