//! Bank matching (plan bank-matching.md): import a statement, suggest
//! which invoice each payment or refund belongs to, and record what a
//! person confirms.
//!
//! Names and purposes stay on the bank page: they go into no log, and
//! not into a payment's note, which every member can read (M10).

pub mod camt;
pub mod csv;
pub mod matching;

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tiny_core::error::AppResult;
use tiny_orders_api::{
    is_iban, BankImport, BankMatch, BankSuggestion, BankTransaction, Invoice, MatchShare, MatchTransaction, Payment, RecordPayment,
    ValidationError,
};

use crate::crm::Snapshot;
use crate::db;
use crate::invoices::Outcome;
use matching::{Action, Customer, Input, Inv, Manual, Suggestion, Tx};

/// One file; a year of a busy account is far smaller.
pub const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;

/// What is kept of a name and a purpose.
const MAX_NAME: usize = 200;
const MAX_PURPOSE: usize = 1_000;

/// Runs of whitespace and control characters as one space.
fn clean(s: &str) -> String {
    s.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

fn cut(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Without whitespace, in capitals: IBANs, and the fingerprint's text.
fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_uppercase).collect()
}

// ---- Import ----

fn fingerprint(account: &str, e: &camt::Entry) -> String {
    let mut hash = Sha256::new();
    let (date, cents) = (e.booked_on.to_string(), e.amount_cents.to_string());
    for part in [account, &date, &cents, &e.currency, &compact(&e.name), &compact(&e.purpose), &e.reference] {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether an entry is in the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    New,
    Known,
    /// A stored transaction that this file doesn't have has the same
    /// account, day and amount: probably this one, worded differently
    /// (CAMT and CSV of the same days, or other columns chosen).
    Similar,
}

/// Which [`Presence::Similar`] entries to import after all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Take {
    None,
    All,
    /// By their index in the statement.
    These(HashSet<usize>),
}

/// Names from two exports can be the same party: one is missing (or
/// was cleared), or they share a word.
fn names_agree(a: &str, b: &str) -> bool {
    let words = |s: &str| -> HashSet<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 3).map(str::to_string).collect()
    };
    a.is_empty() || b.is_empty() || matching::same_name(a, b) || !words(a).is_disjoint(&words(b))
}

/// Fingerprint, number among equals and presence of each entry that is
/// stored: incoming ones, and refunds that are owed or known. `None`
/// for other outgoing ones.
async fn compare(
    conn: &mut sqlx::SqliteConnection,
    statement: &camt::Statement,
    refunds: &Input,
) -> Result<Vec<Option<(String, i64, Presence)>>, sqlx::Error> {
    // The n-th that looks like this in the file is the n-th stored one.
    let mut seen: HashMap<String, i64> = HashMap::new();
    let mut out: Vec<Option<(String, i64, Presence)>> = statement
        .entries
        .iter()
        .map(|e| {
            let print = fingerprint(&statement.account, e);
            let seq = *seen.entry(print.clone()).and_modify(|n| *n += 1).or_insert(1);
            Some((print, seq, Presence::New))
        })
        .collect();
    let days = || statement.entries.iter().map(|e| e.booked_on);
    let (Some(from), Some(to)) = (days().min(), days().max()) else {
        return Ok(out);
    };
    #[derive(sqlx::FromRow)]
    struct Stored {
        fingerprint: String,
        seq: i64,
        account: String,
        booked_on: String,
        amount_cents: i64,
        currency: String,
        payer_name: String,
        purpose: String,
    }
    let stored: Vec<Stored> = sqlx::query_as(
        "SELECT fingerprint, seq, account, booked_on, amount_cents, currency, payer_name, purpose FROM bank_transactions
         WHERE booked_on BETWEEN ?1 AND ?2 ORDER BY id",
    )
    .bind(from.to_string())
    .bind(to.to_string())
    .fetch_all(conn)
    .await?;
    let mut others: HashMap<(String, i64, String), Vec<Stored>> = HashMap::new();
    let in_file: HashSet<(String, i64)> = out.iter().flatten().map(|(p, n, _)| (p.clone(), *n)).collect();
    let mut known: HashSet<(String, i64)> = HashSet::new();
    for s in stored {
        let key = (s.fingerprint.clone(), s.seq);
        if in_file.contains(&key) {
            known.insert(key);
        } else if s.account == statement.account || s.account.is_empty() || statement.account.is_empty() {
            others.entry((s.booked_on.clone(), s.amount_cents, s.currency.clone())).or_default().push(s);
        }
    }
    for (e, slot) in statement.entries.iter().zip(&mut out) {
        let Some((print, seq, presence)) = slot else { continue };
        if known.contains(&(print.clone(), *seq)) {
            *presence = Presence::Known;
        } else if e.amount_cents < 0 && !refunds.owes(&refund_of(e)) {
            *slot = None;
        } else if let Some(same) = others.get_mut(&(e.booked_on.to_string(), e.amount_cents, e.currency.clone())) {
            // Each stored one explains one entry.
            let same_text = |s: &Stored| !e.purpose.is_empty() && compact(&s.purpose) == compact(&e.purpose);
            if let Some(i) = same.iter().position(|s| names_agree(&s.payer_name, &e.name) || same_text(s)) {
                same.remove(i);
                *presence = Presence::Similar;
            }
        }
    }
    Ok(out)
}

