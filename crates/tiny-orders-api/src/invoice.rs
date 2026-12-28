//! Invoices with line items, recipients and tax cases (ADR 39, plan
//! customer-billing.md step 1): the input shapes, the tax rule per
//! line and the exact arithmetic, shared by the server, the clients
//! and later the PDF and e-invoice.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::types::{is_valid_date, ValidationError};

/// Tax cases a draft can have (plan "Tax cases"). `legacy` marks
/// invoices issued before ADR 39 and can't be chosen.
pub const TAX_CASES: &[&str] =
    &["standard", "zero_rated", "exempt", "small_business", "reverse_charge", "intra_community", "export", "not_taxable"];
pub const TAX_CASE_LEGACY: &str = "legacy";

/// Line units and their UN/ECE Recommendation 20 codes (plan B15).
pub const UNITS: &[(&str, &str)] = &[("h", "HUR"), ("pcs", "H87"), ("day", "DAY"), ("flat", "LS")];

/// What a line under the `standard` case can pick.
pub const LINE_TAXES: &[&str] = &["19", "7", "zero", "exempt"];

/// Source kinds of a line: where it came from, so it can be traced and
/// (for hours and receipts) given back.
pub const SOURCE_KINDS: &[&str] = &["", "order_line", "time_entries", crate::RECEIPT_SOURCE];

pub const MAX_LINES: usize = 200;
pub const MAX_TEXT: usize = 500;
pub const MAX_NOTE: usize = 2000;
/// A million units, in thousandths.
pub const MAX_QUANTITY_MILLI: i64 = 1_000_000_000;
/// Ten billion cents (a hundred million in the currency), either sign.
pub const MAX_UNIT_PRICE_CENTS: i64 = 10_000_000_000;

pub fn unit_code(unit: &str) -> &'static str {
    UNITS.iter().find(|(u, _)| *u == unit).map(|(_, c)| *c).unwrap_or("C62")
}

/// The EN 16931 tax category and the rate (hundredths of a percent) of
/// a line: under `standard` the line's own choice, under every other
/// case the case's category at 0 % (ADR 39).
pub fn line_tax(tax_case: &str, tax: &str) -> (&'static str, i64) {
    match tax_case {
        "standard" => match tax {
            "7" => ("S", 700),
            "zero" => ("Z", 0),
            "exempt" => ("E", 0),
            _ => ("S", 1900),
        },
        "zero_rated" => ("Z", 0),
        "exempt" | "small_business" => ("E", 0),
        "reverse_charge" => ("AE", 0),
        "intra_community" => ("K", 0),
        "export" => ("G", 0),
        _ => ("O", 0),
    }
}

/// The `tax` choice that gives a stored category and rate back (for
/// editing a draft).
pub fn line_tax_key(category: &str, rate_bp: i64) -> &'static str {
    match (category, rate_bp) {
        ("S", 700) => "7",
        ("Z", _) => "zero",
        ("E", _) => "exempt",
        _ => "19",
    }
}

/// `a / b`, rounded half away from zero (b > 0).
fn div_round(a: i128, b: i128) -> i64 {
    let q = (a.abs() + b / 2) / b;
    (if a < 0 { -q } else { q }) as i64
}

/// A line's net in cents: quantity (thousandths) × unit price, rounded
/// half away from zero to whole cents.
pub fn line_net(quantity_milli: i64, unit_price_cents: i64) -> i64 {
    div_round(quantity_milli as i128 * unit_price_cents as i128, 1000)
}

/// Tax of a net amount at `rate_bp`, rounded once.
pub fn tax_of(net_cents: i64, rate_bp: i64) -> i64 {
    div_round(net_cents as i128 * rate_bp as i128, 10_000)
}

/// One tax group: the lines of one category and rate.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct TaxGroup {
    pub category: String,
    pub rate_bp: i64,
    pub net_cents: i64,
    pub tax_cents: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Totals {
    pub net_cents: i64,
    pub tax_cents: i64,
    pub gross_cents: i64,
    pub groups: Vec<TaxGroup>,
}

