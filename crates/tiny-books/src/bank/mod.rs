//! Outgoing bank transactions and the receipts they paid (ADR 98).
//! tiny-orders reads the statements and passes on what is none of its
//! business; here a person confirms which receipt each one paid, and what
//! is left is the list "paid, but no receipt".
//!
//! All of it needs `books.receipts.manage`, reading included. Names and
//! texts go into no log and no history: salaries are among them.

pub mod matching;

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;
use sqlx::{Sqlite, SqliteConnection, SqlitePool};
use tiny_books_api::*;
use tiny_core::bank::{compact, compare, Booked, Mark, Presence, Stored};
use tiny_core::error::{AppError, AppResult};

use crate::access::Person;
use crate::i18n::{tr_en, validation_err};
use crate::{db, service, AppState};
use matching::{Action, Candidate, Found, Input, Manual, Tx};

/// What is kept of a name and a text.
const MAX_NAME: usize = 200;
const MAX_PURPOSE: usize = 1_000;

type Write = sqlx::Transaction<'static, Sqlite>;

fn cut(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

fn refuse(code: &'static str) -> AppError {
    validation_err(ValidationError::new(code))
}

fn not_found() -> AppError {
    AppError::NotFound("bank transaction not found".into())
}

// ---- Import ----

/// Store the outgoing transactions of a statement. Importing twice adds
/// nothing.
pub async fn import(state: &AppState, who: &Person, input: &BankStatement) -> AppResult<BankImported> {
    who.require_manage()?;
    input.validate().map_err(validation_err)?;
    let mut done = BankImported::default();
    let days = || input.entries.iter().map(|e| e.booked_on.as_str());
    let (Some(from), Some(to)) = (days().min(), days().max()) else {
        return Ok(done);
    };
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let stored: Vec<Stored> = sqlx::query_as(
        "SELECT fingerprint, seq, account, booked_on, amount_cents, currency, payee_name AS name, purpose FROM bank_transactions
         WHERE booked_on BETWEEN ?1 AND ?2 ORDER BY id",
    )
    .bind(from)
    .bind(to)
    .fetch_all(&mut *tx)
    .await?;
    let booked: Vec<Booked<'_>> = input
        .entries
        .iter()
        .map(|e| Booked {
            booked_on: e.booked_on.clone(),
            amount_cents: e.amount_cents,
            currency: &e.currency,
            name: &e.name,
            purpose: &e.purpose,
            reference: &e.reference,
        })
        .collect();
    let marks = compare(&input.account, &booked, stored, |_| true);
    for (e, Mark { fingerprint, seq, presence }) in input.entries.iter().zip(marks.into_iter().flatten()) {
        let (name, iban, purpose) = (cut(&e.name, MAX_NAME), cut(&compact(&e.iban), 34), cut(&e.purpose, MAX_PURPOSE));
        match presence {
            Presence::Similar if !input.take_similar => done.similar += 1,
            Presence::Known => {
                done.known += 1;
                // Taken back after it was set aside: the file has the
                // text that was cleared then.
                sqlx::query(
                    "UPDATE bank_transactions SET payee_name = ?1, payee_iban = ?2, purpose = ?3
                     WHERE fingerprint = ?4 AND seq = ?5 AND set_aside_at IS NULL
                       AND payee_name = '' AND payee_iban = '' AND purpose = ''",
                )
                .bind(name)
                .bind(iban)
                .bind(purpose)
                .bind(fingerprint)
                .bind(seq)
                .execute(&mut *tx)
                .await?;
            }
            _ => {
                done.added += 1;
                sqlx::query(
                    "INSERT INTO bank_transactions (account, booked_on, amount_cents, currency, payee_name, payee_iban, purpose,
                                                    fingerprint, seq, imported_by)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .bind(&input.account)
                .bind(&e.booked_on)
                .bind(e.amount_cents)
                .bind(&e.currency)
                .bind(name)
                .bind(iban)
                .bind(purpose)
                .bind(fingerprint)
                .bind(seq)
                .bind(&who.label)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "bank.imported", added = done.added, known = done.known, similar = done.similar, by = %who.label);
    Ok(done)
}

// ---- Reading ----

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Transaction {
    pub id: i64,
    pub booked_on: String,
    pub amount_cents: i64,
    pub currency: String,
    pub payee_name: String,
    pub payee_iban: String,
    pub purpose: String,
    pub set_aside_at: Option<String>,
    /// What receipts account for, positive.
    pub used_cents: i64,
}

impl Transaction {
    /// What no receipt accounts for, positive.
    pub fn open(&self) -> i64 {
        -self.amount_cents - self.used_cents
    }

    fn as_tx(&self) -> Tx {
        Tx {
            booked_on: self.booked_on.parse().unwrap_or(Date::MIN),
            open: self.open(),
            currency: self.currency.clone(),
            name: self.payee_name.clone(),
            iban: self.payee_iban.clone(),
            purpose: self.purpose.clone(),
        }
    }
}

const TRANSACTIONS: &str = "SELECT * FROM (
    SELECT t.id, t.booked_on, t.amount_cents, t.currency, t.payee_name, t.payee_iban, t.purpose, t.set_aside_at,
           COALESCE((SELECT SUM(p.bank_cents) FROM receipt_payments p WHERE p.transaction_id = t.id), 0) AS used_cents
    FROM bank_transactions t)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Money without a receipt.
    Open,
    Matched,
    SetAside,
}

impl View {
    pub const ALL: [View; 3] = [View::Open, View::Matched, View::SetAside];

    pub fn key(self) -> &'static str {
        match self {
            View::Open => "open",
            View::Matched => "matched",
            View::SetAside => "set_aside",
        }
    }

    pub fn parse(s: &str) -> Option<View> {
        View::ALL.into_iter().find(|v| v.key() == s)
    }

    fn sql(self) -> &'static str {
        match self {
            View::Open => "set_aside_at IS NULL AND used_cents < -amount_cents",
            View::Matched => "set_aside_at IS NULL AND used_cents >= -amount_cents",
            View::SetAside => "set_aside_at IS NOT NULL",
        }
    }
}