/// An outgoing entry as the matching sees refunds: turned positive.
fn refund_of(e: &camt::Entry) -> Tx {
    Tx {
        id: 0,
        booked_on: e.booked_on,
        unassigned: -e.amount_cents,
        currency: e.currency.clone(),
        payer_name: e.name.clone(),
        payer_iban: e.iban.clone(),
        purpose: e.purpose.clone(),
    }
}

/// The presence of each entry, for the preview; `None`: not stored.
pub async fn preview(pool: &SqlitePool, statement: &camt::Statement) -> Result<Vec<Option<Presence>>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let refunds = load(&mut conn, &[]).await?.refunds;
    Ok(compare(&mut conn, statement, &refunds).await?.into_iter().map(|e| e.map(|(_, _, p)| p)).collect())
}

/// Whether a statement is from another account than the seller's; the
/// account may also be a name or a number that can't be compared.
pub fn is_other_account(own: &str, account: &str) -> bool {
    !own.is_empty() && is_iban(account) && account != compact(own)
}

/// Import CAMT files, all or none. Nothing is booked.
pub async fn import(pool: &SqlitePool, files: Vec<Vec<u8>>, take: &Take, by: &str) -> Outcome<BankImport> {
    let read = tokio::task::spawn_blocking(move || files.iter().map(|f| camt::read(f)).collect::<Result<Vec<_>, _>>())
        .await
        .map_err(|e| tiny_core::error::AppError::Internal(e.into()))??;
    let statements: Vec<camt::Statement> = read.into_iter().flatten().collect();
    store(pool, &statements, "camt", take, by).await
}

/// Import a CSV whose columns a person has chosen before (REST API:
/// there is no preview to check a guess on).
pub async fn import_csv(pool: &SqlitePool, bytes: &[u8], take: &Take, by: &str) -> Outcome<BankImport> {
    let (text, _) = tiny_core::csv::decode(bytes);
    let sheet = csv::Sheet::open(&text, csv::detect_delimiter(&text));
    let (fields, stored) = csv_format(pool, &sheet).await?.ok_or_else(|| ValidationError::new("bank-csv-unknown"))?;
    let order = csv::date_order(&sheet, &fields).or_else(|e| stored.ok_or(e))?;
    let read = csv::read(&sheet, &fields, order)?;
    if let Some(row) = read.unreadable.first() {
        return Err(ValidationError::new("bank-csv-row-unreadable").arg("row", row.to_string()).into());
    }
    store(pool, &[read.statement], "csv", take, by).await
}

/// The CSV of an upload: one file that is no XML. An archive goes to
/// the CAMT reader, which says what to do with it.
pub fn csv_in<T: AsRef<[u8]>>(files: &[T]) -> Result<Option<&[u8]>, ValidationError> {
    for f in files.iter().map(AsRef::as_ref) {
        // Excel, new and old.
        if f.starts_with(b"\xD0\xCF\x11\xE0") || (f.starts_with(b"PK") && f.windows(3).any(|w| w == b"xl/")) {
            return Err(ValidationError::new("bank-file-excel"));
        }
        if f.starts_with(b"PK") || tiny_core::csv::decode(f).0.trim_start().starts_with('<') {
            continue;
        }
        if f.starts_with(b"%PDF") {
            return Err(ValidationError::new("bank-file-pdf"));
        }
        if files.len() > 1 {
            return Err(ValidationError::new("bank-csv-one-file"));
        }
        if f.len() > csv::MAX_FILE_BYTES {
            return Err(ValidationError::new("bank-file-too-large").arg("max", (csv::MAX_FILE_BYTES / 1024 / 1024).to_string()));
        }
        return Ok(Some(f));
    }
    Ok(None)
}