/// Totals from lines given as (category, rate, net): nets summed per
/// group, tax per group rounded once, groups in a stable order
/// (highest rate first, then category).
pub fn totals<'a>(lines: impl IntoIterator<Item = (&'a str, i64, i64)>) -> Totals {
    let mut groups: Vec<TaxGroup> = Vec::new();
    for (category, rate_bp, net) in lines {
        match groups.iter_mut().find(|g| g.category == category && g.rate_bp == rate_bp) {
            Some(g) => g.net_cents += net,
            None => groups.push(TaxGroup { category: category.to_string(), rate_bp, net_cents: net, tax_cents: 0 }),
        }
    }
    for g in &mut groups {
        g.tax_cents = tax_of(g.net_cents, g.rate_bp);
    }
    groups.sort_by(|a, b| b.rate_bp.cmp(&a.rate_bp).then(a.category.cmp(&b.category)));
    Totals::of(groups)
}

impl Totals {
    fn of(groups: Vec<TaxGroup>) -> Totals {
        let net_cents = groups.iter().map(|g| g.net_cents).sum();
        let tax_cents = groups.iter().map(|g| g.tax_cents).sum();
        Totals { net_cents, tax_cents, gross_cents: net_cents + tax_cents, groups }
    }
}

/// The totals of a stored invoice's lines.
pub fn invoice_totals(lines: &[InvoiceLine]) -> Totals {
    totals(lines.iter().map(|l| (l.tax_category.as_str(), l.tax_rate_bp, l.net_cents)))
}

/// The totals of a credit note's lines, given the tax groups of the
/// credit notes issued before it for the same invoice (ADR 69).
///
/// Its tax is the tax on everything credited so far, itself included,
/// less the tax credited already. Rounding each credit note by itself
/// would let several of them add up to a cent more or less than the
/// invoice; this way the one that takes the rest takes exactly the rest.
/// It differs from the plainly rounded tax by at most a cent.
pub fn credit_totals(credited: &[TaxGroup], lines: &[InvoiceLine]) -> Totals {
    let mut groups = invoice_totals(lines).groups;
    for g in &mut groups {
        let before = credited.iter().filter(|c| c.category == g.category && c.rate_bp == g.rate_bp);
        let (net, tax) = before.fold((0, 0), |(n, t), c| (n + c.net_cents, t + c.tax_cents));
        g.tax_cents = tax_of(net + g.net_cents, g.rate_bp) - tax;
    }
    Totals::of(groups)
}

/// A stored line.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct InvoiceLine {
    pub id: i64,
    pub invoice_id: i64,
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
    /// `order_line`, `time_entries`, `receipt` or empty.
    pub source_kind: String,
    /// Comma-separated ids of the source.
    pub source_ids: String,
    pub net_cents: i64,
    /// The service type (B8, B24), and the rate its price came from.
    #[serde(default)]
    pub service_type_id: Option<i64>,
    #[serde(default)]
    pub rate_id: Option<i64>,
}

/// A line as a draft sends it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct LineInput {
    pub text: String,
    /// Thousandths: 1500 = 1.5.
    pub quantity_milli: i64,
    #[serde(default = "default_unit")]
    pub unit: String,
    pub unit_price_cents: i64,
    /// Under `standard`: `19`, `7`, `zero` or `exempt`. Ignored under
    /// every other tax case.
    #[serde(default = "default_tax")]
    pub tax: String,
    /// Required for exempt lines (the paragraph and why).
    #[serde(default)]
    pub exemption_reason: String,
    #[serde(default)]
    pub source_kind: String,
    #[serde(default)]
    pub source_ids: Vec<i64>,
    /// The service type (B24). The server sets `rate_id` when the price
    /// is the rate's; what a client sends there is ignored.
    #[serde(default)]
    pub service_type_id: Option<i64>,
    #[serde(default)]
    pub rate_id: Option<i64>,
}

fn default_unit() -> String {
    "pcs".to_string()
}

fn default_tax() -> String {
    "19".to_string()
}

