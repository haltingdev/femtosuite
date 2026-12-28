//! SQLite access for tiny-orders. All queries live here; handlers stay
//! thin. Orders are upserted from the external API by `external_id`;
//! invoices are managed locally.

use sqlx::SqlitePool;
use tiny_orders_api::{
    totals, Balance, CreateInvoice, CurrencyAmount, ExternalOrder, Invoice, InvoiceDraft, InvoiceLine, InvoiceSend, LineInput,
    ListOrdersParams, Order, OrderLine, OrderSource, Payment, PricedLine, QuoteDefaults, RecordPayment, Seller, Stats, Totals,
};

// ---- Orders ----

pub async fn list_orders(pool: &SqlitePool, params: &ListOrdersParams) -> Result<Vec<Order>, sqlx::Error> {
    sqlx::query_as::<_, Order>(
        "SELECT * FROM orders
         WHERE (?1 IS NULL OR status = ?1)
           AND (?2 IS NULL OR crm_contact_id = ?2)
         ORDER BY ordered_at DESC, id DESC",
    )
    .bind(params.status.as_deref())
    .bind(params.crm_contact_id)
    .fetch_all(pool)
    .await
}

pub async fn get_order(pool: &SqlitePool, id: i64) -> Result<Order, sqlx::Error> {
    sqlx::query_as::<_, Order>("SELECT * FROM orders WHERE id = ?1").bind(id).fetch_one(pool).await
}

pub async fn get_order_by_external_id(pool: &SqlitePool, external_id: &str) -> Result<Order, sqlx::Error> {
    sqlx::query_as::<_, Order>("SELECT * FROM orders WHERE external_id = ?1").bind(external_id).fetch_one(pool).await
}

pub async fn orders_by_ids(pool: &SqlitePool, ids: &[i64]) -> Result<Vec<Order>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT * FROM orders WHERE id IN ({placeholders})");
    let mut q = sqlx::query_as::<_, Order>(sqlx::AssertSqlSafe(sql));
    for id in ids {
        q = q.bind(id);
    }
    q.fetch_all(pool).await
}

/// What sync knows about an order's CRM contact (ADR 25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactMatch {
    /// The CRM answered: this contact has the order's email.
    Matched(i64),
    /// The CRM answered: no contact has the order's email.
    NoMatch,
    /// The CRM couldn't be asked (unreachable): keep whatever link the
    /// order already has, never clear it (ADR 6).
    Unknown,
}

/// Result of [`upsert_order`].
#[derive(Debug)]
pub enum Upsert {
    Created(Order),
    Updated(Order),
    /// The `external_id` belongs to an order from a different source.
    Rejected(String),
}

/// Insert a new order or update the existing one (matched by
/// `external_id`), replacing its line items. Only the source that
/// delivered an order may update it; orders without a source (synced
/// before ADR 25) are claimed by the first source that delivers them.
pub async fn upsert_order(pool: &SqlitePool, ext: &ExternalOrder, contact: ContactMatch, source_id: i64) -> Result<Upsert, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let existing =
        sqlx::query_as::<_, Order>("SELECT * FROM orders WHERE external_id = ?1").bind(&ext.external_id).fetch_optional(&mut *tx).await?;
    let (link_known, link_id) = match contact {
        ContactMatch::Matched(id) => (true, Some(id)),
        ContactMatch::NoMatch => (true, None),
        ContactMatch::Unknown => (false, None),
    };

    let (order_id, created) = match existing {
        Some(o) if o.source_id.is_some_and(|s| s != source_id) => {
            return Ok(Upsert::Rejected(format!("external_id {} belongs to another source", ext.external_id)));
        }
        Some(o) => {
            sqlx::query(
                "UPDATE orders SET customer_email = ?1,
                    crm_contact_id = CASE WHEN ?2 THEN ?3 ELSE crm_contact_id END,
                    status = ?4, total_cents = ?5, currency = ?6, ordered_at = ?7,
                    source_id = ?8
                 WHERE id = ?9",
            )
            .bind(&ext.customer_email)
            .bind(link_known)
            .bind(link_id)
            .bind(&ext.status)
            .bind(ext.total_cents)
            .bind(&ext.currency)
            .bind(&ext.ordered_at)
            .bind(source_id)
            .bind(o.id)
            .execute(&mut *tx)
            .await?;
            sqlx::query("DELETE FROM order_lines WHERE order_id = ?1").bind(o.id).execute(&mut *tx).await?;
            (o.id, false)
        }
        None => {
            let r = sqlx::query(
                "INSERT INTO orders (external_id, customer_email, crm_contact_id, status,
                    total_cents, currency, ordered_at, source_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )
            .bind(&ext.external_id)
            .bind(&ext.customer_email)
            .bind(link_id)
            .bind(&ext.status)
            .bind(ext.total_cents)
            .bind(&ext.currency)
            .bind(&ext.ordered_at)
            .bind(source_id)
            .execute(&mut *tx)
            .await?;
            (r.last_insert_rowid(), true)
        }
    };

    for line in &ext.lines {
        sqlx::query(
            "INSERT INTO order_lines (order_id, sku, name, quantity, unit_price_cents)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(order_id)
        .bind(&line.sku)
        .bind(&line.name)
        .bind(line.quantity)
        .bind(line.unit_price_cents)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    let order = get_order(pool, order_id).await?;
    Ok(if created { Upsert::Created(order) } else { Upsert::Updated(order) })
}

pub async fn list_lines(pool: &SqlitePool, order_id: i64) -> Result<Vec<OrderLine>, sqlx::Error> {
    sqlx::query_as::<_, OrderLine>("SELECT * FROM order_lines WHERE order_id = ?1 ORDER BY id").bind(order_id).fetch_all(pool).await
}

// ---- Invoices (ADR 15, 26, 39) ----

pub async fn list_invoices(pool: &SqlitePool) -> Result<Vec<Invoice>, sqlx::Error> {
    sqlx::query_as::<_, Invoice>("SELECT * FROM invoices ORDER BY COALESCE(issued_at, substr(created_at, 1, 10)) DESC, id DESC")
        .fetch_all(pool)
        .await
}

pub async fn get_invoice(pool: &SqlitePool, id: i64) -> Result<Invoice, sqlx::Error> {
    sqlx::query_as::<_, Invoice>("SELECT * FROM invoices WHERE id = ?1").bind(id).fetch_one(pool).await
}

pub async fn invoice_lines(pool: &SqlitePool, invoice_id: i64) -> Result<Vec<InvoiceLine>, sqlx::Error> {
    sqlx::query_as::<_, InvoiceLine>("SELECT * FROM invoice_lines WHERE invoice_id = ?1 ORDER BY position, id")
        .bind(invoice_id)
        .fetch_all(pool)
        .await
}

pub async fn invoice_for_order(pool: &SqlitePool, order_id: i64) -> Result<Option<Invoice>, sqlx::Error> {
    sqlx::query_as::<_, Invoice>("SELECT * FROM invoices WHERE order_id = ?1").bind(order_id).fetch_optional(pool).await
}

pub async fn invoices_for_orders(pool: &SqlitePool, order_ids: &[i64]) -> Result<Vec<Invoice>, sqlx::Error> {
    if order_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = order_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT * FROM invoices WHERE order_id IN ({placeholders})");
    let mut q = sqlx::query_as::<_, Invoice>(sqlx::AssertSqlSafe(sql));
    for id in order_ids {
        q = q.bind(id);
    }
    q.fetch_all(pool).await
}

/// Invoices addressed to a contact, or for orders of that contact.
pub async fn invoices_for_contact(pool: &SqlitePool, crm_contact_id: i64) -> Result<Vec<Invoice>, sqlx::Error> {
    sqlx::query_as::<_, Invoice>(
        "SELECT i.* FROM invoices i
         LEFT JOIN orders o ON o.id = i.order_id
         WHERE i.crm_contact_id = ?1 OR o.crm_contact_id = ?1
         ORDER BY COALESCE(i.issued_at, substr(i.created_at, 1, 10)) DESC, i.id DESC",
    )
    .bind(crm_contact_id)
    .fetch_all(pool)
    .await
}

/// Take the next number of `year`'s sequence (ADR 15) inside `tx`, in
/// the format of plan B17: `RE-2027-0001`.
async fn next_invoice_number(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>, year: i16) -> Result<String, sqlx::Error> {
    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO invoice_counters (year, last_number) VALUES (?1, 1)
         ON CONFLICT(year) DO UPDATE SET last_number = last_number + 1
         RETURNING last_number",
    )
    .bind(year)
    .fetch_one(&mut **tx)
    .await?;
    Ok(format!("RE-{year}-{seq:04}"))
}

