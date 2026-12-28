//! What can be done with a receipt, for the REST API and the pages.
//!
//! The original lies in tiny-files, attached to the receipt, and
//! tiny-files asks this app who may see it (ADR 62). So a receipt is
//! created before its file is stored, and its file goes before it does.

use sqlx::{Sqlite, Transaction};
use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::http::ApiError;
use tiny_files_client::api::{FileMeta, LockFile, Target};

use crate::access::Person;
use crate::einvoice::{self, Found};
use crate::i18n::{tr_en, validation_err};
use crate::{db, AppState};

/// The file types a receipt can be, by the first bytes: what a browser
/// or a file name claims doesn't count.
pub fn receipt_type(content: &[u8]) -> Option<&'static str> {
    if content.starts_with(b"%PDF-") {
        return Some("application/pdf");
    }
    if content.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if content.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    // E-invoices start with the XML declaration, maybe after a byte order mark.
    content.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(content).starts_with(b"<?xml").then_some("application/xml")
}

pub(crate) fn coded(code: &str) -> AppError {
    AppError::bad_request_code(code, tr_en().t(code))
}

pub(crate) fn conflict(code: &str) -> AppError {
    AppError::conflict_coded(code, Vec::new(), tr_en().t(code))
}

pub fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("receipt not found".into()),
        e => e.into(),
    }
}

/// The code in an answer of tiny-files.
fn files_code(e: &ApiError) -> String {
    let ApiError::Status { body, .. } = e else {
        return String::new();
    };
    let body: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    body["code"].as_str().unwrap_or_default().to_string()
}

/// A refusal of tiny-files in our words. What it can't answer right now
/// (down, not installed) is 503 with a message that says so.
pub(crate) fn files_err(e: ApiError) -> AppError {
    match files_code(&e).as_str() {
        "file-locked" => return conflict("file-locked"),
        "file-changed" => return conflict("file-changed"),
        "upload-over-quota" => return coded("files-full"),
        "upload-too-large" => return coded("file-too-large"),
        _ => {}
    }
    if e.status() == Some(404) {
        return conflict("file-missing");
    }
    tracing::warn!("tiny-files: {e}");
    AppError::Unavailable(tr_en().t("files-unavailable"))
}

fn target(id: i64) -> Target {
    Target::new("books", "receipt", id)
}

/// Whether `who` may change what the receipt says: whoever manages
/// receipts, and until its first check whoever handed it in.
pub fn may_edit(who: &Person, r: &Receipt) -> bool {
    r.state == STATE_INBOX && (who.manages || !r.file_locked)
}

/// Whether the receipt and its original can go: not once it was checked.
pub fn may_delete(who: &Person, r: &Receipt) -> bool {
    !r.file_locked && (r.state == STATE_INBOX || (r.state == STATE_SET_ASIDE && who.manages))
}

/// Payments come after checking too: an invoice is often paid later.
pub fn may_pay(who: &Person, r: &Receipt) -> bool {
    may_edit(who, r) || (r.state == STATE_CHECKED && who.manages)
}

pub async fn get(state: &AppState, who: &Person, id: i64) -> AppResult<Receipt> {
    db::get(&mut *state.pool.acquire().await?, who, id).await.map_err(not_found)
}

/// A write to one receipt: a transaction that holds the write lock, and
/// the receipt as `who` sees it.
async fn open(state: &AppState, who: &Person, id: i64) -> AppResult<(Transaction<'static, Sqlite>, Receipt)> {
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let receipt = db::get(&mut tx, who, id).await.map_err(not_found)?;
    Ok((tx, receipt))
}

fn check_seen(r: &Receipt, revision: i64) -> AppResult<()> {
    if r.revision == revision {
        Ok(())
    } else {
        Err(conflict("receipt-changed"))
    }
}

fn audit(event: &str, id: i64, who: &Person) {
    tracing::info!(target: "audit", log = "audit", event = %event, receipt_id = id, by = %who.label);
}

// ---- Handing in ----

/// One file becomes one receipt in the inbox. If the file can't be
/// stored, no receipt stays behind.
pub async fn hand_in(state: &AppState, who: &Person, name: &str, content: Vec<u8>) -> AppResult<Receipt> {
    hand_in_from(state, who, name, content, None).await
}