impl LineInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let text = self.text.trim();
        if text.is_empty() {
            return Err(ValidationError::new("line-text-required"));
        }
        if text.chars().count() > MAX_TEXT {
            return Err(ValidationError::new("line-text-too-long").arg("max", MAX_TEXT.to_string()));
        }
        if self.quantity_milli <= 0 || self.quantity_milli > MAX_QUANTITY_MILLI {
            return Err(ValidationError::new("line-quantity-invalid"));
        }
        if !UNITS.iter().any(|(u, _)| *u == self.unit) {
            return Err(ValidationError::new("line-unit-invalid"));
        }
        if self.unit_price_cents.abs() > MAX_UNIT_PRICE_CENTS {
            return Err(ValidationError::new("line-price-invalid"));
        }
        if !LINE_TAXES.contains(&self.tax.as_str()) {
            return Err(ValidationError::new("line-tax-invalid"));
        }
        let one_receipt = self.source_kind != crate::RECEIPT_SOURCE || self.source_ids.len() == 1;
        if !SOURCE_KINDS.contains(&self.source_kind.as_str()) || !one_receipt {
            return Err(ValidationError::new("line-source-invalid"));
        }
        Ok(())
    }
}

/// A draft's whole content: `PUT /api/v1/invoices/{id}` replaces the
/// header and all lines (ADR 39). Only drafts can be changed.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct InvoiceDraft {
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub crm_contact_id: Option<i64>,
    /// ISO 4217, e.g. `EUR`.
    pub currency: String,
    pub tax_case: String,
    /// `YYYY-MM-DD`, both or neither until issue.
    #[serde(default)]
    pub service_from: Option<String>,
    #[serde(default)]
    pub service_to: Option<String>,
    /// `YYYY-MM-DD`.
    pub due_date: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub lines: Vec<LineInput>,
}

pub fn is_currency(c: &str) -> bool {
    c.len() == 3 && c.chars().all(|ch| ch.is_ascii_uppercase())
}

impl InvoiceDraft {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !is_currency(&self.currency) {
            return Err(ValidationError::new("currency-invalid"));
        }
        if !TAX_CASES.contains(&self.tax_case.as_str()) {
            return Err(ValidationError::new("tax-case-invalid").arg("allowed", TAX_CASES.join(", ")));
        }
        for d in [&self.service_from, &self.service_to].into_iter().flatten() {
            if !is_valid_date(d) {
                return Err(ValidationError::new("service-period-invalid"));
            }
        }
        if let (Some(from), Some(to)) = (&self.service_from, &self.service_to) {
            if from > to {
                return Err(ValidationError::new("service-period-invalid"));
            }
        }
        if !is_valid_date(&self.due_date) {
            return Err(ValidationError::new("due-date-invalid"));
        }
        if self.note.chars().count() > MAX_NOTE {
            return Err(ValidationError::new("note-too-long").arg("max", MAX_NOTE.to_string()));
        }
        validate_lines(&self.lines)
    }

    /// The lines with their tax and net worked out, ready to store.
    pub fn priced_lines(&self) -> Vec<PricedLine> {
        price_lines(&self.tax_case, &self.lines)
    }
}

/// The checks every draft's lines go through, an invoice's and a
/// quote's.
pub(crate) fn validate_lines(lines: &[LineInput]) -> Result<(), ValidationError> {
    if lines.len() > MAX_LINES {
        return Err(ValidationError::new("lines-too-many").arg("max", MAX_LINES.to_string()));
    }
    for (i, l) in lines.iter().enumerate() {
        l.validate().map_err(|e| e.arg("line", (i + 1).to_string()))?;
    }
    Ok(())
}

/// Lines with their tax under `tax_case` and their net worked out.
pub fn price_lines(tax_case: &str, lines: &[LineInput]) -> Vec<PricedLine> {
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (category, rate_bp) = line_tax(tax_case, &l.tax);
            PricedLine {
                position: i as i64 + 1,
                text: l.text.trim().to_string(),
                quantity_milli: l.quantity_milli,
                unit: l.unit.clone(),
                unit_price_cents: l.unit_price_cents,
                tax_category: category.to_string(),
                tax_rate_bp: rate_bp,
                exemption_reason: if category == "E" { l.exemption_reason.trim().to_string() } else { String::new() },
                source_kind: l.source_kind.clone(),
                source_ids: l.source_ids.iter().map(i64::to_string).collect::<Vec<_>>().join(","),
                net_cents: line_net(l.quantity_milli, l.unit_price_cents),
                service_type_id: l.service_type_id,
                rate_id: l.rate_id,
            }
        })
        .collect()
}

/// Totals of priced lines.
pub fn line_totals(lines: &[PricedLine]) -> Totals {
    totals(lines.iter().map(|l| (l.tax_category.as_str(), l.tax_rate_bp, l.net_cents)))
}