async fn transaction_in(conn: &mut SqliteConnection, id: i64) -> AppResult<Transaction> {
    let sql = format!("{TRANSACTIONS} WHERE id = ?1");
    let found: Option<Transaction> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(id).fetch_optional(conn).await?;
    found.ok_or_else(not_found)
}

pub async fn transaction(state: &AppState, who: &Person, id: i64) -> AppResult<Transaction> {
    who.require_manage()?;
    transaction_in(&mut *state.pool.acquire().await?, id).await
}

/// Transactions of a view, newest first; `-1`: all.
pub async fn transactions(state: &AppState, who: &Person, view: View, limit: i64) -> AppResult<Vec<Transaction>> {
    who.require_manage()?;
    let sql = format!("{TRANSACTIONS} WHERE {} ORDER BY booked_on DESC, id DESC LIMIT ?1", view.sql());
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(limit).fetch_all(&state.pool).await?)
}

/// Whether any statement was ever passed on.
pub async fn any_imported(pool: &SqlitePool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM bank_transactions)").fetch_one(pool).await
}

/// What transactions paid, by transaction.
pub async fn matches(pool: &SqlitePool, transactions: &[i64]) -> Result<HashMap<i64, Vec<BankMatch>>, sqlx::Error> {
    type Row = (i64, i64, i64, String, String, String, i64);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.transaction_id, p.id, r.id, r.supplier, r.file_name, r.number, p.bank_cents FROM receipt_payments p
         JOIN receipts r ON r.id = p.receipt_id
         WHERE p.transaction_id IN (SELECT value FROM json_each(?1)) ORDER BY p.id",
    )
    .bind(serde_json::json!(transactions).to_string())
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<i64, Vec<BankMatch>> = HashMap::new();
    for (transaction, payment_id, receipt_id, supplier, file_name, number, bank_cents) in rows {
        let supplier = if supplier.is_empty() { file_name } else { supplier };
        out.entry(transaction).or_default().push(BankMatch { payment_id, receipt_id, supplier, number, bank_cents });
    }
    Ok(out)
}

/// A receipt as the bank page names it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Label {
    pub id: i64,
    pub state: String,
    pub supplier: String,
    supplier_key: String,
    pub file_name: String,
    pub number: String,
    number_key: String,
    pub receipt_date: Option<String>,
    pub currency: String,
    pub total_cents: Option<i64>,
    booked_cents: Option<i64>,
    iban: String,
    pub paid_cents: i64,
}

impl Label {
    pub fn name(&self) -> &str {
        if self.supplier.is_empty() {
            &self.file_name
        } else {
            &self.supplier
        }
    }