/// The same for a file that came with a mail.
pub(crate) async fn hand_in_from(state: &AppState, who: &Person, name: &str, content: Vec<u8>, mail: Option<i64>) -> AppResult<Receipt> {
    if content.is_empty() {
        return Err(coded("file-empty"));
    }
    if content.len() > MAX_FILE_BYTES {
        return Err(coded("file-too-large"));
    }
    let Some(content_type) = receipt_type(&content) else {
        return Err(coded("file-type"));
    };
    let name = tiny_files_client::api::clean_upload_name(name);
    let id = db::insert(&state.pool, who, &name, content_type, &tiny_core::org::default_currency(), mail).await?;
    let files = state.files_as(who);
    let found = einvoice::read(content_type, content.clone()).await;
    let stored = match files.upload_attachment(&target(id), &name, content).await {
        Ok(f) => f,
        Err(e) => {
            db::delete(&state.pool, id).await?;
            return Err(match e.status() {
                // Not "the file is gone": it never got there.
                Some(404) => files_err(ApiError::Transport(e.to_string())),
                _ => files_err(e),
            });
        }
    };
    let saved = async {
        let mut tx = tiny_core::db::begin_write(&state.pool).await?;
        db::set_file(&mut tx, id, &original(&stored)).await?;
        db::add_event(&mut tx, id, &who.label, "handed_in", &[]).await?;
        db::set_einvoice(&mut tx, id, &found).await?;
        if let Found::Invoice(i) = &found {
            // What it says goes into the form, for a person to check.
            let empty = db::get(&mut tx, who, id).await?;
            let input = einvoice::suggest(i, &empty);
            db::save(&mut tx, id, &input).await?;
            db::add_event(&mut tx, id, &who.label, "einvoice_read", &changes(&empty, &input, Default::default())).await?;
        }
        tx.commit().await
    }
    .await;
    if let Err(e) = saved {
        if let Err(e) = files.delete(stored.id).await {
            tracing::warn!("file {} of receipt {id} stays in tiny-files: {e}", stored.id);
        }
        db::delete(&state.pool, id).await?;
        return Err(e.into());
    }
    audit("receipt.handed_in", id, who);
    get(state, who, id).await
}

fn original(f: &FileMeta) -> db::Original<'_> {
    db::Original { file_id: f.id, name: &f.name, content_type: &f.content_type, size: f.size, sha256: &f.sha256 }
}

/// The original's content, as `who` may see it in tiny-files.
pub async fn download(state: &AppState, who: &Person, r: &Receipt) -> AppResult<Vec<u8>> {
    let file = r.file_id.ok_or_else(|| conflict("file-missing"))?;
    // tiny-files shows guests no attachments; whoever gets here may see
    // the receipt.
    let files = if who.adviser { state.files_as_app() } else { state.files_as(who) };
    files.download(file).await.map_err(files_err)
}

/// Remove a receipt that was never checked. Its original goes to the
/// trash of tiny-files, which empties itself.
pub async fn delete(state: &AppState, who: &Person, id: i64) -> AppResult<()> {
    let r = get(state, who, id).await?;
    if !may_delete(who, &r) {
        return Err(conflict(if r.file_locked { "receipt-stays" } else { "receipt-closed" }));
    }
    if let Some(file) = r.file_id {
        match state.files_as(who).delete(file).await {
            Ok(()) => {}
            // Gone already, by hand: nothing is left to remove.
            Err(e) if e.status() == Some(404) => {}
            Err(e) => return Err(files_err(e)),
        }
    }
    db::delete(&state.pool, id).await?;
    audit("receipt.deleted", id, who);
    Ok(())
}

// ---- Typing in ----

fn lines_text(lines: &[TaxLine]) -> String {
    let line = |t: &TaxLine| format!("{} %: {} + {}", rate_text(t.rate_bp), cents_text(t.net_cents), cents_text(t.tax_cents));
    lines.iter().map(line).collect::<Vec<_>>().join("; ")
}