/// Replaces a draft's lines and stores its totals.
async fn write_lines(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>, invoice_id: i64, lines: &[PricedLine]) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM invoice_lines WHERE invoice_id = ?1").bind(invoice_id).execute(&mut **tx).await?;
    for l in lines {
        sqlx::query(
            "INSERT INTO invoice_lines (invoice_id, position, text, quantity_milli, unit, unit_price_cents,
                                        tax_category, tax_rate_bp, exemption_reason, source_kind, source_ids, net_cents,
                                        service_type_id, rate_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        )
        .bind(invoice_id)
        .bind(l.position)
        .bind(&l.text)
        .bind(l.quantity_milli)
        .bind(&l.unit)
        .bind(l.unit_price_cents)
        .bind(&l.tax_category)
        .bind(l.tax_rate_bp)
        .bind(&l.exemption_reason)
        .bind(&l.source_kind)
        .bind(&l.source_ids)
        .bind(l.net_cents)
        .bind(l.service_type_id)
        .bind(l.rate_id)
        .execute(&mut **tx)
        .await?;
    }
    let t = totals(lines.iter().map(|l| (l.tax_category.as_str(), l.tax_rate_bp, l.net_cents)));
    write_totals(tx, invoice_id, &t).await
}

pub(crate) async fn write_totals(tx: &mut Tx<'_>, invoice_id: i64, t: &Totals) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE invoices SET net_cents = ?1, tax_cents = ?2, amount_cents = ?3 WHERE id = ?4")
        .bind(t.net_cents)
        .bind(t.tax_cents)
        .bind(t.gross_cents)
        .bind(invoice_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The draft an order starts: its lines (or one flat line of
/// `amount_cents`), its contact, its currency, the order date as the
/// service date.
fn order_draft(order: &Order, lines: &[OrderLine], input: &CreateInvoice, due: String, tax_case: &str) -> InvoiceDraft {
    let line_inputs: Vec<LineInput> = match input.amount_cents {
        Some(amount) => vec![flat_line(&order.external_id, amount)],
        None if lines.is_empty() => vec![flat_line(&order.external_id, order.total_cents)],
        None => lines
            .iter()
            .map(|l| LineInput {
                text: if l.sku.trim().is_empty() { l.name.clone() } else { format!("{} ({})", l.name, l.sku) },
                quantity_milli: l.quantity * 1000,
                unit: "pcs".into(),
                unit_price_cents: l.unit_price_cents,
                tax: "19".into(),
                exemption_reason: String::new(),
                source_kind: "order_line".into(),
                source_ids: vec![l.id],
                service_type_id: None,
                rate_id: None,
            })
            .collect(),
    };
    // The day in the invoice time zone, as for the invoice's own date.
    let day = crate::clock::date_of(&order.ordered_at).map(|d| d.to_string()).or_else(|| order.ordered_at.get(..10).map(str::to_string));
    InvoiceDraft {
        crm_company_id: input.crm_company_id,
        crm_contact_id: input.crm_contact_id.or(order.crm_contact_id),
        currency: input.currency.clone().unwrap_or_else(|| order.currency.to_uppercase()),
        tax_case: tax_case.into(),
        service_from: day.clone(),
        service_to: day,
        due_date: due,
        note: String::new(),
        lines: line_inputs,
    }
}

fn flat_line(external_id: &str, cents: i64) -> LineInput {
    LineInput {
        text: format!("Order {external_id}"),
        quantity_milli: 1000,
        unit: "flat".into(),
        unit_price_cents: cents,
        tax: "19".into(),
        exemption_reason: String::new(),
        source_kind: String::new(),
        source_ids: vec![],
        service_type_id: None,
        rate_id: None,
    }
}

/// Create a draft (ADR 39): from an order (its lines; one invoice per
/// order, by the unique constraint) or for a CRM recipient. Issuing
/// right away (`status: "sent"`) is the caller's next step.
pub async fn create_invoice(pool: &SqlitePool, input: &CreateInvoice) -> crate::invoices::Outcome<Invoice> {
    let today = crate::clock::today();
    let seller = get_seller(pool).await?;
    let days = seller.payment_terms_days.unwrap_or(30) as i32;
    let due = input.due_date.clone().unwrap_or_else(|| crate::clock::plus_days(today, days));
    // A small business invoices without VAT (§ 19 UStG, ADR 40).
    let tax_case = if seller.small_business { "small_business" } else { "standard" };
    let draft = match input.order_id {
        Some(order_id) => {
            let order = get_order(pool, order_id).await?;
            let lines = list_lines(pool, order_id).await?;
            order_draft(&order, &lines, input, due, tax_case)
        }
        None => InvoiceDraft {
            crm_company_id: input.crm_company_id,
            crm_contact_id: input.crm_contact_id,
            currency: input.currency.clone().unwrap_or_else(tiny_core::org::default_currency),
            tax_case: tax_case.into(),
            service_from: None,
            service_to: None,
            due_date: due,
            note: String::new(),
            lines: vec![],
        },
    };
    draft.validate()?;
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let id = sqlx::query(
        "INSERT INTO invoices (order_id, crm_company_id, crm_contact_id, currency, tax_case, service_from, service_to,
                               note, due_date)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )
    .bind(input.order_id)
    .bind(draft.crm_company_id)
    .bind(draft.crm_contact_id)
    .bind(&draft.currency)
    .bind(&draft.tax_case)
    .bind(&draft.service_from)
    .bind(&draft.service_to)
    .bind(&draft.note)
    .bind(&draft.due_date)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    write_lines(&mut tx, id, &draft.priced_lines()).await?;
    tx.commit().await?;
    Ok(get_invoice(pool, id).await?)
}

/// An invoice draft with an accepted quote's content (ADR 64). The
/// caller checked the quote in the same transaction.
pub(crate) async fn insert_invoice_from_quote(
    tx: &mut Tx<'_>,
    quote: &tiny_orders_api::Quote,
    lines: &[PricedLine],
    due: &str,
    note: &str,
) -> Result<i64, sqlx::Error> {
    let id = sqlx::query(
        "INSERT INTO invoices (quote_id, crm_company_id, crm_contact_id, currency, tax_case, note, due_date)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(quote.id)
    .bind(quote.crm_company_id)
    .bind(quote.crm_contact_id)
    .bind(&quote.currency)
    .bind(&quote.tax_case)
    .bind(note)
    .bind(due)
    .execute(&mut **tx)
    .await?
    .last_insert_rowid();
    write_lines(tx, id, lines).await?;
    Ok(id)
}

/// Replace a draft's header and lines (ADR 39). Only drafts: checked
/// against the stored row in the transaction that writes.
pub async fn save_draft(pool: &SqlitePool, id: i64, draft: &InvoiceDraft) -> crate::invoices::Outcome<Invoice> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let current = sqlx::query_as::<_, Invoice>("SELECT * FROM invoices WHERE id = ?1").bind(id).fetch_one(&mut *tx).await?;
    current.validate_edit()?;
    sqlx::query(
        "UPDATE invoices SET crm_company_id = ?1, crm_contact_id = ?2, currency = ?3, tax_case = ?4, service_from = ?5,
                service_to = ?6, note = ?7, due_date = ?8
         WHERE id = ?9 AND status = 'draft'",
    )
    .bind(draft.crm_company_id)
    .bind(draft.crm_contact_id)
    .bind(&draft.currency)
    .bind(&draft.tax_case)
    .bind(&draft.service_from)
    .bind(&draft.service_to)
    .bind(draft.note.trim())
    .bind(&draft.due_date)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    write_lines(&mut tx, id, &draft.priced_lines()).await?;
    if let Some(original) = current.corrects_id.filter(|_| current.is_credit_note()) {
        let lines = lines_of(&mut tx, id).await?;
        let t = tiny_orders_api::credit_totals(&credited_groups(&mut tx, original).await?, &lines);
        write_totals(&mut tx, id, &t).await?;
    }
    tx.commit().await?;
    Ok(get_invoice(pool, id).await?)
}

/// Issue a draft (ADR 26, 39): the checks of `check_issue`, then the
/// number, the issue date, the snapshot and `sent`, in one transaction.
pub async fn issue_invoice(pool: &SqlitePool, id: i64, snapshot: &str) -> crate::invoices::Outcome<Invoice> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let current = sqlx::query_as::<_, Invoice>("SELECT * FROM invoices WHERE id = ?1").bind(id).fetch_one(&mut *tx).await?;
    current.validate_edit()?;
    let mut snapshot = snapshot.to_string();
    let lines = sqlx::query_as::<_, InvoiceLine>("SELECT * FROM invoice_lines WHERE invoice_id = ?1 ORDER BY position, id")
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
    tiny_orders_api::check_issue(&current, &lines)?;
    if let Some(original) = current.corrects_id.filter(|_| current.is_credit_note()) {
        // Checked here, in the transaction that issues: two credit
        // notes issued at once can't both take the same amount back.
        let had = lines_of(&mut tx, original).await?;
        let taken = issued_credit_lines(&mut tx, original).await?;
        tiny_orders_api::check_credit(&had, &taken, &lines)?;
        // Its tax depends on the credit notes before it, so it is final
        // only here (ADR 69).
        let t = tiny_orders_api::credit_totals(&credited_groups(&mut tx, original).await?, &lines);
        write_totals(&mut tx, id, &t).await?;
        if let Ok(mut s) = serde_json::from_str::<crate::crm::Snapshot>(&snapshot) {
            s.totals = t;
            snapshot = serde_json::to_string(&s).map_err(|e| tiny_core::error::AppError::Internal(e.into()))?;
        }
    }
    let today = crate::clock::today();
    // Drafts that got a number before ADR 26 keep it.
    let number = match current.number.clone() {
        Some(n) => n,
        None if current.is_credit_note() => next_credit_note_number(&mut tx, today.year()).await?,
        None => next_invoice_number(&mut tx, today.year()).await?,
    };
    sqlx::query(
        "UPDATE invoices SET status = 'sent', number = ?1, issued_at = COALESCE(issued_at, ?2), snapshot = ?3
         WHERE id = ?4 AND status = 'draft'",
    )
    .bind(number)
    .bind(today.to_string())
    .bind(snapshot)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if let Some(original) = current.corrects_id.filter(|_| current.is_credit_note()) {
        refresh_status(&mut tx, original).await?;
    }
    tx.commit().await?;
    Ok(get_invoice(pool, id).await?)
}

/// Move an invoice along ADR 26's one-way rules (not `draft → sent`,
/// which is issuing).
pub async fn set_invoice_status(pool: &SqlitePool, id: i64, to: &str) -> crate::invoices::Outcome<Invoice> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let current = sqlx::query_as::<_, Invoice>("SELECT * FROM invoices WHERE id = ?1").bind(id).fetch_one(&mut *tx).await?;
    current.validate_status(to)?;
    sqlx::query("UPDATE invoices SET status = ?1 WHERE id = ?2 AND status = ?3")
        .bind(to)
        .bind(id)
        .bind(&current.status)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(get_invoice(pool, id).await?)
}

