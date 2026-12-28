//! SQL for tiny-books' database. Reads take a [`Person`] and return only
//! what they may see.

use std::collections::HashMap;

use sqlx::{AssertSqlSafe, FromRow, QueryBuilder, Sqlite, SqliteConnection, SqlitePool};
use tiny_books_api::*;

use crate::access::Person;
use crate::einvoice::Found;

const COLS: &str = "r.id, r.state, r.revision, r.supplier, r.supplier_vat_id, r.number, r.receipt_date, r.service_from, r.service_to, \
     r.currency, r.total_cents, r.booked_cents, r.tax_case, r.category_id, r.project_id, r.note, r.source, r.file_id, r.file_name, \
     r.content_type, r.file_size, r.sha256, r.file_locked_at, r.uploaded_by_id, r.uploaded_by, r.created_at, r.checked_by, r.checked_at, \
     r.einvoice";

#[derive(FromRow)]
struct Row {
    id: i64,
    state: String,
    revision: i64,
    supplier: String,
    supplier_vat_id: String,
    number: String,
    receipt_date: Option<String>,
    service_from: Option<String>,
    service_to: Option<String>,
    currency: String,
    total_cents: Option<i64>,
    booked_cents: Option<i64>,
    tax_case: String,
    category_id: Option<i64>,
    project_id: Option<i64>,
    note: String,
    source: String,
    file_id: Option<i64>,
    file_name: String,
    content_type: String,
    file_size: i64,
    sha256: String,
    file_locked_at: Option<String>,
    uploaded_by_id: Option<i64>,
    uploaded_by: String,
    created_at: String,
    checked_by: String,
    checked_at: Option<String>,
    einvoice: String,
}

impl From<Row> for Receipt {
    fn from(r: Row) -> Self {
        Receipt {
            id: r.id,
            state: r.state,
            revision: r.revision,
            supplier: r.supplier,
            supplier_vat_id: r.supplier_vat_id,
            number: r.number,
            receipt_date: r.receipt_date,
            service_from: r.service_from,
            service_to: r.service_to,
            currency: r.currency,
            total_cents: r.total_cents,
            booked_cents: r.booked_cents,
            tax_case: r.tax_case,
            category_id: r.category_id,
            project_id: r.project_id,
            note: r.note,
            source: r.source,
            file_id: r.file_id,
            file_name: r.file_name,
            content_type: r.content_type,
            file_size: r.file_size,
            sha256: r.sha256,
            file_locked: r.file_locked_at.is_some(),
            uploaded_by_id: r.uploaded_by_id,
            uploaded_by: r.uploaded_by,
            created_at: r.created_at,
            checked_by: r.checked_by,
            checked_at: r.checked_at,
            einvoice: r.einvoice,
            handed_over_at: None,
            changed_since_handover: false,
            taxes: Vec::new(),
            payments: Vec::new(),
            paid_cents: 0,
            duplicates: Vec::new(),
        }
    }
}