/// What differs, for the history.
fn changes(old: &Receipt, new: &ReceiptInput, category: (String, String)) -> Vec<Change> {
    let date = |d: &Option<String>| d.clone().unwrap_or_default();
    let cents = |c: Option<i64>| c.map(cents_text).unwrap_or_default();
    let project = |p: Option<i64>| p.map(|p| format!("#{p}")).unwrap_or_default();
    let pairs = [
        ("supplier", old.supplier.clone(), new.supplier.clone()),
        ("vat-id", old.supplier_vat_id.clone(), new.supplier_vat_id.clone()),
        ("number", old.number.clone(), new.number.clone()),
        ("date", date(&old.receipt_date), date(&new.receipt_date)),
        ("service-from", date(&old.service_from), date(&new.service_from)),
        ("service-to", date(&old.service_to), date(&new.service_to)),
        ("currency", old.currency.clone(), new.currency.clone()),
        ("total", cents(old.total_cents), cents(new.total_cents)),
        ("booked", cents(old.booked_cents), cents(new.booked_cents)),
        ("tax-case", old.tax_case.clone(), new.tax_case.clone()),
        ("category", category.0, category.1),
        ("project", project(old.project_id), project(new.project_id)),
        ("taxes", lines_text(&old.taxes), lines_text(&new.taxes)),
        ("note", old.note.clone(), new.note.clone()),
    ];
    pairs.into_iter().filter(|(_, a, b)| a != b).map(|(f, from, to)| Change { field: f.into(), from, to }).collect()
}

pub async fn update(state: &AppState, who: &Person, id: i64, input: ReceiptInput) -> AppResult<Receipt> {
    let input = input.normalized();
    input.validate().map_err(validation_err)?;
    let (mut tx, old) = open(state, who, id).await?;
    if !may_edit(who, &old) {
        return Err(conflict("receipt-closed"));
    }
    check_seen(&old, input.revision)?;
    let mut names = [String::new(), String::new()];
    for (name, category) in names.iter_mut().zip([old.category_id, input.category_id]) {
        if let Some(c) = category {
            let c = db::get_category(&mut tx, c).await.map_err(|_| coded("category-unknown"))?;
            *name = if c.name.is_empty() { c.key.unwrap_or_default() } else { c.name };
        }
    }
    let [from, to] = names;
    let changes = changes(&old, &input, (from, to));
    if !changes.is_empty() {
        db::save(&mut tx, id, &input).await?;
        db::add_event(&mut tx, id, &who.label, "changed", &changes).await?;
    }
    // Whatever was read from the file, the person has decided now.
    crate::reading::forget_suggestion(&mut tx, id).await?;
    // The tick in the form; it isn't there any more once something is paid.
    if let (true, true, Some(day), Some(total)) = (input.paid_on_the_spot, old.payments.is_empty(), input.receipt_date, input.total_cents) {
        add_payment_in(&mut tx, who, id, &NewPayment { paid_on: day, amount_cents: total }).await?;
    }
    tx.commit().await?;
    if !changes.is_empty() {
        audit("receipt.changed", id, who);
    }
    get(state, who, id).await
}

// ---- Payments ----

fn payment_change(paid_on: &str, cents: i64) -> String {
    format!("{paid_on}: {}", cents_text(cents))
}

/// Returns the payment's id.
pub(crate) async fn add_payment_in(tx: &mut Transaction<'static, Sqlite>, who: &Person, id: i64, p: &NewPayment) -> AppResult<i64> {
    let payment = db::insert_payment(tx, id, p).await?;
    let change = Change { field: "payment".into(), from: String::new(), to: payment_change(&p.paid_on, p.amount_cents) };
    db::add_event(tx, id, &who.label, "payment_added", &[change]).await?;
    audit("receipt.payment_added", id, who);
    Ok(payment)
}

pub(crate) async fn remove_payment_in(tx: &mut Transaction<'static, Sqlite>, who: &Person, id: i64, p: &Payment) -> AppResult<()> {
    db::delete_payment(tx, id, p.id).await?;
    let change = Change { field: "payment".into(), from: payment_change(&p.paid_on, p.amount_cents), to: String::new() };
    db::add_event(tx, id, &who.label, "payment_removed", &[change]).await?;
    audit("receipt.payment_removed", id, who);
    Ok(())
}

