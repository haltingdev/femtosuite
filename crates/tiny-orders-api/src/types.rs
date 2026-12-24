//! Domain and API types for tiny-orders.
//!
//! Orders are synced from an external orders API (see `ExternalOrder`,
//! ADR 13) and are read-only locally — the external system is the
//! source of truth. Invoices are created and managed locally, one per
//! order. Customers are tiny-crm contacts, linked by loose id
//! reference (`crm_contact_id`, matched by email at sync time).
//! Invoices have line items, a recipient and a tax case (ADR 39, see
//! `invoice.rs`); an order is optional.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

pub const ORDER_STATUSES: &[&str] = &["pending", "completed", "refunded", "cancelled"];
pub const INVOICE_STATUSES: &[&str] = &["draft", "sent", "paid", "cancelled"];
/// Document kinds in the invoices table (plan B11).
pub const KIND_INVOICE: &str = "invoice";
pub const KIND_CREDIT_NOTE: &str = "credit_note";

/// A validation failure with a stable machine-readable `code` and
/// interpolation `args`. Each contract crate carries its own copy
/// (ADR 4 dependency rule); the shape is identical across crates so
/// apps render them uniformly via `Tr::t_code`. The ftl key equals
/// the code exactly; apps without a translation fall back to English.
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

// ---- Rows ----

/// A synced order. Read-only locally; the external API is the source
/// of truth (re-syncing overwrites local copies).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Order {
    pub id: i64,
    /// Id in the external system; unique, used as the sync upsert key.
    /// Only the source that delivered it may update it (ADR 25).
    pub external_id: String,
    /// Customer email as reported by the external system.
    pub customer_email: String,
    /// Loose reference to a tiny-crm contact, matched by email at sync
    /// time. `None` when no contact matches or the CRM was unreachable.
    pub crm_contact_id: Option<i64>,
    pub status: String,
    pub total_cents: i64,
    pub currency: String,
    /// Order timestamp as reported by the external system (ISO 8601).
    pub ordered_at: String,
    pub created_at: String,
    /// The order source that delivered this order (ADR 25); `None`
    /// for orders synced before sources were tracked.
    #[serde(default)]
    pub source_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct OrderLine {
    pub id: i64,
    pub order_id: i64,
    pub sku: String,
    pub name: String,
    pub quantity: i64,
    pub unit_price_cents: i64,
}

/// A locally managed invoice (ADR 39): for an order (at most one per
/// order) or on its own, with a tiny-crm recipient and line items.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Invoice {
    pub id: i64,
    pub order_id: Option<i64>,
    /// Human-readable number, e.g. `RE-2027-0007` (plan B17). Assigned
    /// when the invoice is issued (leaves `draft`), so drafts have none
    /// and deleting a draft leaves no gap (ADR 26).
    pub number: Option<String>,
    pub status: String,
    /// The recipient: a tiny-crm company and/or contact (loose ids).
    pub crm_company_id: Option<i64>,
    pub crm_contact_id: Option<i64>,
    /// ISO 4217.
    pub currency: String,
    /// One of `TAX_CASES`, or `legacy`.
    pub tax_case: String,
    pub service_from: Option<String>,
    pub service_to: Option<String>,
    pub note: String,
    pub net_cents: i64,
    pub tax_cents: i64,
    /// The gross total.
    pub amount_cents: i64,
    /// `YYYY-MM-DD`, set when the invoice is issued; `None` for drafts.
    pub issued_at: Option<String>,
    /// `YYYY-MM-DD`.
    pub due_date: String,
    /// JSON written on issue: the recipient and totals as they were.
    pub snapshot: Option<String>,
    pub created_at: String,
    /// `invoice`, or `credit_note`: a correction of the invoice in
    /// `corrects_id` (plan B11, B18). Its amounts are positive, as
    /// EN 16931 has them; they count against that invoice's balance.
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub corrects_id: Option<i64>,
    /// The recurring series that drafted it (plan reminders-recurring.md).
    #[serde(default)]
    #[sqlx(default)]
    pub recurring_id: Option<i64>,
    /// The accepted quote it was made from (ADR 64).
    #[serde(default)]
    #[sqlx(default)]
    pub quote_id: Option<i64>,
}

fn default_kind() -> String {
    KIND_INVOICE.to_string()
}

// ---- Enriched views (display names resolved at read time) ----

/// An order with its CRM customer name and invoice summary resolved
/// at read time (ADR 5). Names are `None` when unlinked or when the
/// peer app was unreachable — ids are always present.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OrderWithCustomer {
    pub id: i64,
    pub external_id: String,
    pub customer_email: String,
    pub crm_contact_id: Option<i64>,
    pub customer_name: Option<String>,
    pub status: String,
    pub total_cents: i64,
    pub currency: String,
    pub ordered_at: String,
    pub invoice_number: Option<String>,
    pub invoice_status: Option<String>,
}