/// A line with its tax and net, as stored (without ids).
#[derive(Debug, Clone, PartialEq)]
pub struct PricedLine {
    pub position: i64,
    pub text: String,
    pub quantity_milli: i64,
    pub unit: String,
    pub unit_price_cents: i64,
    pub tax_category: String,
    pub tax_rate_bp: i64,
    pub exemption_reason: String,
    pub source_kind: String,
    pub source_ids: String,
    pub net_cents: i64,
    pub service_type_id: Option<i64>,
    pub rate_id: Option<i64>,
}

impl PricedLine {
    /// The line as a draft would send it.
    pub fn to_input(&self) -> LineInput {
        LineInput {
            text: self.text.clone(),
            quantity_milli: self.quantity_milli,
            unit: self.unit.clone(),
            unit_price_cents: self.unit_price_cents,
            tax: line_tax_key(&self.tax_category, self.tax_rate_bp).to_string(),
            exemption_reason: self.exemption_reason.clone(),
            source_kind: self.source_kind.clone(),
            source_ids: self.source_ids.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
            service_type_id: self.service_type_id,
            rate_id: self.rate_id,
        }
    }
}

impl From<&InvoiceLine> for PricedLine {
    fn from(l: &InvoiceLine) -> Self {
        PricedLine {
            position: l.position,
            text: l.text.clone(),
            quantity_milli: l.quantity_milli,
            unit: l.unit.clone(),
            unit_price_cents: l.unit_price_cents,
            tax_category: l.tax_category.clone(),
            tax_rate_bp: l.tax_rate_bp,
            exemption_reason: l.exemption_reason.clone(),
            source_kind: l.source_kind.clone(),
            source_ids: l.source_ids.clone(),
            net_cents: l.net_cents,
            service_type_id: l.service_type_id,
            rate_id: l.rate_id,
        }
    }
}

/// Exempt lines need their reason; a small business has one reason for
/// all of them.
pub(crate) fn check_exemption_reasons<'a>(
    tax_case: &str,
    lines: impl IntoIterator<Item = (i64, &'a str, &'a str)>,
) -> Result<(), ValidationError> {
    if tax_case == "small_business" {
        return Ok(());
    }
    match lines.into_iter().find(|(_, category, reason)| *category == "E" && reason.trim().is_empty()) {
        Some((position, ..)) => Err(ValidationError::new("line-exemption-reason-required").arg("line", position.to_string())),
        None => Ok(()),
    }
}

/// The checks before a draft is issued (ADR 39; step 2 adds the tax and
/// e-invoice fields of plan B15). The first failure wins.
pub fn check_issue(invoice: &crate::types::Invoice, lines: &[InvoiceLine]) -> Result<(), ValidationError> {
    if invoice.crm_company_id.is_none() && invoice.crm_contact_id.is_none() {
        return Err(ValidationError::new("invoice-recipient-required"));
    }
    if lines.is_empty() {
        return Err(ValidationError::new("invoice-lines-required"));
    }
    match (&invoice.service_from, &invoice.service_to) {
        (Some(from), Some(to)) if is_valid_date(from) && is_valid_date(to) && from <= to => {}
        _ => return Err(ValidationError::new("invoice-service-period-required")),
    }
    if !is_valid_date(&invoice.due_date) {
        return Err(ValidationError::new("due-date-invalid"));
    }
    check_exemption_reasons(&invoice.tax_case, lines.iter().map(|l| (l.position, l.tax_category.as_str(), l.exemption_reason.as_str())))
}

/// `PUT /api/v1/invoices/{id}/status`: `paid` or `cancelled` after
/// issue, along ADR 26's one-way rules (`sent` goes through issue).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StatusChange {
    pub status: String,
}

/// `POST /api/v1/invoices/{id}/send` (ADR 43). Both optional: the
/// buyer's invoice email from the snapshot, and the XML attached
/// besides the PDF when the buyer has a buyer reference (Leitweg-ID).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SendInvoice {
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub include_xml: Option<bool>,
}

/// One send attempt of an invoice.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq)]
pub struct InvoiceSend {
    pub id: i64,
    pub invoice_id: i64,
    pub sent_at: String,
    pub to_email: String,
    pub with_xml: bool,
    pub ok: bool,
    pub message_id: String,
    pub error: String,
    pub sent_by: String,
    /// 0 for the invoice itself; 1–3 for a reminder level (R1).
    #[serde(default)]
    pub reminder_level: i64,
}