/// Store the payments of statements that were read.
pub async fn store(pool: &SqlitePool, statements: &[camt::Statement], format: &str, take: &Take, by: &str) -> Outcome<BankImport> {
    let own = db::get_seller(pool).await?.iban;
    let today = crate::clock::today();
    let mut done = BankImport::default();
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let refunds = load(&mut tx, &[]).await?.refunds;
    // One by one: two files that overlap hold the same transactions.
    for statement in statements {
        let compared = compare(&mut tx, statement, &refunds).await?;
        let outgoing = compared.iter().filter(|c| c.is_none()).count() as i64;
        let through = statement.through.unwrap_or(today).min(today);
        let import_id = sqlx::query(
            "INSERT INTO bank_imports (account, format, through_on, added, known, outgoing, pending, created_by)
             VALUES (?1, ?2, ?3, 0, 0, ?4, ?5, ?6)",
        )
        .bind(&statement.account)
        .bind(format)
        .bind(through.to_string())
        .bind(outgoing)
        .bind(statement.pending as i64)
        .bind(by)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        let (mut added, mut refunded, mut known) = (0, 0, 0);
        for (i, (e, compared)) in statement.entries.iter().zip(compared).enumerate() {
            let Some((print, seq, presence)) = compared else { continue };
            let wanted = match (presence, take) {
                (Presence::Similar, Take::None) => false,
                (Presence::Similar, Take::These(rows)) => rows.contains(&i),
                _ => true,
            };
            if !wanted {
                done.similar += 1;
                continue;
            }
            if presence != Presence::Known {
                sqlx::query(
                    "INSERT INTO bank_transactions (import_id, account, booked_on, amount_cents, currency, payer_name, payer_iban,
                                                    purpose, fingerprint, seq)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .bind(import_id)
                .bind(&statement.account)
                .bind(e.booked_on.to_string())
                .bind(e.amount_cents)
                .bind(&e.currency)
                .bind(&e.name)
                .bind(&e.iban)
                .bind(&e.purpose)
                .bind(&print)
                .bind(seq)
                .execute(&mut *tx)
                .await?;
                if e.amount_cents > 0 {
                    added += 1;
                } else {
                    refunded += 1;
                }
                continue;
            }
            known += 1;
            // Taken back after it was set aside: the file has the text
            // that was cleared then.
            sqlx::query(
                "UPDATE bank_transactions SET payer_name = ?1, payer_iban = ?2, purpose = ?3
                 WHERE fingerprint = ?4 AND seq = ?5 AND set_aside_at IS NULL
                   AND payer_name = '' AND payer_iban = '' AND purpose = ''",
            )
            .bind(&e.name)
            .bind(&e.iban)
            .bind(&e.purpose)
            .bind(&print)
            .bind(seq)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("UPDATE bank_imports SET added = ?1, known = ?2 WHERE id = ?3")
            .bind(added + refunded)
            .bind(known)
            .bind(import_id)
            .execute(&mut *tx)
            .await?;
        done.added += added;
        done.refunds += refunded;
        done.known += known;
        done.outgoing += outgoing;
        done.pending += statement.pending as i64;
        done.other_account |= is_other_account(&own, &statement.account);
    }
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "bank.imported", format, added = done.added, refunds = done.refunds, known = done.known,
        outgoing = done.outgoing, pending = done.pending, similar = done.similar, by = %by);
    Ok(done)
}

/// The columns remembered for a header, if they still fit it.
pub async fn csv_format(pool: &SqlitePool, sheet: &csv::Sheet) -> Result<Option<(Vec<csv::Field>, Option<csv::DateOrder>)>, sqlx::Error> {
    let Some(signature) = sheet.signature() else { return Ok(None) };
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT fields, date_order FROM bank_csv_formats WHERE signature = ?1").bind(signature).fetch_optional(pool).await?;
    Ok(row.and_then(|(fields, order)| {
        let keys: Vec<String> = serde_json::from_str(&fields).ok()?;
        let fields: Vec<csv::Field> = keys.iter().map(|k| csv::Field::parse(k)).collect::<Option<_>>()?;
        (fields.len() == sheet.headers.len()).then(|| (fields, csv::DateOrder::parse(&order)))
    }))
}

/// Remember the columns for the next file with this header. `order` is
/// what a person said, `None` when the dates left no question.
pub async fn remember_csv_format(
    pool: &SqlitePool,
    sheet: &csv::Sheet,
    fields: &[csv::Field],
    order: Option<csv::DateOrder>,
    by: &str,
) -> Result<(), sqlx::Error> {
    let Some(signature) = sheet.signature() else { return Ok(()) };
    let keys: Vec<&str> = fields.iter().map(|f| f.key()).collect();
    sqlx::query(
        "INSERT INTO bank_csv_formats (signature, fields, date_order, updated_by) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (signature) DO UPDATE SET fields = excluded.fields, date_order = excluded.date_order,
             updated_by = excluded.updated_by, updated_at = excluded.updated_at",
    )
    .bind(signature)
    .bind(serde_json::json!(keys).to_string())
    .bind(order.map(csv::DateOrder::key).unwrap_or_default())
    .bind(by)
    .execute(pool)
    .await?;
    Ok(())
}