    /// What is left to pay; `None` while nobody typed in the total.
    pub fn open(&self) -> Option<i64> {
        self.total_cents.map(|t| (t - self.paid_cents).max(0))
    }

    fn candidate(&self) -> Candidate {
        Candidate {
            id: self.id,
            supplier: self.supplier.clone(),
            supplier_key: self.supplier_key.clone(),
            number_key: self.number_key.clone(),
            currency: self.currency.clone(),
            open: self.open().unwrap_or(0),
            booked: self.booked_cents,
            date: self.receipt_date.as_deref().and_then(|d| d.parse().ok()),
            iban: compact(&self.iban),
        }
    }
}

/// Receipts a transaction can be matched with: not set aside, and with
/// something to pay or a payment entered by hand.
const RECEIPTS: &str = "SELECT * FROM (
    SELECT r.id, r.state, r.supplier, r.supplier_key, r.file_name, r.number, r.number_key, r.receipt_date, r.currency, r.total_cents,
           r.booked_cents, r.note, r.created_at, COALESCE(json_extract(e.data, '$.iban'), '') AS iban,
           COALESCE((SELECT SUM(p.amount_cents) FROM receipt_payments p WHERE p.receipt_id = r.id), 0) AS paid_cents,
           EXISTS (SELECT 1 FROM receipt_payments p WHERE p.receipt_id = r.id AND p.transaction_id IS NULL AND p.amount_cents > 0) AS by_hand
    FROM receipts r LEFT JOIN receipt_einvoices e ON e.receipt_id = r.id
    WHERE r.state IN ('inbox', 'checked') AND r.file_id IS NOT NULL)
    WHERE (total_cents IS NULL OR total_cents > paid_cents OR (by_hand AND total_cents > 0))";

/// Open transactions with what the matching says about each.
pub struct Proposals {
    pub rows: Vec<(Transaction, Found)>,
    pub receipts: HashMap<i64, Label>,
    /// Payments entered by hand, by id: the receipt and the day.
    pub manual: HashMap<i64, (i64, String)>,
}

pub async fn proposals(state: &AppState, who: &Person) -> AppResult<Proposals> {
    let open = transactions(state, who, View::Open, -1).await?;
    let labels: Vec<Label> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{RECEIPTS} ORDER BY receipt_date, id"))).fetch_all(&state.pool).await?;
    let by_hand: Vec<(i64, i64, i64, String)> = sqlx::query_as(
        "SELECT id, receipt_id, amount_cents, paid_on FROM receipt_payments
         WHERE transaction_id IS NULL AND amount_cents > 0 AND paid_on >= date(?1, '-8 days') AND paid_on <= date(?2, '+8 days')
         ORDER BY paid_on, id",
    )
    .bind(open.last().map(|t| t.booked_on.clone()))
    .bind(open.first().map(|t| t.booked_on.clone()))
    .fetch_all(&state.pool)
    .await?;
    let known_payees: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT t.payee_iban, r.supplier_key FROM receipt_payments p JOIN bank_transactions t ON t.id = p.transaction_id
         JOIN receipts r ON r.id = p.receipt_id WHERE t.payee_iban <> '' AND r.supplier_key <> ''",
    )
    .fetch_all(&state.pool)
    .await?;
    let input = Input {
        receipts: labels.iter().map(Label::candidate).collect(),
        manual: by_hand
            .iter()
            .filter_map(|(payment_id, receipt_id, amount, day)| {
                Some(Manual { payment_id: *payment_id, receipt_id: *receipt_id, amount: *amount, paid_on: day.parse().ok()? })
            })
            .collect(),
        known_payees: known_payees.into_iter().collect(),
    };
    let txs: Vec<Tx> = open.iter().map(Transaction::as_tx).collect();
    let found = tokio::task::spawn_blocking(move || matching::run(&txs, &input)).await.map_err(|e| AppError::Internal(e.into()))?;
    Ok(Proposals {
        rows: open.into_iter().zip(found).collect(),
        receipts: labels.into_iter().map(|l| (l.id, l)).collect(),
        manual: by_hand.into_iter().map(|(id, receipt, _, day)| (id, (receipt, day))).collect(),
    })
}