/// Delete a draft (ADR 15). `false` when nothing was deleted: the
/// invoice is gone or is no longer a draft (issued or cancelled since
/// the caller read it), and then it stays.
pub async fn delete_invoice(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("DELETE FROM invoices WHERE id = ?1 AND status = 'draft'").bind(id).execute(pool).await?;
    Ok(done.rows_affected() > 0)
}

/// Cancel a draft. It never became a document, so it lets go of its
/// order: the order can be invoiced again. `false` when the invoice is
/// no longer a draft.
pub async fn cancel_draft(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("UPDATE invoices SET status = 'cancelled', order_id = NULL WHERE id = ?1 AND status = 'draft'")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}

// ---- Credit notes and payments (plan B11, B12, B18–B21) ----

pub(crate) type Tx<'a> = sqlx::Transaction<'a, sqlx::Sqlite>;

/// Take the next credit note number of `year` inside `tx`:
/// `GS-2027-0001` (plan B17), counted apart from invoices.
async fn next_credit_note_number(tx: &mut Tx<'_>, year: i16) -> Result<String, sqlx::Error> {
    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO credit_note_counters (year, last_number) VALUES (?1, 1)
         ON CONFLICT(year) DO UPDATE SET last_number = last_number + 1
         RETURNING last_number",
    )
    .bind(year)
    .fetch_one(&mut **tx)
    .await?;
    Ok(format!("GS-{year}-{seq:04}"))
}

