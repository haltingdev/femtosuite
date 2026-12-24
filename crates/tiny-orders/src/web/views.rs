//! Web UI: View models, Flash message after sync (PRG pattern).

use super::*;

// ---- View models ----

pub(super) struct OrderRow {
    pub(super) id: i64,
    pub(super) ordered_at: String,
    pub(super) customer: String,
    /// Raw enum value — kept for CSS classes; `status_label` is the
    /// translated display text.
    pub(super) status: String,
    pub(super) status_label: String,
    pub(super) total: String,
    pub(super) invoice_label: String,
    pub(super) has_invoice: bool,
}

impl OrderRow {
    pub(super) fn from_order(o: &OrderWithCustomer, fmt: &Fmt, tr: &Tr) -> Self {
        let invoice_label = match (&o.invoice_number, &o.invoice_status) {
            (Some(n), Some(s)) => format!("{n} · {}", tr.t_enum("status", s)),
            _ => "—".to_string(),
        };
        Self {
            id: o.id,
            ordered_at: fmt.datetime(&o.ordered_at),
            customer: o.customer_name.clone().unwrap_or_else(|| o.customer_email.clone()),
            status: o.status.clone(),
            status_label: tr.t_enum("status", &o.status),
            total: fmt.money(o.total_cents, &o.currency),
            invoice_label,
            has_invoice: o.invoice_number.is_some(),
        }
    }
}

pub(super) struct LineRow {
    pub(super) sku: String,
    pub(super) name: String,
    pub(super) quantity: i64,
    pub(super) unit_price: String,
    pub(super) line_total: String,
}

pub(super) struct InvoiceRow {
    pub(super) id: i64,
    pub(super) number: String,
    pub(super) order_external_id: String,
    pub(super) customer: String,
    pub(super) amount: String,
    pub(super) due_date: String,
    /// Raw enum value — kept for CSS classes; `status_label` is the
    /// translated display text.
    pub(super) status: String,
    pub(super) status_label: String,
    /// ADR 15: only drafts may be hard-deleted — the delete button is
    /// only rendered for drafts.
    pub(super) is_draft: bool,
    pub(super) next: String,
    /// A credit note (plan B11): marked in the list.
    pub(super) is_credit: bool,
}

impl InvoiceRow {
    pub(super) fn from_invoice(inv: &InvoiceWithOrder, next: &str, fmt: &Fmt, tr: &Tr) -> Self {
        Self {
            id: inv.id,
            number: inv.display_number(),
            order_external_id: inv.order_external_id.clone(),
            customer: inv.company_name.clone().or_else(|| inv.customer_name.clone()).unwrap_or_else(|| inv.customer_email.clone()),
            amount: fmt.money(inv.amount_cents, &inv.currency),
            // A credit note isn't due (plan B18).
            due_date: if inv.kind == tiny_orders_api::KIND_CREDIT_NOTE { String::new() } else { fmt.date(&inv.due_date) },
            status: inv.status.clone(),
            status_label: if inv.kind == tiny_orders_api::KIND_CREDIT_NOTE && inv.status != "draft" {
                tr.t("credit-status-issued")
            } else {
                tr.t_enum("status", &inv.status)
            },
            is_draft: inv.status == "draft",
            next: next.to_string(),
            is_credit: inv.kind == tiny_orders_api::KIND_CREDIT_NOTE,
        }
    }
}

// ---- Flash message after sync (PRG pattern) ----

#[derive(Deserialize, Default)]
pub(super) struct FlashParams {
    pub(super) created: Option<usize>,
    pub(super) updated: Option<usize>,
    pub(super) failed: Option<usize>,
    pub(super) error: Option<String>,
    pub(super) notice: Option<String>,
}

pub(super) struct FlashView {
    pub(super) show: bool,
    pub(super) is_error: bool,
    pub(super) message: String,
}

pub(super) fn flash_view(p: &FlashParams, tr: &Tr) -> FlashView {
    if let Some(n) = &p.notice {
        return FlashView { show: true, is_error: false, message: n.clone() };
    }
    if let Some(e) = &p.error {
        return FlashView { show: true, is_error: true, message: e.clone() };
    }
    if p.created.is_some() || p.updated.is_some() {
        let mut args = tiny_core::i18n::FluentArgs::new();
        args.set("created", p.created.unwrap_or(0));
        args.set("updated", p.updated.unwrap_or(0));
        args.set("failed", p.failed.unwrap_or(0));
        return FlashView { show: true, is_error: false, message: tr.t_args("sync-complete", Some(&args)) };
    }
    FlashView { show: false, is_error: false, message: String::new() }
}