/// The last day bank data covers, or `None` before the first import.
pub async fn through(pool: &SqlitePool) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT MAX(through_on) FROM bank_imports").fetch_one(pool).await
}

// ---- Reading ----

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Transaction {
    pub id: i64,
    pub booked_on: String,
    pub amount_cents: i64,
    pub currency: String,
    pub payer_name: String,
    pub payer_iban: String,
    pub purpose: String,
    pub set_aside_at: Option<String>,
    /// The sum of its payments.
    pub assigned_cents: i64,
}

impl Transaction {
    pub fn unassigned(&self) -> i64 {
        self.amount_cents - self.assigned_cents
    }
}

const TRANSACTIONS: &str = "SELECT * FROM (
    SELECT t.id, t.booked_on, t.amount_cents, t.currency, t.payer_name, t.payer_iban, t.purpose, t.set_aside_at,
           COALESCE((SELECT SUM(p.amount_cents) FROM bank_matches m JOIN invoice_payments p ON p.id = m.payment_id
                     WHERE m.transaction_id = t.id), 0) AS assigned_cents
    FROM bank_transactions t)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Money left to assign.
    Open,
    Matched,
    SetAside,
}

impl View {
    pub fn key(self) -> &'static str {
        match self {
            View::Open => "open",
            View::Matched => "matched",
            View::SetAside => "set_aside",
        }
    }

    pub fn parse(s: &str) -> Option<View> {
        [View::Open, View::Matched, View::SetAside].into_iter().find(|v| v.key() == s)
    }
}

pub async fn transaction(pool: &SqlitePool, id: i64) -> Result<Transaction, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{TRANSACTIONS} WHERE id = ?1"))).bind(id).fetch_one(pool).await
}

/// Transactions of a view, newest first.
pub async fn transactions(pool: &SqlitePool, view: View, limit: i64) -> Result<Vec<Transaction>, sqlx::Error> {
    let condition = match view {
        View::Open => "set_aside_at IS NULL AND assigned_cents <> amount_cents",
        View::Matched => "set_aside_at IS NULL AND assigned_cents = amount_cents",
        View::SetAside => "set_aside_at IS NOT NULL",
    };
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{TRANSACTIONS} WHERE {condition} ORDER BY booked_on DESC, id DESC LIMIT ?1")))
        .bind(limit)
        .fetch_all(pool)
        .await
}

/// What transactions paid, by transaction.
pub async fn matches(pool: &SqlitePool, transactions: &[i64]) -> Result<HashMap<i64, Vec<BankMatch>>, sqlx::Error> {
    let rows: Vec<(i64, i64, i64, String, i64)> = sqlx::query_as(
        "SELECT m.transaction_id, p.id, i.id, COALESCE(i.number, ''), p.amount_cents FROM bank_matches m
         JOIN invoice_payments p ON p.id = m.payment_id JOIN invoices i ON i.id = p.invoice_id
         WHERE m.transaction_id IN (SELECT value FROM json_each(?1)) ORDER BY m.id",
    )
    .bind(serde_json::json!(transactions).to_string())
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<i64, Vec<BankMatch>> = HashMap::new();
    for (transaction, payment_id, invoice_id, invoice_number, amount_cents) in rows {
        out.entry(transaction).or_default().push(BankMatch { payment_id, invoice_id, invoice_number, amount_cents });
    }
    Ok(out)
}

/// Which of an invoice's payments came from the bank.
pub async fn payments_from_bank(pool: &SqlitePool, invoice_id: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT m.payment_id FROM bank_matches m JOIN invoice_payments p ON p.id = m.payment_id WHERE p.invoice_id = ?1")
        .bind(invoice_id)
        .fetch_all(pool)
        .await
}

/// An invoice as the bank page names it.
#[derive(Debug, Clone)]
pub struct InvoiceLabel {
    pub id: i64,
    pub number: String,
    pub customer: String,
    pub currency: String,
    pub open: i64,
}

/// Open transactions with what the matching says about each.
pub struct Proposals {
    pub rows: Vec<(Transaction, matching::Result)>,
    pub invoices: HashMap<i64, InvoiceLabel>,
    /// Payments entered by hand, by id: the invoice and the date.
    pub manual: HashMap<i64, (i64, String)>,
}

fn customer_of(invoice: &Invoice) -> Option<Customer> {
    invoice.crm_company_id.map(Customer::Company).or(invoice.crm_contact_id.map(Customer::Contact))
}

