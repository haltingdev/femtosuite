//! Receipts of tiny-books billed on to customers (ADR 102).
//!
//! A receipt is billed on while a line with it is on an invoice that is
//! not cancelled. That line is the only record of it: tiny-books asks
//! here instead of keeping its own mark, so removing the line or deleting
//! the draft gives the receipt back without a word between the apps.

use std::collections::HashSet;

use sqlx::{SqliteConnection, SqlitePool};
use tiny_orders_api::*;

use crate::db;
use crate::invoices::Outcome;
use crate::AppState;

async fn billed_in(conn: &mut SqliteConnection, receipt_id: i64) -> Result<Option<BilledReceipt>, sqlx::Error> {
    // Credit notes copy the lines of their invoice, sources included.
    sqlx::query_as(
        "SELECT ?1 AS receipt_id, i.id AS invoice_id, i.number, i.status, l.net_cents, i.currency
         FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id
         WHERE l.source_kind = 'receipt' AND l.source_ids = CAST(?1 AS TEXT)
             AND i.kind = 'invoice' AND i.status <> 'cancelled' LIMIT 1",
    )
    .bind(receipt_id)
    .fetch_optional(conn)
    .await
}

/// The invoice a receipt is billed on.
pub async fn billed(pool: &SqlitePool, receipt_id: i64) -> Result<Option<BilledReceipt>, sqlx::Error> {
    billed_in(&mut *pool.acquire().await?, receipt_id).await
}

/// Put a receipt on a draft. A new draft that gets no line goes again.
pub async fn bill(state: &AppState, input: &BillReceipt, by: &str) -> Outcome<BilledReceipt> {
    input.validate()?;
    let (invoice_id, new) = match input.invoice_id {
        Some(id) => (id, false),
        None => {
            let create = CreateInvoice {
                crm_company_id: input.crm_company_id,
                crm_contact_id: input.crm_contact_id,
                currency: Some(input.currency.clone()),
                status: "draft".into(),
                ..Default::default()
            };
            (crate::invoices::create(state, &create).await?.id, true)
        }
    };
    let billed = match add_line(&state.pool, invoice_id, input).await {
        Ok(billed) => billed,
        Err(e) => {
            if new {
                crate::invoices::discard(state, invoice_id).await?;
            }
            return Err(e);
        }
    };
    tracing::info!(target: "audit", log = "audit", event = "invoice.receipt_billed", invoice = invoice_id, receipt = input.receipt_id,
        net_cents = input.net_cents, by = %by);
    Ok(billed)
}

/// The checks and the line in one write, so of two people at once only
/// one bills the receipt.
async fn add_line(pool: &SqlitePool, invoice_id: i64, input: &BillReceipt) -> Outcome<BilledReceipt> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    if let Some(b) = billed_in(&mut tx, input.receipt_id).await? {
        let number = b.number.unwrap_or_else(|| format!("#{}", b.invoice_id));
        return Err(ValidationError::new("receipt-already-billed").arg("number", number).into());
    }
    let invoice: Invoice = sqlx::query_as("SELECT * FROM invoices WHERE id = ?1").bind(invoice_id).fetch_one(&mut *tx).await?;
    invoice.validate_edit()?;
    if invoice.is_credit_note() {
        return Err(ValidationError::new("receipt-line-invalid").into());
    }
    if invoice.currency != input.currency {
        return Err(ValidationError::new("receipt-other-currency").arg("currency", invoice.currency).into());
    }
    let lines = db::lines_of(&mut tx, invoice_id).await?;
    if lines.len() >= MAX_LINES {
        return Err(ValidationError::new("lines-too-many").arg("max", MAX_LINES.to_string()).into());
    }
    // The invoice's tax, not the one on the receipt.
    let (category, rate_bp) = line_tax(&invoice.tax_case, "19");
    sqlx::query(
        "INSERT INTO invoice_lines (invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category, tax_rate_bp,
                                    source_kind, source_ids, net_cents)
         VALUES (?1, ?2, ?3, 1000, 'flat', ?4, ?5, ?6, 'receipt', CAST(?7 AS TEXT), ?4)",
    )
    .bind(invoice_id)
    .bind(lines.iter().map(|l| l.position).max().unwrap_or(0) + 1)
    .bind(input.text.trim())
    .bind(input.net_cents)
    .bind(category)
    .bind(rate_bp)
    .bind(input.receipt_id)
    .execute(&mut *tx)
    .await?;
    let totals = invoice_totals(&db::lines_of(&mut tx, invoice_id).await?);
    db::write_totals(&mut tx, invoice_id, &totals).await?;
    let billed = billed_in(&mut tx, input.receipt_id).await?.ok_or(sqlx::Error::RowNotFound)?;
    tx.commit().await?;
    Ok(billed)
}

/// Before a draft is saved: its lines may drop receipts, but take none
/// they didn't have. Only [`bill`] looks whether one is free.
pub fn before_save(stored: &[InvoiceLine], draft: &InvoiceDraft) -> Result<(), ValidationError> {
    let mut had: HashSet<i64> =
        stored.iter().filter(|l| l.source_kind == RECEIPT_SOURCE).filter_map(|l| l.source_ids.parse().ok()).collect();
    let mut wanted = draft.lines.iter().filter(|l| l.source_kind == RECEIPT_SOURCE).flat_map(|l| &l.source_ids);
    if wanted.all(|id| had.remove(id)) {
        Ok(())
    } else {
        Err(ValidationError::new("receipt-lines-fixed"))
    }
}