// ---- Payment reminders (plan reminders-recurring.md, R1, R2) ----

/// The highest reminder level: payment reminder, 1st and 2nd dunning
/// notice.
pub const REMINDER_LEVELS: i64 = 3;

/// Days a reminder gives to pay, counted from the day it is sent (R2).
pub const REMINDER_DAYS: i32 = 7;

/// An issued invoice past its due date with an open amount.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OverdueInvoice {
    pub invoice: crate::types::InvoiceWithOrder,
    pub open_cents: i64,
    pub days_overdue: i64,
    /// The highest level sent successfully, 0 if none.
    pub last_level: i64,
    /// When that level was sent.
    #[serde(default)]
    pub last_reminded_at: Option<String>,
    /// The level a reminder would have now; `None` when all are sent.
    #[serde(default)]
    pub next_level: Option<i64>,
}

/// `POST /api/v1/invoices/{id}/remind`: sends the next level, to the
/// buyer's invoice email unless `to` is given.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SendReminder {
    #[serde(default)]
    pub to: Option<String>,
    /// The level the caller means to send (`next_level` as they saw
    /// it). When it is no longer the next one, nothing is sent: a
    /// request sent twice doesn't send the level after.
    #[serde(default)]
    pub expected_level: Option<i64>,
}

/// The level after `last_level`, or `None` when every level is sent.
pub fn next_reminder_level(last_level: i64) -> Option<i64> {
    (last_level < REMINDER_LEVELS).then_some(last_level.max(0) + 1)
}

/// An invoice with its lines and tax groups (the invoice page, MCP).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InvoiceDetail {
    #[serde(flatten)]
    pub invoice: crate::types::InvoiceWithOrder,
    pub note: String,
    pub lines: Vec<InvoiceLine>,
    pub groups: Vec<TaxGroup>,
    /// Send attempts, oldest first (ADR 43).
    #[serde(default)]
    pub sends: Vec<InvoiceSend>,
    /// An issued invoice's balance (plan B12); `None` for drafts and
    /// credit notes.
    #[serde(default)]
    pub balance: Option<Balance>,
    /// Payments and refunds, oldest first.
    #[serde(default)]
    pub payments: Vec<Payment>,
    /// The invoice's credit notes, drafts included.
    #[serde(default)]
    pub credit_notes: Vec<crate::types::InvoiceWithOrder>,
}

// ---- Credit notes and payments (plan B11, B12, B18–B21) ----

/// What is settled of an issued invoice, in its currency.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Balance {
    /// Issued credit notes, gross.
    pub credited_cents: i64,
    /// Payments less refunds.
    pub paid_cents: i64,
    /// Gross less both; negative when money is owed back (B21).
    pub open_cents: i64,
}

impl Balance {
    pub fn new(gross_cents: i64, credited_cents: i64, paid_cents: i64) -> Self {
        Balance { credited_cents, paid_cents, open_cents: gross_cents - credited_cents - paid_cents }
    }

    /// The status an issued invoice has with this balance (B19):
    /// fully credited is `cancelled` (a refund may still be owed),
    /// nothing left open is `paid`, else `sent`.
    pub fn status(&self, gross_cents: i64) -> &'static str {
        if self.credited_cents > 0 && self.credited_cents >= gross_cents {
            "cancelled"
        } else if self.open_cents <= 0 {
            "paid"
        } else {
            "sent"
        }
    }
}

/// A payment received, or (negative) a refund paid out (B21).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Payment {
    pub id: i64,
    pub invoice_id: i64,
    /// `YYYY-MM-DD`.
    pub paid_on: String,
    pub amount_cents: i64,
    pub note: String,
    pub created_by: String,
    pub created_at: String,
}

/// `POST /api/v1/invoices/{id}/payments`. A negative amount is a
/// refund.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct RecordPayment {
    /// `YYYY-MM-DD`.
    pub paid_on: String,
    pub amount_cents: i64,
    #[serde(default)]
    pub note: String,
}