/// What transactions are matched with. Refunds have a side of their
/// own with every amount turned positive, so one set of rules does both.
struct Loaded {
    incoming: Input,
    refunds: Input,
    labels: HashMap<i64, InvoiceLabel>,
}

/// Load the invoices with money open or owed back, and those of
/// `manual`, payments entered by hand.
async fn load(conn: &mut sqlx::SqliteConnection, manual: &[Payment]) -> Result<Loaded, sqlx::Error> {
    const RELEVANT: &str = "FROM invoices i JOIN invoice_balances b ON b.invoice_id = i.id
         WHERE i.status <> 'draft'
           AND ((i.status <> 'cancelled' AND i.amount_cents - b.credited_cents - b.paid_cents > 0)
                OR i.amount_cents - b.credited_cents - b.paid_cents < 0
                OR i.id IN (SELECT value FROM json_each(?1)))
         ORDER BY i.due_date, i.id";
    let ids = serde_json::json!(manual.iter().map(|p| p.invoice_id).collect::<Vec<_>>()).to_string();
    let invoices: Vec<Invoice> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT i.* {RELEVANT}"))).bind(&ids).fetch_all(&mut *conn).await?;
    let amounts: HashMap<i64, i64> = sqlx::query_as::<_, (i64, i64)>(sqlx::AssertSqlSafe(format!(
        "SELECT i.id, i.amount_cents - b.credited_cents - b.paid_cents {RELEVANT}"
    )))
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    let numbers = numbers(&mut *conn).await?;
    let payers: Vec<(String, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT DISTINCT t.payer_iban, i.crm_company_id, i.crm_contact_id FROM bank_matches m
         JOIN bank_transactions t ON t.id = m.transaction_id JOIN invoice_payments p ON p.id = m.payment_id
         JOIN invoices i ON i.id = p.invoice_id WHERE t.payer_iban <> ''",
    )
    .fetch_all(&mut *conn)
    .await?;
    let known_payers: HashSet<(String, Customer)> = payers
        .into_iter()
        .filter_map(|(iban, company, contact)| Some((iban, company.map(Customer::Company).or(contact.map(Customer::Contact))?)))
        .collect();

    let mut labels: HashMap<i64, InvoiceLabel> = numbers
        .iter()
        .filter(|n| n.is_invoice)
        .map(|n| {
            let label =
                InvoiceLabel { id: n.invoice_id, number: n.number.clone(), customer: String::new(), currency: String::new(), open: 0 };
            (n.invoice_id, label)
        })
        .collect();
    let side = |sign: i64| Input {
        // A refund names the invoice or the credit note; a payment that
        // names a credit note took it off, so that says nothing.
        numbers: numbers.iter().filter(|n| n.is_invoice || sign < 0).map(|n| (matching::number_key(&n.number), n.invoice_id)).collect(),
        known_payers: known_payers.clone(),
        manual: manual
            .iter()
            .filter(|p| p.amount_cents.signum() == sign)
            .filter_map(|p| {
                let paid_on = p.paid_on.parse().ok()?;
                Some(Manual { payment_id: p.id, invoice_id: p.invoice_id, amount: p.amount_cents * sign, paid_on })
            })
            .collect(),
        invoices: Vec::new(),
    };
    let (mut incoming, mut refunds) = (side(1), side(-1));
    for i in &invoices {
        let names: Vec<String> = Snapshot::of(i)
            .into_iter()
            .flat_map(|s| {
                let (name, attention) = s.buyer.map(|b| (b.name, b.attention)).unwrap_or_default();
                [Some(name), s.company_name, Some(attention), s.contact_name]
            })
            .flatten()
            .filter(|n| !n.is_empty())
            .collect();
        let open = amounts.get(&i.id).copied().unwrap_or(0);
        // Cancelled before credit notes existed: nothing is expected.
        let open = if i.status == "cancelled" { open.min(0) } else { open };
        let label = InvoiceLabel {
            id: i.id,
            number: i.display_number(),
            customer: names.first().cloned().unwrap_or_default(),
            currency: i.currency.clone(),
            open,
        };
        labels.insert(i.id, label);
        for (input, sign) in [(&mut incoming, 1), (&mut refunds, -1)] {
            // The other side only has it for its payments by hand.
            if open * sign > 0 || input.manual.iter().any(|m| m.invoice_id == i.id) {
                input.invoices.push(Inv {
                    id: i.id,
                    currency: i.currency.clone(),
                    open: (open * sign).max(0),
                    customer: customer_of(i),
                    names: names.clone(),
                });
            }
        }
    }
    Ok(Loaded { incoming, refunds, labels })
}

#[derive(sqlx::FromRow)]
struct Number {
    number: String,
    /// The invoice; of a credit note, the one it corrects.
    invoice_id: i64,
    is_invoice: bool,
}