pub(crate) async fn lines_of(tx: &mut Tx<'_>, invoice_id: i64) -> Result<Vec<InvoiceLine>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM invoice_lines WHERE invoice_id = ?1 ORDER BY position, id").bind(invoice_id).fetch_all(&mut **tx).await
}

/// The lines of an invoice's issued credit notes.
async fn issued_credit_lines(tx: &mut Tx<'_>, invoice_id: i64) -> Result<Vec<InvoiceLine>, sqlx::Error> {
    sqlx::query_as(
        "SELECT l.* FROM invoice_lines l JOIN invoices c ON c.id = l.invoice_id
         WHERE c.corrects_id = ?1 AND c.kind = 'credit_note' AND c.status <> 'draft'
         ORDER BY c.id, l.position",
    )
    .bind(invoice_id)
    .fetch_all(&mut **tx)
    .await
}

/// The tax groups of an invoice's issued credit notes, as issued.
async fn credited_groups(conn: &mut sqlx::SqliteConnection, invoice_id: i64) -> Result<Vec<tiny_orders_api::TaxGroup>, sqlx::Error> {
    let issued: Vec<Invoice> =
        sqlx::query_as("SELECT * FROM invoices WHERE corrects_id = ?1 AND kind = 'credit_note' AND status <> 'draft' ORDER BY id")
            .bind(invoice_id)
            .fetch_all(&mut *conn)
            .await?;
    let mut groups = Vec::new();
    for credit in issued {
        let lines: Vec<InvoiceLine> =
            sqlx::query_as("SELECT * FROM invoice_lines WHERE invoice_id = ?1").bind(credit.id).fetch_all(&mut *conn).await?;
        groups.extend(crate::crm::issued_totals(&credit, &lines).groups);
    }
    Ok(groups)
}