pub async fn add_payment(state: &AppState, who: &Person, id: i64, input: &NewPayment) -> AppResult<Receipt> {
    input.validate().map_err(validation_err)?;
    let (mut tx, r) = open(state, who, id).await?;
    if !may_pay(who, &r) {
        return Err(conflict("receipt-closed"));
    }
    add_payment_in(&mut tx, who, id, input).await?;
    tx.commit().await?;
    get(state, who, id).await
}

pub async fn remove_payment(state: &AppState, who: &Person, id: i64, payment: i64) -> AppResult<Receipt> {
    let (mut tx, r) = open(state, who, id).await?;
    if !may_pay(who, &r) {
        return Err(conflict("receipt-closed"));
    }
    let Some(p) = r.payments.iter().find(|p| p.id == payment) else {
        return Err(AppError::NotFound("payment not found".into()));
    };
    // Whoever matched it with the bank decides about it (ADR 98).
    if p.from_bank && !who.manages {
        return Err(conflict("receipt-closed"));
    }
    remove_payment_in(&mut tx, who, id, p).await?;
    tx.commit().await?;
    get(state, who, id).await
}

// ---- Checking ----

/// A person has compared the receipt with its original. The original is
/// locked first: a checked receipt whose original can still change must
/// not exist, the other way round does no harm.
pub async fn check(state: &AppState, who: &Person, id: i64, revision: i64) -> AppResult<Receipt> {
    who.require_manage()?;
    let r = get(state, who, id).await?;
    if r.state != STATE_INBOX {
        return Err(conflict("receipt-closed"));
    }
    check_seen(&r, revision)?;
    if let Some(problem) = r.problems().into_iter().next() {
        return Err(validation_err(problem));
    }
    let file_id = r.file_id.ok_or_else(|| conflict("file-missing"))?;
    let lock = LockFile { file_id, target: target(id).to_string(), sha256: r.sha256.clone(), by: who.label.clone() };
    if let Err(e) = state.files_as_app().lock(&lock).await {
        if files_code(&e) == "file-changed" {
            refresh_original(state, who, id, file_id).await?;
        }
        return Err(files_err(e));
    }
    db::set_locked(&state.pool, id).await?;

    let (mut tx, now) = open(state, who, id).await?;
    if now.state != STATE_INBOX {
        return Err(conflict("receipt-closed"));
    }
    check_seen(&now, revision)?;
    db::set_state(&mut tx, id, STATE_CHECKED, Some(&who.label)).await?;
    db::add_event(&mut tx, id, &who.label, "checked", &[]).await?;
    tx.commit().await?;
    audit("receipt.checked", id, who);
    get(state, who, id).await
}

/// Someone replaced the original in tiny-files: take over what is there
/// now, so the person sees that one before they check again.
async fn refresh_original(state: &AppState, who: &Person, id: i64, file_id: i64) -> AppResult<()> {
    let files = state.files_as_app();
    let now = files.get(file_id).await.map_err(files_err)?;
    let content = files.download(file_id).await.map_err(files_err)?;
    let found = einvoice::read(receipt_type(&content).unwrap_or_default(), content).await;
    let (mut tx, r) = open(state, who, id).await?;
    if r.sha256 != now.sha256 {
        db::set_file(&mut tx, id, &original(&now)).await?;
        // The typed details stay; the page points out where they differ.
        db::set_einvoice(&mut tx, id, &found).await?;
        crate::reading::forget_suggestion(&mut tx, id).await?;
        db::add_event(&mut tx, id, &who.label, "file_replaced", &[]).await?;
        tx.commit().await?;
    }
    Ok(())
}

/// Not for the books: a duplicate, something private.
pub async fn set_aside(state: &AppState, who: &Person, id: i64, revision: i64) -> AppResult<Receipt> {
    move_to(state, who, id, revision, &[STATE_INBOX], STATE_SET_ASIDE, "set_aside").await
}