impl RecordPayment {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !is_valid_date(&self.paid_on) {
            return Err(ValidationError::new("payment-date-invalid"));
        }
        if self.amount_cents == 0 || self.amount_cents.abs() > MAX_UNIT_PRICE_CENTS {
            return Err(ValidationError::new("payment-amount-invalid"));
        }
        if self.note.chars().count() > MAX_TEXT {
            return Err(ValidationError::new("payment-note-too-long").arg("max", MAX_TEXT.to_string()));
        }
        Ok(())
    }
}

/// Whether a payment fits (B12, B21): only on issued invoices, and a
/// refund only up to what is owed back.
pub fn check_payment(invoice: &crate::types::Invoice, balance: &Balance, amount_cents: i64) -> Result<(), ValidationError> {
    if invoice.is_credit_note() {
        return Err(ValidationError::new("payment-on-credit-note"));
    }
    if invoice.status == "draft" {
        return Err(ValidationError::new("payment-not-issued"));
    }
    if amount_cents < 0 && -amount_cents > -balance.open_cents.min(0) {
        return Err(ValidationError::new("payment-refund-too-high"));
    }
    Ok(())
}

/// `POST /api/v1/invoices/{id}/credit-notes` (B18). `full: true`
/// issues a credit note for the whole invoice at once; otherwise a
/// draft starts as a copy of the invoice's lines, to lower.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreateCreditNote {
    #[serde(default)]
    pub full: bool,
}

/// Whether an invoice can get a credit note (B11, B18): issued, not a
/// credit note itself, not fully credited; a full one only while
/// nothing was credited yet.
pub fn check_can_credit(invoice: &crate::types::Invoice, balance: &Balance, full: bool) -> Result<(), ValidationError> {
    if invoice.is_credit_note() {
        return Err(ValidationError::new("credit-of-credit-note"));
    }
    if invoice.status == "draft" {
        return Err(ValidationError::new("credit-not-issued"));
    }
    if invoice.tax_case == TAX_CASE_LEGACY {
        return Err(ValidationError::new("credit-legacy"));
    }
    if balance.credited_cents >= invoice.amount_cents {
        return Err(ValidationError::new("credit-fully-credited"));
    }
    if full && balance.credited_cents > 0 {
        return Err(ValidationError::new("credit-full-after-partial"));
    }
    Ok(())
}

/// Net per (category, rate) of some lines.
fn group_nets(lines: &[InvoiceLine]) -> Vec<((String, i64), i64)> {
    let mut out: Vec<((String, i64), i64)> = Vec::new();
    for l in lines {
        let key = (l.tax_category.clone(), l.tax_rate_bp);
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some((_, n)) => *n += l.net_cents,
            None => out.push((key, l.net_cents)),
        }
    }
    out
}