/// The totals to show for a stored invoice or credit note. A credit
/// note draft counts what was credited before it, as issuing will.
pub async fn document_totals(pool: &SqlitePool, invoice: &Invoice, lines: &[InvoiceLine]) -> Result<Totals, sqlx::Error> {
    match invoice.corrects_id.filter(|_| invoice.is_credit_note() && invoice.status == "draft") {
        Some(original) => {
            let mut conn = pool.acquire().await?;
            Ok(tiny_orders_api::credit_totals(&credited_groups(&mut conn, original).await?, lines))
        }
        None => Ok(crate::crm::issued_totals(invoice, lines)),
    }
}

pub(crate) async fn balance_in(tx: &mut Tx<'_>, invoice: &Invoice) -> Result<Balance, sqlx::Error> {
    let (credited, paid): (i64, i64) = sqlx::query_as("SELECT credited_cents, paid_cents FROM invoice_balances WHERE invoice_id = ?1")
        .bind(invoice.id)
        .fetch_optional(&mut **tx)
        .await?
        .unwrap_or((0, 0));
    Ok(Balance::new(invoice.amount_cents, credited, paid))
}

/// An issued invoice's balance; `None` for drafts and credit notes.
pub async fn balance(pool: &SqlitePool, invoice: &Invoice) -> Result<Option<Balance>, sqlx::Error> {
    if invoice.is_credit_note() || invoice.status == "draft" {
        return Ok(None);
    }
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let b = balance_in(&mut tx, invoice).await?;
    tx.commit().await?;
    Ok(Some(b))
}

/// The open amounts of issued invoices, by id (for lists).
pub async fn open_amounts(pool: &SqlitePool, ids: &[i64]) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!(
        "SELECT i.id, i.amount_cents - b.credited_cents - b.paid_cents FROM invoices i
         JOIN invoice_balances b ON b.invoice_id = i.id
         WHERE i.status <> 'draft' AND i.id IN ({placeholders})"
    );
    let mut q = sqlx::query_as::<_, (i64, i64)>(sqlx::AssertSqlSafe(sql));
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.fetch_all(pool).await?.into_iter().collect())
}

/// Sets an issued invoice's status from its balance (B19), after a
/// credit note or a payment. Invoices cancelled before credit notes
/// existed stay cancelled.
async fn refresh_status(tx: &mut Tx<'_>, invoice_id: i64) -> Result<(), sqlx::Error> {
    let inv: Invoice = sqlx::query_as("SELECT * FROM invoices WHERE id = ?1").bind(invoice_id).fetch_one(&mut **tx).await?;
    if inv.is_credit_note() || inv.status == "draft" {
        return Ok(());
    }
    let b = balance_in(tx, &inv).await?;
    if inv.status == "cancelled" && b.credited_cents == 0 {
        return Ok(());
    }
    let to = b.status(inv.amount_cents);
    if to != inv.status {
        sqlx::query("UPDATE invoices SET status = ?1 WHERE id = ?2").bind(to).bind(invoice_id).execute(&mut **tx).await?;
        tracing::info!(target: "audit", log = "audit", event = "invoice.status_changed", invoice = invoice_id, status = to);
    }
    Ok(())
}

/// Numbers of some invoices, by id (`None` for drafts).
pub async fn invoice_numbers(pool: &SqlitePool, ids: &[i64]) -> Result<std::collections::HashMap<i64, Option<String>>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!("SELECT id, number FROM invoices WHERE id IN ({placeholders})");
    let mut q = sqlx::query_as::<_, (i64, Option<String>)>(sqlx::AssertSqlSafe(sql));
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.fetch_all(pool).await?.into_iter().collect())
}

/// The credit notes of an invoice, drafts included, oldest first.
pub async fn credit_notes_of(pool: &SqlitePool, invoice_id: i64) -> Result<Vec<Invoice>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM invoices WHERE corrects_id = ?1 AND kind = 'credit_note' ORDER BY id")
        .bind(invoice_id)
        .fetch_all(pool)
        .await
}

/// A credit note draft for `invoice` (B18): its recipient, currency,
/// tax case and service period, and a copy of its lines, due on the
/// day it is made. The caller checked `check_can_credit`.
pub async fn create_credit_note(pool: &SqlitePool, invoice: &Invoice) -> Result<Invoice, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let id = sqlx::query(
        "INSERT INTO invoices (kind, corrects_id, crm_company_id, crm_contact_id, currency, tax_case, service_from,
                               service_to, due_date, net_cents, tax_cents, amount_cents)
         VALUES ('credit_note', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )
    .bind(invoice.id)
    .bind(invoice.crm_company_id)
    .bind(invoice.crm_contact_id)
    .bind(&invoice.currency)
    .bind(&invoice.tax_case)
    .bind(&invoice.service_from)
    .bind(&invoice.service_to)
    .bind(crate::clock::today().to_string())
    .bind(invoice.net_cents)
    .bind(invoice.tax_cents)
    .bind(invoice.amount_cents)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    sqlx::query(
        "INSERT INTO invoice_lines (invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category,
                                    tax_rate_bp, exemption_reason, source_kind, source_ids, net_cents, service_type_id, rate_id)
         SELECT ?1, position, text, quantity_milli, unit, unit_price_cents, tax_category, tax_rate_bp,
                exemption_reason, source_kind, source_ids, net_cents, service_type_id, rate_id
         FROM invoice_lines WHERE invoice_id = ?2 ORDER BY position, id",
    )
    .bind(id)
    .bind(invoice.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    get_invoice(pool, id).await
}

pub async fn payments(pool: &SqlitePool, invoice_id: i64) -> Result<Vec<Payment>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM invoice_payments WHERE invoice_id = ?1 ORDER BY paid_on, id").bind(invoice_id).fetch_all(pool).await
}