/// An invoice with its order and recipient names resolved at read time
/// (issued invoices: from their snapshot).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InvoiceWithOrder {
    pub id: i64,
    pub order_id: Option<i64>,
    /// Empty without an order.
    pub order_external_id: String,
    pub number: Option<String>,
    pub status: String,
    pub net_cents: i64,
    pub tax_cents: i64,
    /// The gross total.
    pub amount_cents: i64,
    pub currency: String,
    pub tax_case: String,
    pub service_from: Option<String>,
    pub service_to: Option<String>,
    pub issued_at: Option<String>,
    pub due_date: String,
    pub crm_company_id: Option<i64>,
    pub company_name: Option<String>,
    pub crm_contact_id: Option<i64>,
    /// The contact's name.
    pub customer_name: Option<String>,
    /// The order's email, else empty.
    pub customer_email: String,
    /// `invoice` or `credit_note` (see [`Invoice::kind`]).
    #[serde(default = "default_kind")]
    pub kind: String,
    /// A credit note's invoice, and its number.
    #[serde(default)]
    pub corrects_id: Option<i64>,
    #[serde(default)]
    pub corrects_number: Option<String>,
    /// An issued invoice's open amount: gross less credit notes and
    /// payments (plan B12). Negative when money is owed back.
    #[serde(default)]
    pub open_cents: Option<i64>,
    /// The accepted quote it was made from (ADR 64).
    #[serde(default)]
    pub quote_id: Option<i64>,
}

/// An order together with its line items (order detail view).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OrderWithLines {
    #[serde(flatten)]
    pub order: OrderWithCustomer,
    pub lines: Vec<OrderLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Stats {
    pub orders_total: i64,
    /// Completed-order revenue, grouped by currency (ADR 15: never
    /// sum different currencies together).
    pub revenue: Vec<CurrencyAmount>,
    pub invoices_open: i64,
    /// Open-invoice amounts, grouped by currency.
    pub outstanding: Vec<CurrencyAmount>,
}

/// A monetary total in a single currency.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct CurrencyAmount {
    pub currency: String,
    pub cents: i64,
}

// ---- External orders API contract (ADR 13) ----
//
// The sync client GETs `{TINY_EXTERNAL_ORDERS_URL}/orders` and expects
// a JSON array of `ExternalOrder`. Any external system can be adapted
// to this shape; the URL is configuration, not code.

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExternalLine {
    #[serde(default)]
    pub sku: String,
    pub name: String,
    pub quantity: i64,
    pub unit_price_cents: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExternalOrder {
    /// Unique id in the external system (sync upsert key).
    pub external_id: String,
    /// Customer email — matched to a tiny-crm contact at sync time.
    pub customer_email: String,
    #[serde(default = "default_order_status")]
    pub status: String,
    pub total_cents: i64,
    #[serde(default = "default_currency")]
    pub currency: String,
    /// ISO 8601 timestamp, e.g. `2026-01-15T10:30:00Z`.
    pub ordered_at: String,
    #[serde(default)]
    pub lines: Vec<ExternalLine>,
}

fn default_order_status() -> String {
    "pending".to_string()
}

fn default_currency() -> String {
    "USD".to_string()
}

impl ExternalOrder {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.external_id.trim().is_empty() {
            return Err(ValidationError::new("external-id-required"));
        }
        let email = self.customer_email.trim();
        if !is_plausible_email(email) {
            return Err(ValidationError::new("email-invalid").arg("value", email));
        }
        if !ORDER_STATUSES.contains(&self.status.as_str()) {
            return Err(ValidationError::new("status-invalid").arg("allowed", ORDER_STATUSES.join(", ")));
        }
        if self.total_cents < 0 {
            return Err(ValidationError::new("total-cents-negative"));
        }
        if self.ordered_at.trim().is_empty() {
            return Err(ValidationError::new("ordered-at-required"));
        }
        for line in &self.lines {
            if line.name.trim().is_empty() {
                return Err(ValidationError::new("line-name-required"));
            }
            if line.quantity <= 0 {
                return Err(ValidationError::new("line-quantity-positive"));
            }
            if line.unit_price_cents < 0 {
                return Err(ValidationError::new("line-price-negative"));
            }
        }
        Ok(())
    }
}

/// Result of one sync run.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SyncReport {
    pub created: usize,
    pub updated: usize,
    /// External orders skipped because they failed validation.
    pub errors: Vec<String>,
}

// ---- Input types (API / web forms / MCP tool arguments) ----