/// Whether a credit note's lines fit what is left of its invoice
/// (B18): it takes back something, and per tax category and rate no
/// more than the invoice had less what earlier credit notes took. A
/// rate the invoice didn't have can't appear.
pub fn check_credit(
    invoice_lines: &[InvoiceLine],
    credited_lines: &[InvoiceLine],
    credit_lines: &[InvoiceLine],
) -> Result<(), ValidationError> {
    let had = group_nets(invoice_lines);
    let taken = group_nets(credited_lines);
    let mut total = 0;
    for (key, net) in group_nets(credit_lines) {
        let left = had.iter().find(|(k, _)| *k == key).map(|(_, n)| *n).unwrap_or(0)
            - taken.iter().find(|(k, _)| *k == key).map(|(_, n)| *n).unwrap_or(0);
        if net > left {
            return Err(ValidationError::new("credit-exceeds-invoice"));
        }
        total += net;
    }
    if total <= 0 {
        return Err(ValidationError::new("credit-amount-invalid"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_is_half_away_from_zero() {
        assert_eq!(line_net(1500, 333), 500, "1.5 × 3.33 = 4.995 → 5.00");
        assert_eq!(line_net(1500, -333), -500);
        assert_eq!(line_net(2250, 9500), 21375, "2.25 h × 95.00");
        assert_eq!(line_net(333, 1), 0, "0.333 × 0.01 = 0.00333 → 0");
        assert_eq!(tax_of(1050, 1900), 200, "19 % of 10.50 = 1.995 → 2.00");
        assert_eq!(tax_of(-1050, 1900), -200);
    }

    #[test]
    fn totals_round_tax_once_per_group() {
        // Two lines of 0.02 at 19 %: per line the tax would be 0.0038 →
        // 0.00 each; once for the group it is 0.04 × 19 % = 0.0076 → 0.01.
        let t = totals([("S", 1900, 2), ("S", 1900, 2), ("S", 700, 1000), ("Z", 0, 500)]);
        assert_eq!(t.groups.len(), 3);
        assert_eq!(t.groups[0], TaxGroup { category: "S".into(), rate_bp: 1900, net_cents: 4, tax_cents: 1 });
        assert_eq!(t.groups[1], TaxGroup { category: "S".into(), rate_bp: 700, net_cents: 1000, tax_cents: 70 });
        assert_eq!((t.net_cents, t.tax_cents, t.gross_cents), (1504, 71, 1575));
    }

    #[test]
    fn tax_cases_fix_or_free_the_line_tax() {
        assert_eq!(line_tax("standard", "7"), ("S", 700));
        assert_eq!(line_tax("standard", "exempt"), ("E", 0));
        assert_eq!(line_tax("reverse_charge", "19"), ("AE", 0), "the case wins");
        assert_eq!(line_tax("intra_community", "7"), ("K", 0));
        assert_eq!(line_tax("small_business", "19"), ("E", 0));
        assert_eq!(line_tax("not_taxable", "19"), ("O", 0));
        for (c, r) in [("S", 1900), ("S", 700), ("Z", 0), ("E", 0)] {
            assert_eq!(line_tax("standard", line_tax_key(c, r)), (c, r));
        }
    }

    fn draft() -> InvoiceDraft {
        InvoiceDraft {
            crm_company_id: Some(1),
            crm_contact_id: None,
            currency: "EUR".into(),
            tax_case: "standard".into(),
            service_from: Some("2026-11-01".into()),
            service_to: Some("2026-11-30".into()),
            due_date: "2026-12-31".into(),
            note: String::new(),
            lines: vec![LineInput {
                text: "Consulting".into(),
                quantity_milli: 2500,
                unit: "h".into(),
                unit_price_cents: 9500,
                tax: "19".into(),
                exemption_reason: String::new(),
                source_kind: String::new(),
                source_ids: vec![],
                service_type_id: None,
                rate_id: None,
            }],
        }
    }

    #[test]
    fn drafts_validate_their_fields() {
        assert!(draft().validate().is_ok());
        let mut d = draft();
        d.currency = "eur".into();
        assert_eq!(d.validate().unwrap_err().code, "currency-invalid");
        let mut d = draft();
        d.tax_case = "legacy".into();
        assert_eq!(d.validate().unwrap_err().code, "tax-case-invalid", "legacy can't be chosen");
        let mut d = draft();
        d.service_from = Some("2026-12-01".into());
        assert_eq!(d.validate().unwrap_err().code, "service-period-invalid");
        let mut d = draft();
        d.lines[0].quantity_milli = 0;
        let e = d.validate().unwrap_err();
        assert_eq!((e.code, e.args.last().map(|a| a.1.as_str())), ("line-quantity-invalid", Some("1")));
        let mut d = draft();
        d.lines[0].unit = "kg".into();
        assert_eq!(d.validate().unwrap_err().code, "line-unit-invalid");
        let p = draft().priced_lines();
        assert_eq!((p[0].tax_category.as_str(), p[0].tax_rate_bp, p[0].net_cents), ("S", 1900, 23750));
    }

    fn line(category: &str, rate_bp: i64, net: i64) -> InvoiceLine {
        InvoiceLine {
            id: 0,
            invoice_id: 0,
            position: 1,
            text: "x".into(),
            quantity_milli: 1000,
            unit: "flat".into(),
            unit_price_cents: net,
            tax_category: category.into(),
            tax_rate_bp: rate_bp,
            exemption_reason: String::new(),
            source_kind: String::new(),
            source_ids: String::new(),
            net_cents: net,
            service_type_id: None,
            rate_id: None,
        }
    }

    #[test]
    fn credit_notes_take_back_at_most_what_is_left_per_rate() {
        let invoice = [line("S", 1900, 10_000), line("S", 700, 2_000)];
        // Part of the 19 % group, then the rest of it.
        assert!(check_credit(&invoice, &[], &[line("S", 1900, 4_000)]).is_ok());
        let taken = [line("S", 1900, 4_000)];
        assert!(check_credit(&invoice, &taken, &[line("S", 1900, 6_000)]).is_ok());
        assert_eq!(check_credit(&invoice, &taken, &[line("S", 1900, 6_001)]).unwrap_err().code, "credit-exceeds-invoice");
        // Not moved to another rate, not at a rate the invoice lacks.
        assert_eq!(check_credit(&invoice, &[], &[line("S", 700, 3_000)]).unwrap_err().code, "credit-exceeds-invoice");
        assert_eq!(check_credit(&invoice, &[], &[line("Z", 0, 1)]).unwrap_err().code, "credit-exceeds-invoice");
        // A discount line inside a group is fine; nothing at all is not.
        assert!(check_credit(&invoice, &[], &[line("S", 1900, 5_000), line("S", 1900, -1_000)]).is_ok());
        assert_eq!(check_credit(&invoice, &[], &[line("S", 1900, 0)]).unwrap_err().code, "credit-amount-invalid");
    }

    #[test]
    fn partial_credits_add_up_to_the_invoice() {
        // 10.50 at 19 %: 2.00 tax. Three credits of 3.50 would each
        // round 0.665 up to 0.67 and take back 2.01.
        let invoice = [line("S", 1900, 1_050), line("S", 700, 333)];
        let gross = invoice_totals(&invoice).gross_cents;
        for parts in [vec![350, 350, 350], vec![1, 1_049], vec![1_050], vec![7; 150]] {
            let mut credited = Vec::new();
            let mut sum = 0;
            for (i, net) in parts.iter().enumerate() {
                let mut lines = vec![line("S", 1900, *net)];
                if i == 0 {
                    lines.push(line("S", 700, 333));
                }
                let t = credit_totals(&credited, &lines);
                assert!((t.tax_cents - invoice_totals(&lines).tax_cents).abs() <= 1, "{parts:?}");
                sum += t.gross_cents;
                credited.extend(t.groups);
            }
            assert_eq!(sum, gross, "{parts:?}");
        }
    }

    #[test]
    fn the_status_follows_the_balance() {
        let gross = 11_900;
        assert_eq!(Balance::new(gross, 0, 0).status(gross), "sent");
        assert_eq!(Balance::new(gross, 0, 5_000).status(gross), "sent");
        assert_eq!(Balance::new(gross, 0, 11_900).status(gross), "paid");
        assert_eq!(Balance::new(gross, 1_900, 10_000).status(gross), "paid");
        // Fully credited after payment: cancelled, and 11 900 owed back.
        let b = Balance::new(gross, 11_900, 11_900);
        assert_eq!((b.status(gross), b.open_cents), ("cancelled", -11_900));
        assert_eq!(Balance::new(0, 0, 0).status(0), "paid", "nothing to pay is not cancelled");
    }

    #[test]
    fn refunds_only_up_to_what_is_owed_back() {
        let mut inv: crate::types::Invoice = serde_json::from_value(serde_json::json!({
            "id": 1, "order_id": null, "number": "RE-2026-0001", "status": "paid", "crm_company_id": 1,
            "crm_contact_id": null, "currency": "EUR", "tax_case": "standard", "service_from": null,
            "service_to": null, "note": "", "net_cents": 10000, "tax_cents": 1900, "amount_cents": 11900,
            "issued_at": "2026-12-01", "due_date": "2026-12-31", "snapshot": null, "created_at": "x"
        }))
        .unwrap();
        let owed_back = Balance::new(11_900, 1_900, 11_900);
        assert!(check_payment(&inv, &owed_back, -1_900).is_ok());
        assert_eq!(check_payment(&inv, &owed_back, -1_901).unwrap_err().code, "payment-refund-too-high");
        assert_eq!(check_payment(&inv, &Balance::new(11_900, 0, 0), -1).unwrap_err().code, "payment-refund-too-high");
        inv.status = "draft".into();
        assert_eq!(check_payment(&inv, &Balance::default(), 100).unwrap_err().code, "payment-not-issued");
        inv.kind = crate::types::KIND_CREDIT_NOTE.into();
        assert_eq!(check_payment(&inv, &Balance::default(), 100).unwrap_err().code, "payment-on-credit-note");
    }
}