/// Record a payment or refund (B12, B21) and move the status along.
pub async fn record_payment(pool: &SqlitePool, invoice_id: i64, input: &RecordPayment, by: &str) -> crate::invoices::Outcome<Payment> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let payment = record_payment_in(&mut tx, invoice_id, input, by).await?;
    tx.commit().await?;
    Ok(payment)
}

/// [`record_payment`] as part of a larger write (bank matching).
pub(crate) async fn record_payment_in(
    tx: &mut Tx<'_>,
    invoice_id: i64,
    input: &RecordPayment,
    by: &str,
) -> crate::invoices::Outcome<Payment> {
    let inv: Invoice = sqlx::query_as("SELECT * FROM invoices WHERE id = ?1").bind(invoice_id).fetch_one(&mut **tx).await?;
    let b = balance_in(tx, &inv).await?;
    tiny_orders_api::check_payment(&inv, &b, input.amount_cents)?;
    let payment: Payment = sqlx::query_as(
        "INSERT INTO invoice_payments (invoice_id, paid_on, amount_cents, note, created_by) VALUES (?1, ?2, ?3, ?4, ?5)
         RETURNING *",
    )
    .bind(invoice_id)
    .bind(&input.paid_on)
    .bind(input.amount_cents)
    .bind(input.note.trim())
    .bind(by)
    .fetch_one(&mut **tx)
    .await?;
    refresh_status(tx, invoice_id).await?;
    Ok(payment)
}

/// Delete a payment entered by mistake (B19); `RowNotFound` when it
/// isn't one of this invoice's.
pub async fn delete_payment(pool: &SqlitePool, invoice_id: i64, payment_id: i64) -> Result<Payment, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let payment = delete_payment_in(&mut tx, invoice_id, payment_id).await?;
    tx.commit().await?;
    Ok(payment)
}

/// [`delete_payment`] as part of a larger write (bank matching).
pub(crate) async fn delete_payment_in(tx: &mut Tx<'_>, invoice_id: i64, payment_id: i64) -> Result<Payment, sqlx::Error> {
    let payment: Payment = sqlx::query_as("DELETE FROM invoice_payments WHERE id = ?1 AND invoice_id = ?2 RETURNING *")
        .bind(payment_id)
        .bind(invoice_id)
        .fetch_one(&mut **tx)
        .await?;
    refresh_status(tx, invoice_id).await?;
    Ok(payment)
}

// ---- Seller settings (ADR 40) ----

pub async fn invoice_sends(pool: &SqlitePool, invoice_id: i64) -> Result<Vec<InvoiceSend>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM invoice_sends WHERE invoice_id = ? ORDER BY id").bind(invoice_id).fetch_all(pool).await
}

pub async fn record_send(
    pool: &SqlitePool,
    invoice_id: i64,
    to: &str,
    with_xml: bool,
    result: &Result<String, String>,
    by: &str,
    reminder_level: i64,
) -> Result<InvoiceSend, sqlx::Error> {
    let (ok, message_id, error) = match result {
        Ok(id) => (true, id.as_str(), ""),
        Err(e) => (false, "", e.as_str()),
    };
    sqlx::query_as(
        "INSERT INTO invoice_sends (invoice_id, to_email, with_xml, ok, message_id, error, sent_by, reminder_level)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(invoice_id)
    .bind(to)
    .bind(with_xml)
    .bind(ok)
    .bind(message_id)
    .bind(error)
    .bind(by)
    .bind(reminder_level)
    .fetch_one(pool)
    .await
}

/// Claim a reminder level of an invoice before its mail is sent.
/// `false`: another request holds it or has sent it. A claim older
/// than ten minutes with no sent mail behind it was left by a process
/// that died between claiming and logging, and is taken over.
pub async fn claim_reminder(pool: &SqlitePool, invoice_id: i64, level: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO invoice_reminder_claims (invoice_id, level) VALUES (?1, ?2)
         ON CONFLICT(invoice_id, level) DO UPDATE SET claimed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE invoice_reminder_claims.claimed_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-10 minutes')
           AND NOT EXISTS (SELECT 1 FROM invoice_sends s
                           WHERE s.invoice_id = ?1 AND s.reminder_level = ?2 AND s.ok = 1)",
    )
    .bind(invoice_id)
    .bind(level)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Give a claimed level back after its mail failed, so it can be tried
/// again.
pub async fn release_reminder(pool: &SqlitePool, invoice_id: i64, level: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM invoice_reminder_claims WHERE invoice_id = ?1 AND level = ?2")
        .bind(invoice_id)
        .bind(level)
        .execute(pool)
        .await?;
    Ok(())
}

/// Issued invoices (not credit notes) due before `today` with an open
/// amount, the oldest due first.
pub async fn overdue_invoices(pool: &SqlitePool, today: &str) -> Result<Vec<Invoice>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.* FROM invoices i JOIN invoice_balances b ON b.invoice_id = i.id
         WHERE i.kind = 'invoice' AND i.status = 'sent' AND i.due_date < ?1
           AND i.amount_cents - b.credited_cents - b.paid_cents > 0
         ORDER BY i.due_date, i.id",
    )
    .bind(today)
    .fetch_all(pool)
    .await
}

/// Issued invoices with an open amount that are due in a window, both
/// days included.
pub async fn invoices_due(pool: &SqlitePool, from: &str, to: &str) -> Result<Vec<Invoice>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.* FROM invoices i JOIN invoice_balances b ON b.invoice_id = i.id
         WHERE i.kind = 'invoice' AND i.status = 'sent' AND i.due_date BETWEEN ?1 AND ?2
           AND i.amount_cents - b.credited_cents - b.paid_cents > 0
         ORDER BY i.due_date, i.id",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await
}