/// `POST /api/v1/invoices` (ADR 39): from an order (its lines become
/// the invoice's lines, or one flat line of `amount_cents` net), or a
/// draft for a CRM company and/or contact. `status: "sent"` issues it
/// right away, through the same checks as `issue`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreateInvoice {
    #[serde(default)]
    pub order_id: Option<i64>,
    /// One flat net line instead of the order's lines.
    #[serde(default)]
    pub amount_cents: Option<i64>,
    #[serde(default)]
    pub crm_company_id: Option<i64>,
    #[serde(default)]
    pub crm_contact_id: Option<i64>,
    /// ISO 4217; defaults to the order's currency, else the org's
    /// default currency (EUR unless set).
    #[serde(default)]
    pub currency: Option<String>,
    /// `YYYY-MM-DD`; defaults to today + 30 days when omitted.
    #[serde(default)]
    pub due_date: Option<String>,
    #[serde(default = "default_invoice_status")]
    pub status: String,
}

fn default_invoice_status() -> String {
    "draft".to_string()
}

impl CreateInvoice {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(amount) = self.amount_cents {
            if amount < 0 {
                return Err(ValidationError::new("amount-cents-negative"));
            }
        }
        if self.status != "draft" && self.status != "sent" {
            return Err(ValidationError::new("invoice-start-status"));
        }
        if self.order_id.is_none() && self.crm_company_id.is_none() && self.crm_contact_id.is_none() {
            return Err(ValidationError::new("invoice-recipient-required"));
        }
        if let Some(c) = &self.currency {
            if !crate::invoice::is_currency(c) {
                return Err(ValidationError::new("currency-invalid"));
            }
        }
        if let Some(d) = &self.due_date {
            if !is_valid_date(d) {
                return Err(ValidationError::new("due-date-invalid"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
pub struct ListOrdersParams {
    /// Optional filter: pending, completed, refunded or cancelled.
    pub status: Option<String>,
    /// Optional filter: orders linked to this tiny-crm contact.
    pub crm_contact_id: Option<i64>,
}

impl ListOrdersParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(s) = &self.status {
            if !ORDER_STATUSES.contains(&s.as_str()) {
                return Err(ValidationError::new("status-invalid").arg("allowed", ORDER_STATUSES.join(", ")));
            }
        }
        Ok(())
    }
}

// ---- MCP tool argument types ----

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OrderIdParam {
    pub order_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InvoiceIdParam {
    pub invoice_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContactIdParam {
    pub crm_contact_id: i64,
}

impl InvoiceWithOrder {
    /// The number for display: the issued number, or a neutral `#<id>`
    /// for drafts. No English word here — the draft state is shown via
    /// the (translated) status label in every UI; machine interfaces
    /// stay English per the i18n plan.
    pub fn display_number(&self) -> String {
        self.number.clone().unwrap_or_else(|| format!("#{}", self.id))
    }
}

/// Status changes an invoice may ask for (ADR 26, plan B11, B19).
/// After issue the status follows the balance; asking for `paid`
/// records a payment of the open amount, asking for `cancelled` issues
/// a full credit note. Credit notes only get issued.
pub fn invoice_transition_allowed(from: &str, to: &str) -> bool {
    from == to
        || matches!(
            (from, to),
            ("draft", "sent") | ("draft", "cancelled") | ("sent", "paid") | ("sent", "cancelled") | ("paid", "cancelled")
        )
}

impl Invoice {
    pub fn is_credit_note(&self) -> bool {
        self.kind == KIND_CREDIT_NOTE
    }

    /// The number for display: the issued number, or a neutral `#<id>`
    /// for drafts (see [`InvoiceWithOrder::display_number`]).
    pub fn display_number(&self) -> String {
        self.number.clone().unwrap_or_else(|| format!("#{}", self.id))
    }

    /// Deletion policy (ADR 15): only *draft* invoices may be
    /// hard-deleted. Anything already issued (sent/paid) must be kept
    /// for bookkeeping and set to `cancelled` instead — German GoBD
    /// requires issued invoice numbers to remain unique and
    /// traceable, never deleted or reused.
    pub fn validate_delete(&self) -> Result<(), ValidationError> {
        if self.status != "draft" {
            return Err(ValidationError::new("invoice-delete-not-draft")
                .arg("number", self.display_number())
                .arg("status", self.status.as_str()));
        }
        Ok(())
    }

    /// Status policy (ADR 26, 39): changes follow
    /// [`invoice_transition_allowed`]; `draft → sent` is issuing, which
    /// has its own endpoint and checks.
    pub fn validate_status(&self, to: &str) -> Result<(), ValidationError> {
        if self.is_credit_note() && self.status != to {
            return Err(ValidationError::new("credit-note-status-fixed"));
        }
        if !INVOICE_STATUSES.contains(&to) {
            return Err(ValidationError::new("status-invalid").arg("allowed", INVOICE_STATUSES.join(", ")));
        }
        if self.status == "draft" && to == "sent" {
            return Err(ValidationError::new("invoice-issue-required"));
        }
        if !invoice_transition_allowed(&self.status, to) {
            return Err(ValidationError::new("invoice-transition-invalid").arg("from", self.status.as_str()).arg("to", to));
        }
        Ok(())
    }

    /// Drafts only: an issued invoice's content is locked (ADR 26, 39).
    pub fn validate_edit(&self) -> Result<(), ValidationError> {
        if self.status != "draft" {
            return Err(ValidationError::new("invoice-issued-locked").arg("number", self.display_number()));
        }
        Ok(())
    }
}

// ---- Order sources (ADR 18) ----

pub const SOURCE_MODE_FETCH: &str = "fetch";
pub const SOURCE_MODE_PUSH: &str = "push";
pub const SOURCE_MODE_BOTH: &str = "both";
pub const SOURCE_MODES: &[&str] = &[SOURCE_MODE_FETCH, SOURCE_MODE_PUSH, SOURCE_MODE_BOTH];

/// A configured external orders source (ADR 18).
///
/// A source is an external system that provides orders, either by
/// being fetched (`GET {base_url}/orders`) or by pushing orders to
/// this app's ingest endpoint (`POST /api/v1/sources/{id}/ingest`
/// with `Authorization: Bearer <ingest_token>`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OrderSource {
    pub id: i64,
    pub name: String,
    /// Base URL for fetch mode; orders are fetched from `{base_url}/orders`.
    pub base_url: String,
    /// Whether a fetch bearer token is stored. The token itself is
    /// write-only — never returned by the API.
    pub has_fetch_token: bool,
    /// `fetch`, `push`, or `both`.
    pub mode: String,
    /// Bearer token external systems use on the ingest endpoint.
    /// Returned **only** in the create and rotate-token responses (like
    /// an API key): the server keeps just its hash, so nothing can
    /// return it later. Lost tokens are replaced, not looked up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ingest_token: Option<String>,
    pub enabled: bool,
    pub created_at: String,
}

impl OrderSource {
    pub fn can_fetch(&self) -> bool {
        self.mode != SOURCE_MODE_PUSH
    }
    pub fn can_push(&self) -> bool {
        self.mode != SOURCE_MODE_FETCH
    }
}

/// Create/update input for an order source.
///
/// `fetch_token` is write-only: `None` keeps the stored token
/// unchanged (update), `Some("")` clears it, `Some(v)` sets it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OrderSourceInput {
    pub name: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub fetch_token: Option<String>,
    #[serde(default = "default_source_mode")]
    pub mode: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_source_mode() -> String {
    SOURCE_MODE_FETCH.to_string()
}

fn default_enabled() -> bool {
    true
}

impl OrderSourceInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        if !SOURCE_MODES.contains(&self.mode.as_str()) {
            return Err(ValidationError::new("mode-invalid").arg("allowed", SOURCE_MODES.join(", ")));
        }
        if self.mode != SOURCE_MODE_PUSH {
            let url = self.base_url.trim();
            if url.is_empty() {
                return Err(ValidationError::new("base-url-required"));
            }
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return Err(ValidationError::new("base-url-invalid"));
            }
        }
        Ok(())
    }
}

/// Push ingest payload: a single external order or a batch.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum IngestPayload {
    One(ExternalOrder),
    Many(Vec<ExternalOrder>),
}

impl IngestPayload {
    pub fn into_orders(self) -> Vec<ExternalOrder> {
        match self {
            IngestPayload::One(o) => vec![o],
            IngestPayload::Many(v) => v,
        }
    }
}

// ---- helpers ----

/// Whether `s` is a real calendar date written `YYYY-MM-DD`: the day
/// exists in that month, leap years included (proleptic Gregorian).
/// Checked by hand so the contract stays free of a date dependency.
pub fn is_valid_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return false;
    }
    if !parts.iter().all(|p| p.bytes().all(|c| c.is_ascii_digit())) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>(), parts[2].parse::<u32>()) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// A plausibility check for email addresses: one `@`, a non-empty local
/// part, a domain with a dot and no empty labels, no whitespace or
/// control characters, at most 254 characters. Deliberately not RFC 5322:
/// the real check is whether mail arrives. Each contract crate carries
/// its own copy so the contracts stay free of shared dependencies.
pub fn is_plausible_email(email: &str) -> bool {
    let email = email.trim();
    if email.is_empty() || email.len() > 254 {
        return false;
    }
    if email.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';' | '"')) {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && !domain.contains('@')
        && domain.contains('.')
        && domain.split('.').all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'))
}