/// Receipts to choose from for one transaction: those with its amount
/// first, then the closest in time.
pub async fn choices(state: &AppState, who: &Person, t: &Transaction, words: &str, limit: i64) -> AppResult<Vec<Label>> {
    who.require_manage()?;
    let mut q = sqlx::QueryBuilder::new(RECEIPTS);
    for word in words.split_whitespace().take(8) {
        let pattern = format!("%{}%", word.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        q.push(" AND (supplier || ' ' || number || ' ' || note || ' ' || file_name) LIKE ").push_bind(pattern).push(" ESCAPE '\\'");
    }
    q.push(" ORDER BY (currency = ").push_bind(t.currency.clone());
    q.push(" AND COALESCE(total_cents, 0) - paid_cents = ").push_bind(t.open());
    q.push(") DESC, abs(julianday(COALESCE(receipt_date, substr(created_at, 1, 10))) - julianday(").push_bind(t.booked_on.clone());
    q.push(")), id LIMIT ").push_bind(limit);
    Ok(q.build_query_as().fetch_all(&state.pool).await?)
}

/// Transactions of a view for the REST API.
pub async fn list(state: &AppState, who: &Person, view: View, limit: usize) -> AppResult<Vec<BankTransaction>> {
    let rows: Vec<(Transaction, Found)> = match view {
        View::Open => proposals(state, who).await?.rows.into_iter().take(limit).collect(),
        _ => transactions(state, who, view, limit as i64).await?.into_iter().map(|t| (t, Found::default())).collect(),
    };
    let ids: Vec<i64> = rows.iter().map(|(t, _)| t.id).collect();
    let mut matches = matches(&state.pool, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|(t, found)| BankTransaction {
            id: t.id,
            open_cents: t.open(),
            matches: matches.remove(&t.id).unwrap_or_default(),
            suggestion: found.suggestion.map(|s| BankSuggestion {
                sure: s.sure,
                reason: s.reason.key().into(),
                confirm: request(&s.action),
            }),
            booked_on: t.booked_on,
            amount_cents: t.amount_cents,
            currency: t.currency,
            payee_name: t.payee_name,
            payee_iban: t.payee_iban,
            purpose: t.purpose,
            set_aside_at: t.set_aside_at,
        })
        .collect())
}

/// A suggestion as the request that confirms it.
pub fn request(action: &Action) -> MatchTransaction {
    match action {
        Action::Record(shares) => MatchTransaction {
            receipts: shares.iter().map(|(id, cents)| ReceiptShare { receipt_id: *id, bank_cents: Some(*cents) }).collect(),
            ..Default::default()
        },
        Action::Link(payments) => MatchTransaction { payments: payments.clone(), ..Default::default() },
    }
}

// ---- Confirming ----

async fn open_transaction(tx: &mut Write, id: i64) -> AppResult<Transaction> {
    let t = transaction_in(tx, id).await?;
    if t.set_aside_at.is_some() {
        return Err(refuse("bank-set-aside-done"));
    }
    Ok(t)
}

/// A payment entered by hand becomes the transaction's. The receipt's
/// history says nothing about it, because nothing about the receipt
/// changes.
async fn link(tx: &mut Write, who: &Person, t: &Transaction, payment_id: i64, left: i64) -> AppResult<(i64, i64)> {
    let found: Option<(i64, i64, String)> = sqlx::query_as(
        "SELECT p.receipt_id, p.amount_cents, r.currency FROM receipt_payments p JOIN receipts r ON r.id = p.receipt_id
         WHERE p.id = ?1 AND p.transaction_id IS NULL AND p.amount_cents > 0 AND r.state <> 'set_aside'",
    )
    .bind(payment_id)
    .fetch_optional(&mut **tx)
    .await?;
    let (receipt, amount, currency) = found.ok_or_else(|| refuse("bank-match-stale"))?;
    let cents = if currency == t.currency { amount } else { left };
    if cents <= 0 || cents > left {
        return Err(refuse("bank-too-much"));
    }
    sqlx::query("UPDATE receipt_payments SET transaction_id = ?1, bank_cents = ?2, recorded = 0 WHERE id = ?3")
        .bind(t.id)
        .bind(cents)
        .bind(payment_id)
        .execute(&mut **tx)
        .await?;
    tracing::info!(target: "audit", log = "audit", event = "bank.matched", transaction = t.id, receipt_id = receipt, payment = payment_id, by = %who.label);
    Ok((receipt, cents))
}