async fn numbers(conn: &mut sqlx::SqliteConnection) -> Result<Vec<Number>, sqlx::Error> {
    sqlx::query_as(
        "SELECT number, COALESCE(corrects_id, id) AS invoice_id, kind = 'invoice' AS is_invoice FROM invoices
         WHERE number IS NOT NULL AND (kind = 'invoice' OR corrects_id IS NOT NULL)",
    )
    .fetch_all(conn)
    .await
}

/// Match every open transaction.
pub async fn proposals(pool: &SqlitePool) -> AppResult<Proposals> {
    let open = transactions(pool, View::Open, -1).await?;
    let tx = |t: &Transaction| Tx {
        id: t.id,
        booked_on: t.booked_on.parse().unwrap_or(Date::MIN),
        unassigned: t.unassigned().abs(),
        currency: t.currency.clone(),
        payer_name: t.payer_name.clone(),
        payer_iban: t.payer_iban.clone(),
        purpose: t.purpose.clone(),
    };
    let incoming: Vec<Tx> = open.iter().filter(|t| t.amount_cents > 0).map(tx).collect();
    let outgoing: Vec<Tx> = open.iter().filter(|t| t.amount_cents < 0).map(tx).collect();
    // Payments entered by hand, around the transactions' dates.
    let manual: Vec<Payment> = sqlx::query_as(
        "SELECT p.* FROM invoice_payments p
         WHERE NOT EXISTS (SELECT 1 FROM bank_matches m WHERE m.payment_id = p.id)
           AND p.paid_on >= date(?1, '-8 days') AND p.paid_on <= date(?2, '+8 days')
         ORDER BY p.paid_on, p.id",
    )
    .bind(open.last().map(|t| t.booked_on.clone()))
    .bind(open.first().map(|t| t.booked_on.clone()))
    .fetch_all(pool)
    .await?;
    let mut conn = pool.acquire().await?;
    let loaded = load(&mut conn, &manual).await?;
    drop(conn);
    let (paid, refunded) =
        tokio::task::spawn_blocking(move || (matching::run(&incoming, &loaded.incoming), matching::run(&outgoing, &loaded.refunds)))
            .await
            .map_err(|e| tiny_core::error::AppError::Internal(e.into()))?;
    let (mut paid, mut refunded) = (paid.into_iter(), refunded.into_iter());
    let rows = open
        .into_iter()
        .map(|t| {
            let result = if t.amount_cents > 0 {
                paid.next().unwrap_or_default()
            } else {
                let mut r = refunded.next().unwrap_or_default();
                r.suggestion = r.suggestion.map(|s| Suggestion { action: s.action.negated(), ..s });
                r
            };
            (t, result)
        })
        .collect();
    Ok(Proposals { rows, invoices: loaded.labels, manual: manual.into_iter().map(|p| (p.id, (p.invoice_id, p.paid_on))).collect() })
}

/// Transactions of a view for the REST API.
pub async fn list(pool: &SqlitePool, view: View, limit: usize) -> AppResult<Vec<BankTransaction>> {
    let rows: Vec<(Transaction, Option<Suggestion>)> = if view == View::Open {
        proposals(pool).await?.rows.into_iter().take(limit).map(|(t, r)| (t, r.suggestion)).collect()
    } else {
        transactions(pool, view, limit as i64).await?.into_iter().map(|t| (t, None)).collect()
    };
    let ids: Vec<i64> = rows.iter().map(|(t, _)| t.id).collect();
    let mut matches = matches(pool, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|(t, s)| BankTransaction {
            id: t.id,
            unassigned_cents: t.unassigned(),
            booked_on: t.booked_on,
            amount_cents: t.amount_cents,
            currency: t.currency,
            payer_name: t.payer_name,
            payer_iban: t.payer_iban,
            purpose: t.purpose,
            set_aside_at: t.set_aside_at,
            matches: matches.remove(&t.id).unwrap_or_default(),
            suggestion: s.map(|s| BankSuggestion { sure: s.sure, reason: s.reason.key().into(), confirm: request(&s.action) }),
        })
        .collect())
}

// ---- Confirming ----

async fn open_transaction(tx: &mut db::Tx<'_>, id: i64) -> Outcome<Transaction> {
    let t: Transaction = sqlx::query_as(sqlx::AssertSqlSafe(format!("{TRANSACTIONS} WHERE id = ?1"))).bind(id).fetch_one(&mut **tx).await?;
    if t.set_aside_at.is_some() {
        return Err(ValidationError::new("bank-set-aside-done").into());
    }
    Ok(t)
}

