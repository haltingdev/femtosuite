//! Web UI: Template structs.

use super::*;

// ---- Template structs ----

#[derive(Template)]
#[template(path = "dashboard.html")]
pub(super) struct DashboardTemplate {
    pub(super) tr: Tr,
    /// May set up order sources.
    pub(super) can_manage_sources: bool,
    pub(super) stats: Stats,
    /// Per-currency totals, pre-formatted (ADR 15: currencies are
    /// never summed together).
    pub(super) revenue_lines: Vec<String>,
    pub(super) has_revenue: bool,
    pub(super) outstanding_lines: Vec<String>,
    pub(super) has_outstanding: bool,
    pub(super) recent: Vec<OrderRow>,
    pub(super) has_recent: bool,
    /// The latest invoices, for orgs without orders (ADR 97).
    pub(super) invoices: Vec<InvoiceRow>,
    /// `orders.invoices.issue`: edit and delete buttons.
    pub(super) can_issue: bool,
}

#[derive(Template)]
#[template(path = "orders.html")]
pub(super) struct OrdersTemplate {
    pub(super) tr: Tr,
    /// `orders.invoices.issue`: the button that makes an invoice.
    pub(super) can_issue: bool,
    pub(super) orders: Vec<OrderRow>,
    pub(super) has_orders: bool,
    pub(super) flash: FlashView,
    pub(super) has_fetch_sources: bool,
    /// May sync and set up order sources.
    pub(super) can_manage_sources: bool,
}

#[derive(Template)]
#[template(path = "order_detail.html")]
pub(super) struct OrderDetailTemplate {
    pub(super) tr: Tr,
    /// `orders.invoices.issue`: create and edit buttons.
    pub(super) can_issue: bool,
    pub(super) id: i64,
    pub(super) external_id: String,
    pub(super) ordered_at: String,
    pub(super) customer: String,
    pub(super) status: String,
    pub(super) total: String,
    pub(super) lines: Vec<LineRow>,
    pub(super) has_lines: bool,
    pub(super) has_invoice: bool,
    pub(super) invoice_id: i64,
    pub(super) invoice_number: String,
    pub(super) invoice_status: String,
    pub(super) invoice_amount: String,
    pub(super) invoice_due: String,
}

#[derive(Template)]
#[template(path = "invoices.html")]
pub(super) struct InvoicesTemplate {
    pub(super) tr: Tr,
    /// `orders.invoices.issue`: edit and delete buttons.
    pub(super) can_issue: bool,
    /// `orders.payments.record`: the bank button.
    pub(super) can_record: bool,
    pub(super) invoices: Vec<InvoiceRow>,
    pub(super) has_invoices: bool,
    /// Overdue invoices with an open amount (the reminders link).
    pub(super) overdue: usize,
}