/// In another currency: what left the account is a detail of the receipt,
/// filled in while it can still be edited and nobody typed it.
async fn set_booked(tx: &mut Write, who: &Person, t: &Transaction, r: &Receipt, cents: i64) -> AppResult<()> {
    if r.state != STATE_INBOX || r.booked_cents.is_some() || t.currency != tiny_core::org::default_currency() {
        return Ok(());
    }
    sqlx::query("UPDATE receipts SET booked_cents = ?1 WHERE id = ?2").bind(cents).bind(r.id).execute(&mut **tx).await?;
    let change = Change { field: "booked".into(), from: String::new(), to: cents_text(cents) };
    db::add_event(tx, r.id, &who.label, "changed", &[change]).await?;
    Ok(())
}

/// Match a transaction with receipts, all of it or nothing: what a person
/// confirmed or typed. The page may be old, so every amount is checked
/// again.
pub async fn assign(state: &AppState, who: &Person, id: i64, input: &MatchTransaction) -> AppResult<()> {
    who.require_manage()?;
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let t = open_transaction(&mut tx, id).await?;
    if input.receipts.is_empty() && input.payments.is_empty() {
        return Err(refuse("bank-match-empty"));
    }
    let mut seen = HashSet::new();
    if !input.receipts.iter().all(|s| seen.insert(s.receipt_id)) {
        return Err(refuse("bank-receipt-twice"));
    }
    let mut left = t.open();
    if left <= 0 {
        return Err(refuse("bank-already-matched"));
    }
    for payment in &input.payments {
        left -= link(&mut tx, who, &t, *payment, left).await?.1;
    }
    // What was typed goes first, the others share the rest in order.
    for cents in input.receipts.iter().filter_map(|s| s.bank_cents) {
        if cents <= 0 {
            return Err(refuse("bank-amount-invalid"));
        }
        if cents > left {
            return Err(refuse("bank-too-much"));
        }
        left -= cents;
    }
    for share in &input.receipts {
        let r = db::get(&mut tx, who, share.receipt_id).await.map_err(|_| refuse("bank-match-stale"))?;
        if r.state == STATE_SET_ASIDE {
            return Err(refuse("bank-match-stale"));
        }
        let name = if r.supplier.is_empty() { r.file_name.clone() } else { r.supplier.clone() };
        let named = |code: &'static str| validation_err(ValidationError::new(code).arg("value", name.clone()));
        if share.bank_cents.is_none() && left == 0 {
            return Err(named("bank-nothing-left"));
        }
        let foreign = r.currency != t.currency;
        // Without a total nobody knows what is open.
        let open = r.total_cents.map(|total| total - r.paid_cents);
        if open.is_some_and(|o| o <= 0) {
            // Entered by hand already?
            let wanted = share.bank_cents.unwrap_or(left);
            let by_hand = r.payments.iter().find(|p| !p.from_bank && p.amount_cents > 0 && (foreign || p.amount_cents == wanted));
            let payment = by_hand.ok_or_else(|| named("bank-receipt-settled"))?;
            link(&mut tx, who, &t, payment.id, wanted).await?;
            if share.bank_cents.is_none() {
                left -= wanted;
            }
            continue;
        }
        let cents = match (share.bank_cents, open) {
            (Some(cents), Some(open)) if !foreign && cents > open => return Err(named("bank-receipt-settled")),
            (Some(cents), _) => cents,
            (None, open) => {
                let cents = open.filter(|_| !foreign).map_or(left, |o| o.min(left));
                left -= cents;
                cents
            }
        };
        let amount_cents = match open {
            Some(open) if foreign => open,
            None if foreign => return Err(named("bank-total-missing")),
            _ => cents,
        };
        let payment = NewPayment { paid_on: t.booked_on.clone(), amount_cents };
        payment.validate().map_err(validation_err)?;
        if foreign {
            set_booked(&mut tx, who, &t, &r, cents).await?;
        }
        let payment_id = service::add_payment_in(&mut tx, who, r.id, &payment).await?;
        sqlx::query("UPDATE receipt_payments SET transaction_id = ?1, bank_cents = ?2, recorded = 1 WHERE id = ?3")
            .bind(t.id)
            .bind(cents)
            .bind(payment_id)
            .execute(&mut *tx)
            .await?;
        tracing::info!(target: "audit", log = "audit", event = "bank.matched", transaction = t.id, receipt_id = r.id, payment = payment_id, by = %who.label);
    }
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Linked {
    id: i64,
    receipt_id: i64,
    transaction_id: i64,
    paid_on: String,
    amount_cents: i64,
    recorded: bool,
}

/// Take payments off their transaction. Those recorded by matching are
/// deleted; those entered by hand before stay on their receipts.
async fn unlink(tx: &mut Write, who: &Person, payments: &[Linked]) -> AppResult<()> {
    for p in payments {
        if p.recorded {
            let payment = Payment { id: p.id, paid_on: p.paid_on.clone(), amount_cents: p.amount_cents, from_bank: true };
            service::remove_payment_in(tx, who, p.receipt_id, &payment).await?;
        } else {
            sqlx::query("UPDATE receipt_payments SET transaction_id = NULL, bank_cents = NULL WHERE id = ?1")
                .bind(p.id)
                .execute(&mut **tx)
                .await?;
        }
        tracing::info!(target: "audit", log = "audit", event = "bank.unmatched", transaction = p.transaction_id, receipt_id = p.receipt_id, payment = p.id, by = %who.label);
    }
    Ok(())
}

const LINKED: &str = "SELECT id, receipt_id, transaction_id, paid_on, amount_cents, recorded FROM receipt_payments";

pub async fn undo(state: &AppState, who: &Person, id: i64) -> AppResult<()> {
    who.require_manage()?;
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    open_transaction(&mut tx, id).await?;
    let sql = format!("{LINKED} WHERE transaction_id = ?1 ORDER BY id");
    let linked: Vec<Linked> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(id).fetch_all(&mut *tx).await?;
    if linked.is_empty() {
        return Err(refuse("bank-not-matched"));
    }
    unlink(&mut tx, who, &linked).await?;
    tx.commit().await?;
    Ok(())
}

/// A receipt is set aside: what paid it is without a receipt again.
pub(crate) async fn release(tx: &mut Write, who: &Person, receipt: i64) -> AppResult<()> {
    let sql = format!("{LINKED} WHERE receipt_id = ?1 AND transaction_id IS NOT NULL ORDER BY id");
    let linked: Vec<Linked> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(receipt).fetch_all(&mut **tx).await?;
    unlink(tx, who, &linked).await
}

/// These need no receipt: salary, tax, private spending. Payee and text
/// are cleared unless a receipt accounts for a part. Ones that are matched
/// or set aside by now are passed over; returns how many were set aside.
pub async fn set_aside(state: &AppState, who: &Person, ids: &[i64]) -> AppResult<i64> {
    who.require_manage()?;
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let mut done = Vec::new();
    for id in ids {
        let t = match transaction_in(&mut tx, *id).await {
            Ok(t) if t.set_aside_at.is_none() && t.open() > 0 => t,
            Ok(_) | Err(AppError::NotFound(_)) => continue,
            Err(e) => return Err(e),
        };
        sqlx::query("UPDATE bank_transactions SET set_aside_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), set_aside_by = ?1 WHERE id = ?2")
            .bind(&who.label)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if t.used_cents == 0 {
            sqlx::query("UPDATE bank_transactions SET payee_name = '', payee_iban = '', purpose = '' WHERE id = ?1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        done.push(*id);
    }
    tx.commit().await?;
    for id in &done {
        tracing::info!(target: "audit", log = "audit", event = "bank.set_aside", transaction = id, by = %who.label);
    }
    Ok(done.len() as i64)
}

/// Back into the list. The text comes back with the next import of a
/// statement that has it.
pub async fn take_back(state: &AppState, who: &Person, id: i64) -> AppResult<()> {
    who.require_manage()?;
    let sql = "UPDATE bank_transactions SET set_aside_at = NULL, set_aside_by = '' WHERE id = ?1";
    if sqlx::query(sql).bind(id).execute(&state.pool).await?.rows_affected() == 0 {
        return Err(not_found());
    }
    tracing::info!(target: "audit", log = "audit", event = "bank.taken_back", transaction = id, by = %who.label);
    Ok(())
}

/// The view a request names.
pub fn view(name: &str) -> AppResult<View> {
    match name {
        "" => Ok(View::Open),
        v => View::parse(v).ok_or_else(|| AppError::bad_request_code("bank-view-unknown", tr_en().t("bank-view-unknown"))),
    }
}