/// Letters and digits in lower case: "Müller GmbH" and "MÜLLER  gmbh"
/// are one supplier, "RE-2027/001" and "RE 2027 001" one number.
pub fn key(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

// ---- Reading ----

/// The receipt with its amounts, payments and duplicates; `RowNotFound`
/// when it isn't there or `who` may not see it.
pub async fn get(conn: &mut SqliteConnection, who: &Person, id: i64) -> Result<Receipt, sqlx::Error> {
    let sql = format!("SELECT {COLS} FROM receipts r WHERE r.id = ? AND {}", who.sql("r"));
    let row: Row = sqlx::query_as(AssertSqlSafe(sql)).bind(id).fetch_one(&mut *conn).await?;
    let mut receipts = vec![row.into()];
    fill(conn, who, &mut receipts).await?;
    receipts.pop().ok_or(sqlx::Error::RowNotFound)
}

/// Taxes, payments and duplicates of these receipts.
async fn fill(conn: &mut SqliteConnection, who: &Person, receipts: &mut [Receipt]) -> Result<(), sqlx::Error> {
    let ids = serde_json::to_string(&receipts.iter().map(|r| r.id).collect::<Vec<_>>()).unwrap_or_default();
    let mut at: HashMap<i64, &mut Receipt> = receipts.iter_mut().map(|r| (r.id, r)).collect();
    let taxes: Vec<(i64, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT receipt_id, rate_bp, net_cents, tax_cents, gross_cents FROM receipt_taxes
         WHERE receipt_id IN (SELECT value FROM json_each(?)) ORDER BY receipt_id, position",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    for (id, rate_bp, net_cents, tax_cents, gross_cents) in taxes {
        if let Some(r) = at.get_mut(&id) {
            r.taxes.push(TaxLine { rate_bp, net_cents, tax_cents, gross_cents });
        }
    }
    let payments: Vec<(i64, i64, String, i64, bool)> = sqlx::query_as(
        "SELECT receipt_id, id, paid_on, amount_cents, transaction_id IS NOT NULL FROM receipt_payments
         WHERE receipt_id IN (SELECT value FROM json_each(?)) ORDER BY receipt_id, paid_on, id",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    for (receipt, id, paid_on, amount_cents, from_bank) in payments {
        if let Some(r) = at.get_mut(&receipt) {
            r.paid_cents += amount_cents;
            // Where money went from is not for the tax adviser (ADR 98).
            r.payments.push(Payment { id, paid_on, amount_cents, from_bank: from_bank && !who.adviser });
        }
    }
    // SQLite takes the other columns from the row with the maximum.
    let handed: Vec<(i64, i64, i64, String)> = sqlx::query_as(
        "SELECT p.receipt_id, MAX(p.handover_id), p.revision, h.created_at FROM handover_receipts p
         JOIN handovers h ON h.id = p.handover_id
         WHERE p.receipt_id IN (SELECT value FROM json_each(?)) GROUP BY p.receipt_id",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    for (id, _, revision, created_at) in handed {
        if let Some(r) = at.get_mut(&id) {
            r.changed_since_handover = r.revision > revision;
            r.handed_over_at = Some(created_at);
        }
    }
    // Two index searches instead of one OR. One set aside is no rival.
    let rival =
        format!("b.id <> a.id AND a.state <> 'set_aside' AND b.state <> 'set_aside' AND b.file_id IS NOT NULL AND {}", who.sql("b"));
    let sql = format!(
        "SELECT a.id, b.id, b.supplier, b.number, b.receipt_date, 1 AS same_file FROM receipts a
         JOIN receipts b ON b.sha256 = a.sha256
         WHERE a.id IN (SELECT value FROM json_each(?1)) AND a.sha256 <> '' AND {rival}
         UNION ALL
         SELECT a.id, b.id, b.supplier, b.number, b.receipt_date, 0 FROM receipts a
         JOIN receipts b ON b.supplier_key = a.supplier_key AND b.number_key = a.number_key
         WHERE a.id IN (SELECT value FROM json_each(?1)) AND a.supplier_key <> '' AND a.number_key <> ''
             AND b.total_cents = a.total_cents AND b.currency = a.currency AND b.sha256 <> a.sha256 AND {rival}
         ORDER BY 1, 2"
    );
    type Pair = (i64, i64, String, String, Option<String>, bool);
    let pairs: Vec<Pair> = sqlx::query_as(AssertSqlSafe(sql)).bind(&ids).fetch_all(&mut *conn).await?;
    for (id, other, supplier, number, receipt_date, same_file) in pairs {
        if let Some(r) = at.get_mut(&id) {
            r.duplicates.push(Duplicate { id: other, supplier, number, receipt_date, same_file });
        }
    }
    Ok(())
}

fn filter(q: &mut QueryBuilder<Sqlite>, who: &Person, p: &ListParams) {
    // Without a file it is still being stored.
    q.push(format!(" WHERE r.file_id IS NOT NULL AND {}", who.sql("r")));
    if let Some(state) = &p.state {
        q.push(" AND r.state = ").push_bind(state.clone());
    }
    if let Some(month) = &p.month {
        q.push(" AND substr(r.receipt_date, 1, 7) = ").push_bind(month.clone());
    }
    if let Some(id) = p.category_id {
        q.push(" AND r.category_id = ").push_bind(id);
    }
    if let Some(id) = p.project_id {
        q.push(" AND r.project_id = ").push_bind(id);
    }
    for word in p.q.iter().flat_map(|q| q.split_whitespace()).take(8) {
        let pattern = format!("%{}%", word.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        q.push(" AND (r.supplier || ' ' || r.number || ' ' || r.note || ' ' || r.file_name) LIKE ").push_bind(pattern).push(" ESCAPE '\\'");
    }
}

/// The inbox in the order things came in, everything else newest first.
pub async fn list(pool: &SqlitePool, who: &Person, p: &ListParams) -> Result<ReceiptList, sqlx::Error> {
    let mut count = QueryBuilder::new("SELECT COUNT(*) FROM receipts r");
    filter(&mut count, who, p);
    let total: i64 = count.build_query_scalar().fetch_one(pool).await?;
    let mut q = QueryBuilder::new(format!("SELECT {COLS} FROM receipts r"));
    filter(&mut q, who, p);
    q.push(if p.state.as_deref() == Some(STATE_INBOX) {
        " ORDER BY r.id"
    } else {
        " ORDER BY COALESCE(r.receipt_date, substr(r.created_at, 1, 10)) DESC, r.id DESC"
    });
    q.push(" LIMIT ").push_bind(p.limit.unwrap_or(100).clamp(1, 200));
    q.push(" OFFSET ").push_bind(p.offset.unwrap_or(0).max(0));
    let mut conn = pool.acquire().await?;
    let rows: Vec<Row> = q.build_query_as().fetch_all(&mut *conn).await?;
    let mut receipts: Vec<Receipt> = rows.into_iter().map(Receipt::from).collect();
    fill(&mut conn, who, &mut receipts).await?;
    Ok(ReceiptList { receipts, total })
}

/// How many match in each state, whatever state `p` asks for.
pub async fn counts(pool: &SqlitePool, who: &Person, p: &ListParams) -> Result<HashMap<String, i64>, sqlx::Error> {
    let mut q = QueryBuilder::new("SELECT r.state, COUNT(*) FROM receipts r");
    filter(&mut q, who, &ListParams { state: None, ..p.clone() });
    q.push(" GROUP BY r.state");
    let rows: Vec<(String, i64)> = q.build_query_as().fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

/// The months (`YYYY-MM`) receipts in `state` are from, newest first.
pub async fn months(pool: &SqlitePool, who: &Person, state: &str) -> Result<Vec<String>, sqlx::Error> {
    let sql = format!(
        "SELECT DISTINCT substr(r.receipt_date, 1, 7) FROM receipts r
         WHERE r.receipt_date IS NOT NULL AND r.file_id IS NOT NULL AND r.state = ? AND {} ORDER BY 1 DESC LIMIT 120",
        who.sql("r")
    );
    sqlx::query_scalar(AssertSqlSafe(sql)).bind(state).fetch_all(pool).await
}

/// The next one waiting to be checked after `id`, else the first.
pub async fn next_in_inbox(pool: &SqlitePool, who: &Person, id: i64) -> Result<Option<i64>, sqlx::Error> {
    let sql = format!(
        "SELECT r.id FROM receipts r WHERE r.state = 'inbox' AND r.file_id IS NOT NULL AND r.id <> ?1 AND {}
         ORDER BY r.id < ?1, r.id LIMIT 1",
        who.sql("r")
    );
    sqlx::query_scalar(AssertSqlSafe(sql)).bind(id).fetch_optional(pool).await
}

/// Names used before, the most frequent first, to pick from.
pub async fn suppliers(pool: &SqlitePool, who: &Person) -> Result<Vec<String>, sqlx::Error> {
    let sql = format!(
        "SELECT r.supplier FROM receipts r WHERE r.supplier <> '' AND {} GROUP BY r.supplier_key ORDER BY COUNT(*) DESC, r.supplier LIMIT 300",
        who.sql("r")
    );
    sqlx::query_scalar(AssertSqlSafe(sql)).fetch_all(pool).await
}

// ---- Writing (inside a `begin_write` transaction, after `get`) ----

/// A row for a file that is about to be stored.
pub async fn insert(
    pool: &SqlitePool,
    who: &Person,
    name: &str,
    content_type: &str,
    currency: &str,
    mail: Option<i64>,
) -> Result<i64, sqlx::Error> {
    let sql = "INSERT INTO receipts (file_name, content_type, currency, uploaded_by_id, uploaded_by, source, mail_id) VALUES (?, ?, ?, ?, ?, ?, ?)";
    let q = sqlx::query(sql).bind(name).bind(content_type).bind(currency).bind(who.id).bind(&who.label);
    let q = q.bind(if mail.is_some() { "mail" } else { "upload" }).bind(mail);
    Ok(q.execute(pool).await?.last_insert_rowid())
}

/// What tiny-files keeps for the receipt.
pub struct Original<'a> {
    pub file_id: i64,
    pub name: &'a str,
    pub content_type: &'a str,
    pub size: i64,
    pub sha256: &'a str,
}

pub async fn set_file(conn: &mut SqliteConnection, id: i64, f: &Original<'_>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE receipts SET file_id = ?, file_name = ?, content_type = ?, file_size = ?, sha256 = ? WHERE id = ?")
        .bind(f.file_id)
        .bind(f.name)
        .bind(f.content_type)
        .bind(f.size)
        .bind(f.sha256)
        .bind(id)
        .execute(conn)
        .await?;
    Ok(())
}

/// What the original says as an e-invoice, in place of what was known.
pub async fn set_einvoice(conn: &mut SqliteConnection, id: i64, found: &Found) -> Result<(), sqlx::Error> {
    let (state, data) = match found {
        Found::Nothing => ("", None),
        Found::Unreadable => ("unreadable", None),
        Found::Invoice(i) => ("read", serde_json::to_string(i).ok()),
    };
    sqlx::query("UPDATE receipts SET einvoice = ? WHERE id = ?").bind(state).bind(id).execute(&mut *conn).await?;
    sqlx::query("DELETE FROM receipt_einvoices WHERE receipt_id = ?").bind(id).execute(&mut *conn).await?;
    if let Some(data) = data {
        sqlx::query("INSERT INTO receipt_einvoices (receipt_id, data) VALUES (?, ?)").bind(id).bind(data).execute(conn).await?;
    }
    Ok(())
}

/// What the e-invoice of a receipt says; the caller has read the receipt.
pub async fn einvoice(pool: &SqlitePool, id: i64) -> Result<Option<EInvoice>, sqlx::Error> {
    let sql = "SELECT data FROM receipt_einvoices WHERE receipt_id = ?";
    let data: Option<String> = sqlx::query_scalar(sql).bind(id).fetch_optional(pool).await?;
    Ok(data.and_then(|d| serde_json::from_str(&d).ok()))
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM receipts WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

/// Rows whose file never arrived because the process ended in between.
pub async fn delete_unfinished(pool: &SqlitePool) -> Result<u64, sqlx::Error> {
    let sql = "DELETE FROM receipts WHERE file_id IS NULL AND created_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-1 hour')";
    Ok(sqlx::query(sql).execute(pool).await?.rows_affected())
}

pub async fn save(conn: &mut SqliteConnection, id: i64, i: &ReceiptInput) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE receipts SET supplier = ?, supplier_key = ?, supplier_vat_id = ?, number = ?, number_key = ?, receipt_date = ?,
             service_from = ?, service_to = ?, currency = ?, total_cents = ?, booked_cents = ?, tax_case = ?, category_id = ?,
             project_id = ?, note = ? WHERE id = ?",
    )
    .bind(&i.supplier)
    .bind(key(&i.supplier))
    .bind(&i.supplier_vat_id)
    .bind(&i.number)
    .bind(key(&i.number))
    .bind(&i.receipt_date)
    .bind(&i.service_from)
    .bind(&i.service_to)
    .bind(&i.currency)
    .bind(i.total_cents)
    .bind(i.booked_cents)
    .bind(&i.tax_case)
    .bind(i.category_id)
    .bind(i.project_id)
    .bind(&i.note)
    .bind(id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM receipt_taxes WHERE receipt_id = ?").bind(id).execute(&mut *conn).await?;
    for (position, t) in i.taxes.iter().enumerate() {
        sqlx::query(
            "INSERT INTO receipt_taxes (receipt_id, position, rate_bp, net_cents, tax_cents, gross_cents) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(position as i64)
        .bind(t.rate_bp)
        .bind(t.net_cents)
        .bind(t.tax_cents)
        .bind(t.gross_cents)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// The original is locked in tiny-files; kept even if the check that
/// asked for it doesn't come about.
pub async fn set_locked(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    let sql = "UPDATE receipts SET file_locked_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND file_locked_at IS NULL";
    sqlx::query(sql).bind(id).execute(pool).await?;
    Ok(())
}

pub async fn set_state(conn: &mut SqliteConnection, id: i64, state: &str, checked_by: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE receipts SET state = ?1, checked_by = COALESCE(?2, ''),
             checked_at = CASE WHEN ?2 IS NULL THEN NULL ELSE strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END WHERE id = ?3",
    )
    .bind(state)
    .bind(checked_by)
    .bind(id)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn insert_payment(conn: &mut SqliteConnection, id: i64, p: &NewPayment) -> Result<i64, sqlx::Error> {
    let sql = "INSERT INTO receipt_payments (receipt_id, paid_on, amount_cents) VALUES (?, ?, ?)";
    Ok(sqlx::query(sql).bind(id).bind(&p.paid_on).bind(p.amount_cents).execute(conn).await?.last_insert_rowid())
}

pub async fn delete_payment(conn: &mut SqliteConnection, id: i64, payment: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM receipt_payments WHERE receipt_id = ? AND id = ?").bind(id).bind(payment).execute(conn).await?;
    Ok(())
}

/// One entry of the history; every one counts the receipt's revision up.
pub async fn add_event(conn: &mut SqliteConnection, id: i64, by: &str, kind: &str, changes: &[Change]) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO receipt_events (receipt_id, by, kind, changes) VALUES (?, ?, ?, ?)")
        .bind(id)
        .bind(by)
        .bind(kind)
        .bind(serde_json::to_string(changes).unwrap_or_else(|_| "[]".into()))
        .execute(&mut *conn)
        .await?;
    sqlx::query("UPDATE receipts SET revision = revision + 1 WHERE id = ?").bind(id).execute(conn).await?;
    Ok(())
}

pub async fn events(pool: &SqlitePool, id: i64) -> Result<Vec<Event>, sqlx::Error> {
    let sql = "SELECT id, at, by, kind, changes FROM receipt_events WHERE receipt_id = ? ORDER BY id";
    let rows: Vec<(i64, String, String, String, String)> = sqlx::query_as(sql).bind(id).fetch_all(pool).await?;
    Ok(rows
        .into_iter()
        .map(|(id, at, by, kind, changes)| Event { id, at, by, kind, changes: serde_json::from_str(&changes).unwrap_or_default() })
        .collect())
}

// ---- Categories ----

const CATEGORY: &str = "SELECT id, key, name, archived_at IS NOT NULL FROM categories";

fn category((id, key, name, archived): (i64, Option<String>, String, bool)) -> Category {
    Category { id, key, name, archived }
}

pub async fn categories(pool: &SqlitePool) -> Result<Vec<Category>, sqlx::Error> {
    let rows = sqlx::query_as(AssertSqlSafe(format!("{CATEGORY} ORDER BY id"))).fetch_all(pool).await?;
    Ok(rows.into_iter().map(category).collect())
}

pub async fn get_category(conn: &mut SqliteConnection, id: i64) -> Result<Category, sqlx::Error> {
    sqlx::query_as(AssertSqlSafe(format!("{CATEGORY} WHERE id = ?"))).bind(id).fetch_one(conn).await.map(category)
}

pub async fn insert_category(pool: &SqlitePool, name: &str) -> Result<Category, sqlx::Error> {
    let id = sqlx::query("INSERT INTO categories (name) VALUES (?)").bind(name).execute(pool).await?.last_insert_rowid();
    get_category(&mut *pool.acquire().await?, id).await
}

pub async fn update_category(pool: &SqlitePool, id: i64, name: &str, archived: bool) -> Result<Category, sqlx::Error> {
    sqlx::query(
        "UPDATE categories SET name = ?, archived_at = CASE WHEN ? THEN COALESCE(archived_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) END
         WHERE id = ?",
    )
    .bind(name)
    .bind(archived)
    .bind(id)
    .execute(pool)
    .await?;
    get_category(&mut *pool.acquire().await?, id).await
}