/// The highest reminder level sent successfully per invoice, and when.
pub async fn reminder_levels(pool: &SqlitePool, ids: &[i64]) -> Result<std::collections::HashMap<i64, (i64, String)>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!(
        "SELECT invoice_id, reminder_level, MAX(sent_at) FROM invoice_sends s
         WHERE ok = 1 AND reminder_level > 0 AND invoice_id IN ({placeholders})
           AND reminder_level = (SELECT MAX(reminder_level) FROM invoice_sends t
                                 WHERE t.invoice_id = s.invoice_id AND t.ok = 1)
         GROUP BY invoice_id, reminder_level"
    );
    let mut q = sqlx::query_as::<_, (i64, i64, String)>(sqlx::AssertSqlSafe(sql));
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.fetch_all(pool).await?.into_iter().map(|(id, level, at)| (id, (level, at))).collect())
}

/// Keeps a logo for issued invoices under its content hash; returns
/// the version. The same image is stored once.
pub async fn keep_invoice_logo(pool: &SqlitePool, content_type: &str, data: &[u8]) -> Result<String, sqlx::Error> {
    use sha2::{Digest, Sha256};
    let version: String = Sha256::digest(data).iter().take(8).map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT OR IGNORE INTO invoice_logos (version, content_type, data) VALUES (?, ?, ?)")
        .bind(&version)
        .bind(content_type)
        .bind(data)
        .execute(pool)
        .await?;
    Ok(version)
}

/// A kept logo: content type and bytes.
pub async fn invoice_logo(pool: &SqlitePool, version: &str) -> Result<Option<(String, Vec<u8>)>, sqlx::Error> {
    sqlx::query_as("SELECT content_type, data FROM invoice_logos WHERE version = ?").bind(version).fetch_optional(pool).await
}

pub async fn get_seller(pool: &SqlitePool) -> Result<Seller, sqlx::Error> {
    sqlx::query_as::<_, Seller>("SELECT * FROM seller_settings WHERE id = 1").fetch_one(pool).await
}

pub async fn save_seller(pool: &SqlitePool, s: &Seller) -> Result<Seller, sqlx::Error> {
    sqlx::query(
        "UPDATE seller_settings SET name = ?1, street = ?2, postcode = ?3, city = ?4, country = ?5, vat_id = ?6,
                tax_number = ?7, email = ?8, phone = ?9, account_holder = ?10, iban = ?11, bic = ?12,
                payment_terms_days = ?13, footer = ?14, small_business = ?15, send_mailbox_id = ?16,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = 1",
    )
    .bind(&s.name)
    .bind(&s.street)
    .bind(&s.postcode)
    .bind(&s.city)
    .bind(&s.country)
    .bind(&s.vat_id)
    .bind(&s.tax_number)
    .bind(&s.email)
    .bind(&s.phone)
    .bind(&s.account_holder)
    .bind(&s.iban)
    .bind(&s.bic)
    .bind(s.payment_terms_days)
    .bind(&s.footer)
    .bind(s.small_business)
    .bind(s.send_mailbox_id)
    .execute(pool)
    .await?;
    get_seller(pool).await
}

/// What new quotes start with; kept with the seller settings.
pub async fn quote_defaults(pool: &SqlitePool) -> Result<QuoteDefaults, sqlx::Error> {
    sqlx::query_as("SELECT quote_valid_days, quote_text_before, quote_text_after FROM seller_settings WHERE id = 1").fetch_one(pool).await
}

pub async fn save_quote_defaults(pool: &SqlitePool, d: &QuoteDefaults) -> Result<QuoteDefaults, sqlx::Error> {
    sqlx::query(
        "UPDATE seller_settings SET quote_valid_days = ?1, quote_text_before = ?2, quote_text_after = ?3,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = 1",
    )
    .bind(d.quote_valid_days)
    .bind(&d.quote_text_before)
    .bind(&d.quote_text_after)
    .execute(pool)
    .await?;
    quote_defaults(pool).await
}

// ---- Stats ----

pub async fn stats(pool: &SqlitePool) -> Result<Stats, sqlx::Error> {
    // No orders in an org without them (ADR 97).
    let has_orders = tiny_core::features::on("orders.sources");
    let orders_total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders WHERE ?1").bind(has_orders).fetch_one(pool).await?;
    // Totals are grouped by currency (ADR 15): summing cents across
    // currencies would produce meaningless numbers.
    let revenue: Vec<CurrencyAmount> = sqlx::query_as(
        "SELECT currency, SUM(total_cents) AS cents FROM orders
         WHERE status = 'completed' AND ?1 GROUP BY currency ORDER BY currency",
    )
    .bind(has_orders)
    .fetch_all(pool)
    .await?;
    let invoices_open: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM invoices WHERE kind = 'invoice' AND status IN ('draft','sent')").fetch_one(pool).await?;
    // Each invoice has its own currency (ADR 39). Outstanding is what
    // issued invoices still have open (plan B12); drafts aren't owed.
    let outstanding: Vec<CurrencyAmount> = sqlx::query_as(
        "SELECT i.currency, SUM(i.amount_cents - b.credited_cents - b.paid_cents) AS cents
         FROM invoices i JOIN invoice_balances b ON b.invoice_id = i.id
         WHERE i.status = 'sent'
         GROUP BY i.currency ORDER BY i.currency",
    )
    .fetch_all(pool)
    .await?;
    Ok(Stats { orders_total, revenue, invoices_open, outstanding })
}

// ---- Order sources (ADR 18) ----

/// Database row for an order source. The fetch token is stored but
/// never exposed via the API — the public type carries only
/// `has_fetch_token`. `ingest_token` holds the token's hash
/// ([`stored_ingest_token`]), never the token.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OrderSourceRow {
    pub id: i64,
    pub name: String,
    pub base_url: String,
    pub fetch_token: String,
    pub mode: String,
    pub ingest_token: String,
    pub enabled: bool,
    pub created_at: String,
}