async fn insert_match(tx: &mut db::Tx<'_>, id: i64, payment_id: i64, recorded: bool, by: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO bank_matches (transaction_id, payment_id, recorded, created_by) VALUES (?1, ?2, ?3, ?4)")
        .bind(id)
        .bind(payment_id)
        .bind(recorded)
        .bind(by)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// A suggestion as the request that confirms it.
pub fn request(action: &Action) -> MatchTransaction {
    match action {
        Action::Book(shares) => MatchTransaction {
            invoices: shares.iter().map(|(id, cents)| MatchShare { invoice_id: *id, amount_cents: Some(*cents) }).collect(),
            ..MatchTransaction::default()
        },
        Action::Link(payments) => MatchTransaction { payments: payments.clone(), ..MatchTransaction::default() },
    }
}

/// Link a payment that no transaction has yet.
async fn link(tx: &mut db::Tx<'_>, t: &Transaction, payment_id: i64, by: &str) -> Outcome<Payment> {
    let payment: Option<Payment> = sqlx::query_as(
        "SELECT p.* FROM invoice_payments p JOIN invoices i ON i.id = p.invoice_id
         WHERE p.id = ?1 AND i.currency = ?2 AND NOT EXISTS (SELECT 1 FROM bank_matches m WHERE m.payment_id = p.id)",
    )
    .bind(payment_id)
    .bind(&t.currency)
    .fetch_optional(&mut **tx)
    .await?;
    let payment = payment.ok_or_else(|| ValidationError::new("bank-match-stale"))?;
    insert_match(tx, t.id, payment.id, false, by).await?;
    Ok(payment)
}

/// Assign a transaction to invoices, all of it or nothing: what a
/// person confirmed or typed. The page may be old, so every amount is
/// checked again. Amounts have the transaction's sign.
pub async fn assign(pool: &SqlitePool, id: i64, input: &MatchTransaction, by: &str) -> Outcome<()> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let t = open_transaction(&mut tx, id).await?;
    if input.invoices.is_empty() && input.payments.is_empty() {
        return Err(ValidationError::new("bank-match-empty").into());
    }
    let mut ids = HashSet::new();
    if !input.invoices.iter().all(|s| ids.insert(s.invoice_id)) {
        return Err(ValidationError::new("bank-split-twice").into());
    }
    let mut left = t.unassigned();
    let sign = left.signum();
    if sign == 0 {
        return Err(ValidationError::new("bank-already-assigned").into());
    }
    let too_much = || ValidationError::new("bank-split-too-much");
    // Each payment with whether it was recorded here.
    let mut done: Vec<(Payment, bool)> = Vec::new();
    for payment_id in &input.payments {
        let payment = link(&mut tx, &t, *payment_id, by).await?;
        if payment.amount_cents.signum() != sign || payment.amount_cents.abs() > left.abs() {
            return Err(too_much().into());
        }
        left -= payment.amount_cents;
        done.push((payment, false));
    }
    // What was typed goes first, the others share the rest in order.
    for cents in input.invoices.iter().filter_map(|s| s.amount_cents) {
        if cents.signum() != sign {
            return Err(ValidationError::new("payment-amount-invalid").into());
        }
        if cents.unsigned_abs() > left.unsigned_abs() {
            return Err(too_much().into());
        }
        left -= cents;
    }
    for share in &input.invoices {
        let invoice: Option<Invoice> =
            sqlx::query_as("SELECT * FROM invoices WHERE id = ?1").bind(share.invoice_id).fetch_optional(&mut *tx).await?;
        let invoice = invoice.ok_or_else(|| ValidationError::new("bank-match-stale"))?;
        if invoice.currency != t.currency {
            return Err(ValidationError::new("bank-currency-differs").arg("number", invoice.display_number()).into());
        }
        // Money open, or for a refund owed back, with its sign.
        let open = db::balance_in(&mut tx, &invoice).await?.open_cents;
        let open = if open.signum() == sign && !(sign > 0 && invoice.status == "cancelled") { open } else { 0 };
        let settled = || {
            let code = if sign > 0 { "bank-invoice-settled" } else { "bank-refund-settled" };
            ValidationError::new(code).arg("number", invoice.display_number())
        };
        let cents = match share.amount_cents {
            Some(cents) => cents,
            None if left == 0 => {
                return Err(ValidationError::new("bank-split-nothing-left").arg("number", invoice.display_number()).into());
            }
            None if open == 0 => {
                // Entered by hand already?
                let by_hand: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM invoice_payments p WHERE invoice_id = ?1 AND amount_cents = ?2
                       AND NOT EXISTS (SELECT 1 FROM bank_matches m WHERE m.payment_id = p.id) ORDER BY paid_on DESC LIMIT 1",
                )
                .bind(invoice.id)
                .bind(left)
                .fetch_optional(&mut *tx)
                .await?;
                let payment = link(&mut tx, &t, by_hand.ok_or_else(settled)?, by).await?;
                left = 0;
                done.push((payment, false));
                continue;
            }
            None => {
                let cents = sign * open.abs().min(left.abs());
                left -= cents;
                cents
            }
        };
        let overpaid = sign > 0 && input.allow_overpayment && invoice.status != "cancelled";
        if cents.abs() > open.abs() && !overpaid {
            return Err(settled().into());
        }
        let payment = RecordPayment { paid_on: t.booked_on.clone(), amount_cents: cents, note: String::new() };
        payment.validate()?;
        let payment = db::record_payment_in(&mut tx, invoice.id, &payment, by).await?;
        insert_match(&mut tx, id, payment.id, true, by).await?;
        done.push((payment, true));
    }
    tx.commit().await?;
    for (p, recorded) in done {
        if recorded {
            tracing::info!(target: "audit", log = "audit", event = "invoice.payment_recorded", invoice = p.invoice_id, payment = p.id,
                amount_cents = p.amount_cents, paid_on = %p.paid_on, by = %by);
        }
        tracing::info!(target: "audit", log = "audit", event = "bank.matched", transaction = id, invoice = p.invoice_id, payment = p.id, by = %by);
    }
    Ok(())
}