/// Back into the inbox, to be corrected. The original stays locked.
pub async fn reopen(state: &AppState, who: &Person, id: i64, revision: i64) -> AppResult<Receipt> {
    move_to(state, who, id, revision, &[STATE_CHECKED, STATE_SET_ASIDE], STATE_INBOX, "reopened").await
}

async fn move_to(state: &AppState, who: &Person, id: i64, revision: i64, from: &[&str], to: &str, event: &str) -> AppResult<Receipt> {
    who.require_manage()?;
    let (mut tx, r) = open(state, who, id).await?;
    if !from.contains(&r.state.as_str()) {
        return Err(conflict("receipt-closed"));
    }
    check_seen(&r, revision)?;
    if to == STATE_SET_ASIDE {
        crate::bank::release(&mut tx, who, id).await?;
    }
    db::set_state(&mut tx, id, to, None).await?;
    db::add_event(&mut tx, id, &who.label, event, &[]).await?;
    tx.commit().await?;
    audit(&format!("receipt.{event}"), id, who);
    get(state, who, id).await
}

// ---- The tax adviser's group ----

/// Whose guests read the checked receipts (ADR 88); 0: nobody's.
pub async fn set_adviser_group(state: &AppState, who: &Person, group: i64) -> AppResult<()> {
    who.require_manage()?;
    if group != 0 {
        // Without tiny-auth nobody can say whether the group exists.
        let known = state.auth.list_groups().await.map_err(|e| {
            tracing::warn!("tiny-auth: {e}");
            coded("adviser-groups-unavailable")
        })?;
        if !known.is_some_and(|k| k.iter().any(|g| g.id == group)) {
            return Err(coded("adviser-group-unknown"));
        }
    }
    tiny_core::settings::save(&state.pool, "books", &[(crate::access::ADVISER_GROUP, group.to_string())], &who.label).await?;
    Ok(())
}

// ---- Categories ----

pub async fn create_category(state: &AppState, who: &Person, input: &CategoryInput) -> AppResult<Category> {
    who.require_manage()?;
    input.validate().map_err(validation_err)?;
    let name = input.name.trim();
    if name.is_empty() {
        return Err(coded("category-name-required"));
    }
    let c = db::insert_category(&state.pool, name).await?;
    tracing::info!(target: "audit", log = "audit", event = "category.created", category_id = c.id, by = %who.label);
    Ok(c)
}

pub async fn update_category(state: &AppState, who: &Person, id: i64, input: &CategoryInput) -> AppResult<Category> {
    who.require_manage()?;
    input.validate().map_err(validation_err)?;
    let current = db::get_category(&mut *state.pool.acquire().await?, id).await.map_err(|e| match e {
        sqlx::Error::RowNotFound => AppError::NotFound("category not found".into()),
        e => e.into(),
    })?;
    let name = input.name.trim();
    if name.is_empty() && current.key.is_none() {
        return Err(coded("category-name-required"));
    }
    let c = db::update_category(&state.pool, id, name, input.archived).await?;
    tracing::info!(target: "audit", log = "audit", event = "category.changed", category_id = id, by = %who.label);
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_a_receipt_can_be() {
        assert_eq!(receipt_type(b"%PDF-1.7 ..."), Some("application/pdf"));
        assert_eq!(receipt_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(receipt_type(b"\x89PNG\r\n\x1a\n.."), Some("image/png"));
        assert_eq!(receipt_type(b"<?xml version=\"1.0\"?><Invoice/>"), Some("application/xml"));
        assert_eq!(receipt_type(b"\xEF\xBB\xBF<?xml version=\"1.0\"?>"), Some("application/xml"));
        // HEIC, HTML, SVG without a declaration, a script, nothing.
        for no in [&b"\0\0\0\x18ftypheic"[..], b"<html>", b"<svg xmlns=\"x\">", b"#!/bin/sh", b""] {
            assert_eq!(receipt_type(no), None);
        }
    }

    #[test]
    fn names_and_numbers_compare_without_their_punctuation() {
        assert_eq!(db::key("MÜLLER  GmbH & Co."), db::key("Müller gmbh&co"));
        assert_eq!(db::key("RE-2027/001"), "re2027001");
    }
}