impl OrderSourceRow {
    /// Map to the public API type (fetch token reduced to a bool,
    /// ingest token omitted — see [`Self::to_api_with_ingest_token`]).
    pub fn to_api(&self) -> OrderSource {
        OrderSource {
            id: self.id,
            name: self.name.clone(),
            base_url: self.base_url.clone(),
            has_fetch_token: !self.fetch_token.is_empty(),
            mode: self.mode.clone(),
            ingest_token: None,
            enabled: self.enabled,
            created_at: self.created_at.clone(),
        }
    }

    /// The API type including the ingest token — only for the create
    /// and rotate responses, the one time anyone receives it.
    pub fn to_api_with_ingest_token(&self, token: &str) -> OrderSource {
        OrderSource { ingest_token: Some(token.to_string()), ..self.to_api() }
    }

    /// Whether `token` is this source's ingest token.
    pub fn ingest_token_matches(&self, token: &str) -> bool {
        ingest_hash_matches(&self.ingest_token, token)
    }

    pub fn can_fetch(&self) -> bool {
        self.mode != tiny_orders_api::SOURCE_MODE_PUSH
    }

    pub fn can_push(&self) -> bool {
        self.mode != tiny_orders_api::SOURCE_MODE_FETCH
    }
}

/// Generate a new ingest token (32 random bytes, hex).
pub fn new_ingest_token() -> String {
    tiny_core::web::random_token()
}

/// What `order_sources.ingest_token` holds: the token's SHA-256, so the
/// database (and a backup of it) lets nobody push orders. The token is
/// 256 random bits, so a plain hash is enough. The prefix tells it from
/// a plain token of an earlier release.
pub fn stored_ingest_token(token: &str) -> String {
    use sha2::{Digest, Sha256};
    let hex: String = Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    format!("{INGEST_HASH_PREFIX}{hex}")
}

const INGEST_HASH_PREFIX: &str = "sha256:";

/// Whether `token` hashes to `stored`, compared in constant time. A
/// value that is no hash (a row not yet rehashed) matches nothing.
pub fn ingest_hash_matches(stored: &str, token: &str) -> bool {
    let known = stored.starts_with(INGEST_HASH_PREFIX);
    let same = tiny_core::security::ct_eq(&stored_ingest_token(token), stored);
    known && same && !token.is_empty()
}

/// Hash the ingest tokens an earlier release stored as they are; run at
/// startup (SQLite has no SHA-256 for a migration to use). The tokens
/// keep working. Returns how many there were.
pub async fn hash_plain_ingest_tokens(pool: &SqlitePool) -> Result<usize, sqlx::Error> {
    let plain: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, ingest_token FROM order_sources WHERE ingest_token NOT LIKE 'sha256:%'").fetch_all(pool).await?;
    for (id, token) in &plain {
        sqlx::query("UPDATE order_sources SET ingest_token = ?1 WHERE id = ?2 AND ingest_token = ?3")
            .bind(stored_ingest_token(token))
            .bind(id)
            .bind(token)
            .execute(pool)
            .await?;
    }
    Ok(plain.len())
}

pub async fn list_sources(pool: &SqlitePool) -> Result<Vec<OrderSourceRow>, sqlx::Error> {
    sqlx::query_as::<_, OrderSourceRow>("SELECT * FROM order_sources ORDER BY id").fetch_all(pool).await
}

pub async fn get_source(pool: &SqlitePool, id: i64) -> Result<OrderSourceRow, sqlx::Error> {
    sqlx::query_as::<_, OrderSourceRow>("SELECT * FROM order_sources WHERE id = ?1").bind(id).fetch_one(pool).await
}

/// Create a source. The answer is the only place its ingest token
/// appears.
pub async fn create_source(
    pool: &SqlitePool,
    name: &str,
    base_url: &str,
    fetch_token: &str,
    mode: &str,
    enabled: bool,
) -> Result<(OrderSourceRow, String), sqlx::Error> {
    let token = new_ingest_token();
    let r = sqlx::query(
        "INSERT INTO order_sources (name, base_url, fetch_token, mode, ingest_token, enabled)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(name.trim())
    .bind(base_url.trim().trim_end_matches('/'))
    .bind(fetch_token)
    .bind(mode)
    .bind(stored_ingest_token(&token))
    .bind(enabled)
    .execute(pool)
    .await?;
    Ok((get_source(pool, r.last_insert_rowid()).await?, token))
}

/// Update a source. `fetch_token: None` keeps the stored token
/// (write-only field semantics, ADR 18).
pub async fn update_source(
    pool: &SqlitePool,
    id: i64,
    name: &str,
    base_url: &str,
    fetch_token: Option<&str>,
    mode: &str,
    enabled: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE order_sources SET name = ?1, base_url = ?2,
            fetch_token = COALESCE(?3, fetch_token), mode = ?4, enabled = ?5
         WHERE id = ?6",
    )
    .bind(name.trim())
    .bind(base_url.trim().trim_end_matches('/'))
    .bind(fetch_token)
    .bind(mode)
    .bind(enabled)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Replace a source's ingest token; the old one stops working at once.
/// The answer is the only place the new one appears.
pub async fn rotate_ingest_token(pool: &SqlitePool, id: i64) -> Result<(OrderSourceRow, String), sqlx::Error> {
    let token = new_ingest_token();
    sqlx::query("UPDATE order_sources SET ingest_token = ?1 WHERE id = ?2")
        .bind(stored_ingest_token(&token))
        .bind(id)
        .execute(pool)
        .await?;
    Ok((get_source(pool, id).await?, token))
}

pub async fn delete_source(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM order_sources WHERE id = ?1").bind(id).execute(pool).await?;
    Ok(())
}