/// The invoices with these numbers, in this order; a credit note stands
/// for the invoice it corrects.
pub async fn invoices_by_number(pool: &SqlitePool, wanted: &[&str]) -> Outcome<Vec<i64>> {
    let mut conn = pool.acquire().await?;
    let known: HashMap<String, i64> =
        numbers(&mut conn).await?.into_iter().map(|n| (matching::number_key(&n.number), n.invoice_id)).collect();
    let find = |number: &&str| {
        known
            .get(&matching::number_key(number))
            .copied()
            .ok_or_else(|| ValidationError::new("bank-invoice-unknown").arg("value", number.trim()).into())
    };
    wanted.iter().map(find).collect()
}

/// Undo what a transaction paid. Payments recorded with it are deleted;
/// those entered by hand before stay on their invoices.
pub async fn undo(pool: &SqlitePool, id: i64, by: &str) -> Outcome<()> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    open_transaction(&mut tx, id).await?;
    let matched: Vec<(i64, i64, bool)> = sqlx::query_as(
        "SELECT p.invoice_id, p.id, m.recorded FROM bank_matches m JOIN invoice_payments p ON p.id = m.payment_id
         WHERE m.transaction_id = ?1 ORDER BY m.id",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    if matched.is_empty() {
        return Err(ValidationError::new("bank-not-assigned").into());
    }
    sqlx::query("DELETE FROM bank_matches WHERE transaction_id = ?1").bind(id).execute(&mut *tx).await?;
    let mut deleted = Vec::new();
    for (invoice_id, payment_id, _) in matched.iter().filter(|m| m.2) {
        deleted.push(db::delete_payment_in(&mut tx, *invoice_id, *payment_id).await?);
    }
    tx.commit().await?;
    for p in deleted {
        tracing::info!(target: "audit", log = "audit", event = "invoice.payment_deleted", invoice = p.invoice_id, payment = p.id,
            amount_cents = p.amount_cents, paid_on = %p.paid_on, by = %by);
    }
    for (invoice_id, payment_id, _) in matched {
        tracing::info!(target: "audit", log = "audit", event = "bank.unmatched", transaction = id, invoice = invoice_id, payment = payment_id, by = %by);
    }
    Ok(())
}

/// "Not an invoice" (M7): out of the list, and the payer and text are
/// cleared unless a part of it paid an invoice.
pub async fn set_aside(pool: &SqlitePool, id: i64, by: &str) -> Outcome<()> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let t = open_transaction(&mut tx, id).await?;
    if t.unassigned() == 0 {
        return Err(ValidationError::new("bank-already-assigned").into());
    }
    sqlx::query("UPDATE bank_transactions SET set_aside_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), set_aside_by = ?1 WHERE id = ?2")
        .bind(by)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE bank_transactions SET payer_name = '', payer_iban = '', purpose = ''
         WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM bank_matches WHERE transaction_id = ?1)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "bank.set_aside", transaction = id, by = %by);
    Ok(())
}

/// Back into the list. The text comes back with the next import of a
/// file that has it.
pub async fn take_back(pool: &SqlitePool, id: i64, by: &str) -> Outcome<()> {
    let changed = sqlx::query("UPDATE bank_transactions SET set_aside_at = NULL, set_aside_by = '' WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
    if changed == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    tracing::info!(target: "audit", log = "audit", event = "bank.taken_back", transaction = id, by = %by);
    Ok(())
}
