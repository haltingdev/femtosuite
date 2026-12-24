//! Quotes (plan quotes.md, ADR 64): drafts, finalising with number and
//! snapshot, versions and the PDF. Shared by the REST API and the web
//! UI. Quotes have tables of their own; what they share with invoices
//! is the line type, the totals, the recipient's snapshot and the PDF.

use sqlx::SqlitePool;
use tiny_core::error::{AppError, AppResult};
use tiny_orders_api::*;

use crate::crm::Snapshot;
use crate::db::{self, Tx};
use crate::invoices::Outcome;
use crate::AppState;

// ---- Reading ----

pub async fn get(pool: &SqlitePool, id: i64) -> Result<Quote, sqlx::Error> {
    sqlx::query_as("SELECT * FROM quotes WHERE id = ?1").bind(id).fetch_one(pool).await
}

pub async fn lines(pool: &SqlitePool, id: i64) -> Result<Vec<QuoteLine>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM quote_lines WHERE quote_id = ?1 ORDER BY position, id").bind(id).fetch_all(pool).await
}

/// Newest first. `filter` is one of `QUOTE_FILTERS`, `deal` a tiny-crm
/// deal; `None` is all.
pub async fn list(state: &AppState, filter: Option<&str>, deal: Option<i64>) -> AppResult<Vec<QuoteView>> {
    let today = crate::clock::today().to_string();
    let quotes: Vec<Quote> = sqlx::query_as(
        "SELECT * FROM quotes
         WHERE (?1 IS NULL
            OR (?1 = 'expired' AND status = 'open' AND valid_until < ?2)
            OR (?1 = 'open' AND status = 'open' AND valid_until >= ?2)
            OR (?1 NOT IN ('open', 'expired') AND status = ?1))
           AND (?3 IS NULL OR crm_deal_id = ?3)
         ORDER BY COALESCE(finalised_on, substr(created_at, 1, 10)) DESC, id DESC",
    )
    .bind(filter)
    .bind(&today)
    .bind(deal)
    .fetch_all(&state.pool)
    .await?;
    Ok(views(state, quotes).await)
}

/// The recipient's names: a finalised quote has them in its snapshot, a
/// draft's come from tiny-crm (ADR 5).
async fn views(state: &AppState, quotes: Vec<Quote>) -> Vec<QuoteView> {
    let today = crate::clock::today().to_string();
    let drafts = || quotes.iter().filter(|q| q.snapshot.is_none());
    let companies = state.crm.company_names(&drafts().filter_map(|q| q.crm_company_id).collect::<Vec<_>>()).await;
    let contacts = state.crm.contact_names(&drafts().filter_map(|q| q.crm_contact_id).collect::<Vec<_>>()).await;
    quotes
        .into_iter()
        .map(|quote| {
            let (company_name, contact_name) = match snapshot(&quote) {
                Some(s) => (s.company_name, s.contact_name),
                None => (
                    quote.crm_company_id.and_then(|id| companies.get(&id).cloned()),
                    quote.crm_contact_id.and_then(|id| contacts.get(&id).cloned()),
                ),
            };
            QuoteView { display_number: quote.display_number(), expired: quote.is_expired(&today), quote, company_name, contact_name }
        })
        .collect()
}

/// What a finalised quote said about both parties.
pub fn snapshot(quote: &Quote) -> Option<Snapshot> {
    serde_json::from_str(quote.snapshot.as_deref()?).ok()
}

async fn versions(pool: &SqlitePool, quote: &Quote) -> Result<Vec<QuoteVersion>, sqlx::Error> {
    // A first draft has no number yet, and no other versions.
    let all: Vec<Quote> = sqlx::query_as("SELECT * FROM quotes WHERE id = ?1 OR number = ?2 ORDER BY version")
        .bind(quote.id)
        .bind(&quote.number)
        .fetch_all(pool)
        .await?;
    Ok(all
        .into_iter()
        .map(|q| QuoteVersion {
            id: q.id,
            version: q.version,
            display_number: q.display_number(),
            status: q.status,
            finalised_on: q.finalised_on,
            valid_until: q.valid_until,
            amount_cents: q.amount_cents,
        })
        .collect())
}

pub async fn detail(state: &AppState, mut quote: Quote) -> AppResult<QuoteDetail> {
    quote.project_id = crate::quote_links::project_of(&state.pool, &quote).await?;
    let lines = lines(&state.pool, quote.id).await?;
    let groups = totals(lines.iter().map(|l| (l.tax_category.as_str(), l.tax_rate_bp, l.net_cents))).groups;
    let versions = versions(&state.pool, &quote).await?;
    let quote = views(state, vec![quote]).await.into_iter().next().expect("one quote");
    let id = quote.quote.id;
    Ok(QuoteDetail {
        quote,
        lines,
        groups,
        versions,
        sends: sends(&state.pool, id).await?,
        invoices: invoices(&state.pool, id).await?,
        deal_updated: None,
    })
}

async fn sends(pool: &SqlitePool, id: i64) -> Result<Vec<QuoteSend>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM quote_sends WHERE quote_id = ?1 ORDER BY id").bind(id).fetch_all(pool).await
}

async fn invoices(pool: &SqlitePool, id: i64) -> Result<Vec<QuoteInvoice>, sqlx::Error> {
    sqlx::query_as("SELECT id, number, status FROM invoices WHERE quote_id = ?1 AND kind = 'invoice' ORDER BY id")
        .bind(id)
        .fetch_all(pool)
        .await
}

/// A draft as it is stored, for editing (the inverse of `save`).
pub fn draft_of(quote: &Quote, lines: &[QuoteLine]) -> QuoteDraft {
    QuoteDraft {
        crm_company_id: quote.crm_company_id,
        crm_contact_id: quote.crm_contact_id,
        title: quote.title.clone(),
        currency: quote.currency.clone(),
        tax_case: quote.tax_case.clone(),
        valid_until: quote.valid_until.clone(),
        text_before: quote.text_before.clone(),
        text_after: quote.text_after.clone(),
        lines: lines.iter().map(|l| PricedLine::from(l).to_input()).collect(),
    }
}

// ---- Drafts ----

/// Start a draft with the settings' texts and the seller's tax case.
pub async fn create(state: &AppState, input: &CreateQuote, by: &str) -> Outcome<Quote> {
    let defaults = db::quote_defaults(&state.pool).await?;
    let seller = db::get_seller(&state.pool).await?;
    let draft = QuoteDraft {
        crm_company_id: input.crm_company_id,
        crm_contact_id: input.crm_contact_id,
        title: input.title.trim().to_string(),
        currency: input.currency.clone().unwrap_or_else(tiny_core::org::default_currency),
        tax_case: if seller.small_business { "small_business" } else { "standard" }.into(),
        valid_until: None,
        text_before: defaults.quote_text_before,
        text_after: defaults.quote_text_after,
        lines: vec![],
    };
    draft.validate()?;
    let id = sqlx::query(
        "INSERT INTO quotes (title, crm_company_id, crm_contact_id, currency, tax_case, text_before, text_after, created_by,
                             crm_deal_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )
    .bind(&draft.title)
    .bind(draft.crm_company_id)
    .bind(draft.crm_contact_id)
    .bind(&draft.currency)
    .bind(&draft.tax_case)
    .bind(&draft.text_before)
    .bind(&draft.text_after)
    .bind(by)
    .bind(input.crm_deal_id)
    .execute(&state.pool)
    .await?
    .last_insert_rowid();
    Ok(get(&state.pool, id).await?)
}

/// Start a draft with its content in one go: all of it or nothing.
pub async fn create_draft(state: &AppState, input: &CreateQuoteDraft, by: &str) -> Outcome<Quote> {
    let quote = create(state, &input.start, by).await?;
    let mut draft = draft_of(&quote, &[]);
    draft.valid_until = input.valid_until.clone();
    if let Some(t) = &input.text_before {
        draft.text_before = t.clone();
    }
    if let Some(t) = &input.text_after {
        draft.text_after = t.clone();
    }
    draft.lines = input.lines.clone();
    match save(state, quote.id, &draft).await {
        Ok(q) => Ok(q),
        Err(e) => {
            sqlx::query("DELETE FROM quotes WHERE id = ?1 AND status = 'draft'").bind(quote.id).execute(&state.pool).await?;
            Err(e)
        }
    }
}

/// Replace a draft's header and lines. Whether it still is a draft is
/// checked in the transaction that writes.
pub async fn save(state: &AppState, id: i64, draft: &QuoteDraft) -> Outcome<Quote> {
    draft.validate()?;
    let mut draft = draft.clone();
    // Which line prices came from a rate (plan B24): today's rates.
    crate::rates::mark_rates(&state.pool, draft.crm_company_id, &draft.currency, None, &mut draft.lines).await?;
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    get_in(&mut tx, id).await?.validate_edit()?;
    let lines = draft.priced_lines();
    let t = line_totals(&lines);
    sqlx::query(
        "UPDATE quotes SET title = ?1, crm_company_id = ?2, crm_contact_id = ?3, currency = ?4, tax_case = ?5,
                valid_until = ?6, text_before = ?7, text_after = ?8, net_cents = ?9, tax_cents = ?10, amount_cents = ?11
         WHERE id = ?12 AND status = 'draft'",
    )
    .bind(draft.title.trim())
    .bind(draft.crm_company_id)
    .bind(draft.crm_contact_id)
    .bind(&draft.currency)
    .bind(&draft.tax_case)
    .bind(&draft.valid_until)
    .bind(draft.text_before.trim())
    .bind(draft.text_after.trim())
    .bind(t.net_cents)
    .bind(t.tax_cents)
    .bind(t.gross_cents)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM quote_lines WHERE quote_id = ?1").bind(id).execute(&mut *tx).await?;
    for l in &lines {
        sqlx::query(
            "INSERT INTO quote_lines (quote_id, position, text, quantity_milli, unit, unit_price_cents, tax_category,
                                      tax_rate_bp, exemption_reason, net_cents, service_type_id, rate_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )
        .bind(id)
        .bind(l.position)
        .bind(&l.text)
        .bind(l.quantity_milli)
        .bind(&l.unit)
        .bind(l.unit_price_cents)
        .bind(&l.tax_category)
        .bind(l.tax_rate_bp)
        .bind(&l.exemption_reason)
        .bind(l.net_cents)
        .bind(l.service_type_id)
        .bind(l.rate_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(get(&state.pool, id).await?)
}

/// Delete a draft. A quote that was finalised stays (Q4).
pub async fn delete(state: &AppState, id: i64, by: &str) -> Outcome<()> {
    let quote = get(&state.pool, id).await?;
    quote.validate_edit()?;
    let done = sqlx::query("DELETE FROM quotes WHERE id = ?1 AND status = 'draft'").bind(id).execute(&state.pool).await?;
    if done.rows_affected() == 0 {
        // Finalised (or deleted) since it was read above.
        get(&state.pool, id).await?.validate_edit()?;
    }
    tracing::info!(target: "audit", log = "audit", event = "quote.deleted", quote = id, number = %quote.display_number(), by = %by);
    Ok(())
}

// ---- Finalising and versions ----

async fn get_in(tx: &mut Tx<'_>, id: i64) -> Result<Quote, sqlx::Error> {
    sqlx::query_as("SELECT * FROM quotes WHERE id = ?1").bind(id).fetch_one(&mut **tx).await
}

/// Take the next quote number of `year` inside `tx`: `AN-2027-0001`,
/// counted apart from invoices and credit notes (Q2).
async fn next_number(tx: &mut Tx<'_>, year: i16) -> Result<String, sqlx::Error> {
    let seq: i64 = sqlx::query_scalar(
        "INSERT INTO quote_counters (year, last_number) VALUES (?1, 1)
         ON CONFLICT(year) DO UPDATE SET last_number = last_number + 1
         RETURNING last_number",
    )
    .bind(year)
    .fetch_one(&mut **tx)
    .await?;
    Ok(format!("AN-{year}-{seq:04}"))
}

/// Finalise a draft: the checks, the recipient from tiny-crm, then
/// number, date and snapshot in one transaction. The version it takes
/// the place of becomes `replaced` in the same transaction.
pub async fn finalise(state: &AppState, id: i64, by: &str) -> Outcome<Quote> {
    let today = crate::clock::today();
    let day = today.to_string();
    let quote = get(&state.pool, id).await?;
    quote.validate_edit()?;
    let seller = db::get_seller(&state.pool).await?;
    // Before asking tiny-crm; the transaction checks again.
    check_finalise(&quote, &lines(&state.pool, id).await?, &seller, &day)?;
    let mut snapshot = state
        .crm
        .snapshot(quote.crm_company_id, quote.crm_contact_id, Totals::default(), seller.clone())
        .await
        .ok_or_else(|| ValidationError::new("quote-recipient-unresolved"))?;
    snapshot.logo = crate::invoices::current_logo(state).await;
    let days = db::quote_defaults(&state.pool).await?.valid_days();

    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let current = get_in(&mut tx, id).await?;
    current.validate_edit()?;
    // Someone saved another recipient while tiny-crm was asked for this one.
    if (current.crm_company_id, current.crm_contact_id) != (quote.crm_company_id, quote.crm_contact_id) {
        return Err(ValidationError::new("quote-changed").into());
    }
    let lines: Vec<QuoteLine> =
        sqlx::query_as("SELECT * FROM quote_lines WHERE quote_id = ?1 ORDER BY position, id").bind(id).fetch_all(&mut *tx).await?;
    check_finalise(&current, &lines, &seller, &day)?;
    snapshot.totals = totals(lines.iter().map(|l| (l.tax_category.as_str(), l.tax_rate_bp, l.net_cents)));
    let json = serde_json::to_string(&snapshot).map_err(|e| AppError::Internal(e.into()))?;
    if let Some(old) = current.replaces_id {
        let done = sqlx::query("UPDATE quotes SET status = 'replaced' WHERE id = ?1 AND status IN ('open', 'declined')")
            .bind(old)
            .execute(&mut *tx)
            .await?;
        if done.rows_affected() == 0 {
            return Err(ValidationError::new("quote-replaces-accepted").into());
        }
    }
    let number = match current.number.clone() {
        Some(n) => n,
        None => next_number(&mut tx, today.year()).await?,
    };
    sqlx::query(
        "UPDATE quotes SET status = 'open', number = ?1, finalised_on = ?2, snapshot = ?3, valid_until = COALESCE(valid_until, ?4)
         WHERE id = ?5 AND status = 'draft'",
    )
    .bind(number)
    .bind(&day)
    .bind(json)
    .bind(crate::clock::plus_days(today, days as i32))
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let done = get(&state.pool, id).await?;
    tracing::info!(target: "audit", log = "audit", event = "quote.finalised", quote = id, number = %done.display_number(),
        amount_cents = done.amount_cents, by = %by);
    Ok(done)
}

/// Start the next version of an open or declined quote: a draft with
/// the same content. It gets a new date when it is finalised; until then
/// the old version still counts. A draft already started is returned.
pub async fn new_version(state: &AppState, id: i64, by: &str) -> Outcome<Quote> {
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let old = get_in(&mut tx, id).await?;
    old.validate_new_version()?;
    // Still open or declined, so a successor can only be a draft.
    if let Some(next) = sqlx::query_as::<_, Quote>("SELECT * FROM quotes WHERE replaces_id = ?1").bind(id).fetch_optional(&mut *tx).await? {
        return Ok(next);
    }
    let next = sqlx::query(
        "INSERT INTO quotes (number, version, replaces_id, title, crm_company_id, crm_contact_id, currency, tax_case,
                             text_before, text_after, net_cents, tax_cents, amount_cents, created_by, crm_deal_id)
         SELECT number, version + 1, id, title, crm_company_id, crm_contact_id, currency, tax_case,
                text_before, text_after, net_cents, tax_cents, amount_cents, ?2, crm_deal_id
         FROM quotes WHERE id = ?1",
    )
    .bind(id)
    .bind(by)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    sqlx::query(
        "INSERT INTO quote_lines (quote_id, position, text, quantity_milli, unit, unit_price_cents, tax_category,
                                  tax_rate_bp, exemption_reason, net_cents, service_type_id, rate_id)
         SELECT ?2, position, text, quantity_milli, unit, unit_price_cents, tax_category,
                tax_rate_bp, exemption_reason, net_cents, service_type_id, rate_id
         FROM quote_lines WHERE quote_id = ?1 ORDER BY position, id",
    )
    .bind(id)
    .bind(next)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let next = get(&state.pool, next).await?;
    tracing::info!(target: "audit", log = "audit", event = "quote.version_started", quote = next.id, number = %next.display_number(), by = %by);
    Ok(next)
}

// ---- Sending, the answer and the invoice (step 2) ----

/// Where a quote goes when nobody says: the contact, who asked for it,
/// before the address for invoices.
pub fn default_recipient(snapshot: &Snapshot) -> String {
    let contact = snapshot.contact_email.as_deref().map(str::trim).filter(|e| !e.is_empty());
    contact.or(snapshot.buyer.as_ref().map(|b| b.email.trim())).unwrap_or_default().to_string()
}

/// Send a quote by email: the PDF through the seller's tiny-crm mailbox
/// (as invoices, ADR 43). A draft is finalised first, once everything
/// that can be checked before is. Every attempt is logged; a failed one
/// leaves the quote open and says why.
pub async fn send(state: &AppState, id: i64, input: &SendQuote, by: &str) -> Outcome<QuoteSend> {
    let mut quote = get(&state.pool, id).await?;
    let is_draft = quote.status == "draft";
    if !is_draft {
        quote.validate_send(&crate::clock::today().to_string())?;
    }
    let seller = db::get_seller(&state.pool).await?;
    let Some(mailbox_id) = seller.send_mailbox_id else {
        return Err(ValidationError::new("invoice-send-no-mailbox").into());
    };
    let to = match input.to.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(to) => to.to_string(),
        None => {
            let snapshot = if is_draft {
                check_finalise(&quote, &lines(&state.pool, id).await?, &seller, &crate::clock::today().to_string())?;
                state.crm.snapshot(quote.crm_company_id, quote.crm_contact_id, Totals::default(), seller.clone()).await
            } else {
                snapshot(&quote)
            };
            default_recipient(&snapshot.ok_or_else(|| ValidationError::new("quote-recipient-unresolved"))?)
        }
    };
    if !is_plausible_email(&to) {
        return Err(ValidationError::new("email-invalid").arg("value", to.as_str()).into());
    }
    if is_draft {
        quote = finalise(state, id, by).await?;
    }
    let (file, bytes) = pdf(state, &quote).await?.ok_or_else(|| AppError::Internal(anyhow::anyhow!("quote {id} has no PDF")))?;
    let seller_name = snapshot(&quote).and_then(|s| s.seller).map(|s| s.name).unwrap_or(seller.name);

    let tr = crate::i18n::tr_de();
    let fmt = tiny_core::fmt::Fmt::new(tiny_core::i18n::Locale::De);
    let number = quote.display_number();
    let args: Vec<(String, String)> = vec![
        ("number".into(), number.clone()),
        ("seller".into(), seller_name.clone()),
        ("amount".into(), fmt.money(quote.amount_cents, &quote.currency)),
        ("date".into(), quote.valid_until.as_deref().map(|d| fmt.date(d)).unwrap_or_default()),
    ];
    let body = format!(
        "{}\n\n{}\n\n{}\n\n{}\n{seller_name}\n",
        tr.t("invoice-mail-greeting"),
        tr.t_code("quote-mail-text", &args),
        tr.t("quote-mail-questions"),
        tr.t("invoice-mail-closing"),
    );
    let attachments = vec![(file, "application/pdf".to_string(), bytes)];
    let result = state.crm.send_mail(mailbox_id, &to, &tr.t_code("quote-mail-subject", &args), &body, &attachments).await;
    let (ok, message_id, error) = match &result {
        Ok(message_id) => (true, message_id.as_str(), ""),
        Err(e) => (false, "", e.as_str()),
    };
    let record: QuoteSend = sqlx::query_as(
        "INSERT INTO quote_sends (quote_id, to_email, ok, message_id, error, sent_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING *",
    )
    .bind(id)
    .bind(&to)
    .bind(ok)
    .bind(message_id)
    .bind(error)
    .bind(by)
    .fetch_one(&state.pool)
    .await?;
    match result {
        Ok(message_id) => {
            tracing::info!(target: "audit", log = "audit", event = "quote.sent", quote = id, number = %number, to = %to, message_id = %message_id, by = %by);
            Ok(record)
        }
        Err(error) => {
            tracing::warn!(target: "audit", log = "audit", event = "quote.send_failed", quote = id, number = %number, to = %to, error = %error, by = %by);
            Err(ValidationError::new("quote-send-failed").arg("value", error).into())
        }
    }
}

/// Record what the customer said (Q6). Checked in the transaction that
/// writes: of two answers at once, the second finds the quote answered.
pub async fn answer(state: &AppState, id: i64, input: &AnswerQuote, by: &str) -> Outcome<Quote> {
    let today = crate::clock::today().to_string();
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let quote = get_in(&mut tx, id).await?;
    quote.check_answer(input, &today)?;
    let day = input.answered_on.as_deref().unwrap_or(&today);
    sqlx::query("UPDATE quotes SET status = ?1, answered_on = ?2, answer_note = ?3, answered_by = ?4 WHERE id = ?5 AND status = 'open'")
        .bind(&input.answer)
        .bind(day)
        .bind(input.note.trim())
        .bind(by)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let number = quote.display_number();
    if input.answer == "accepted" {
        tracing::info!(target: "audit", log = "audit", event = "quote.accepted", quote = id, number = %number, answered_on = %day, by = %by);
    } else {
        tracing::info!(target: "audit", log = "audit", event = "quote.declined", quote = id, number = %number, answered_on = %day, by = %by);
    }
    Ok(get(&state.pool, id).await?)
}

/// Take a recorded answer back: the quote is open again. Not while an
/// invoice was made from it.
pub async fn undo_answer(state: &AppState, id: i64, by: &str) -> Outcome<Quote> {
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let quote = get_in(&mut tx, id).await?;
    quote.validate_undo_answer()?;
    no_live_invoice(&mut tx, &quote).await?;
    sqlx::query("UPDATE quotes SET status = 'open', answered_on = NULL, answer_note = '', answered_by = '' WHERE id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "quote.answer_undone", quote = id, number = %quote.display_number(), was = %quote.status, by = %by);
    Ok(get(&state.pool, id).await?)
}

async fn no_live_invoice(tx: &mut Tx<'_>, quote: &Quote) -> Outcome<()> {
    let live: Option<QuoteInvoice> =
        sqlx::query_as("SELECT id, number, status FROM invoices WHERE quote_id = ?1 AND kind = 'invoice' AND status != 'cancelled'")
            .bind(quote.id)
            .fetch_optional(&mut **tx)
            .await?;
    match live {
        Some(i) => Err(ValidationError::new("quote-has-invoice").arg("invoice", i.number.unwrap_or_else(|| format!("#{}", i.id))).into()),
        None => Ok(()),
    }
}

/// The invoice draft for an accepted quote (Q7, Q8): its recipient,
/// currency, tax case and lines at the quote's prices. The service
/// period stays empty, so nobody issues with a guessed one.
pub async fn invoice(state: &AppState, id: i64, by: &str) -> Outcome<Invoice> {
    let quote = get(&state.pool, id).await?;
    quote.validate_invoice()?;
    let days = match state.crm.payment_terms(quote.crm_company_id, quote.crm_contact_id).await {
        Some(days) => days,
        None => db::get_seller(&state.pool).await?.payment_terms_days.unwrap_or(30),
    };
    let due = crate::clock::plus_days(crate::clock::today(), days as i32);
    let fmt = tiny_core::fmt::Fmt::new(tiny_core::i18n::Locale::De);
    // Printed on the invoice, so in the document's language.
    let note = crate::i18n::tr_de().t_code(
        "quote-invoice-note",
        &[
            ("number".to_string(), quote.display_number()),
            ("date".to_string(), quote.finalised_on.as_deref().map(|d| fmt.date(d)).unwrap_or_default()),
        ],
    );
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    // Again, in the transaction that writes.
    let quote = get_in(&mut tx, id).await?;
    quote.validate_invoice()?;
    no_live_invoice(&mut tx, &quote).await?;
    let lines: Vec<QuoteLine> =
        sqlx::query_as("SELECT * FROM quote_lines WHERE quote_id = ?1 ORDER BY position, id").bind(id).fetch_all(&mut *tx).await?;
    let lines: Vec<PricedLine> = lines.iter().map(PricedLine::from).collect();
    let invoice_id = db::insert_invoice_from_quote(&mut tx, &quote, &lines, &due, &note).await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "quote.invoiced", quote = id, number = %quote.display_number(), invoice = invoice_id, by = %by);
    Ok(db::get_invoice(&state.pool, invoice_id).await?)
}

// ---- PDF ----

/// The PDF of a finalised quote with its file name; `None` for drafts.
/// Built from what is stored, so it is the same every time.
pub async fn pdf(state: &AppState, quote: &Quote) -> AppResult<Option<(String, Vec<u8>)>> {
    let Some(snapshot) = snapshot(quote).filter(|_| quote.status != "draft") else {
        return Ok(None);
    };
    let (Some(seller), Some(buyer)) = (snapshot.seller, snapshot.buyer) else {
        return Ok(None);
    };
    let lines: Vec<PricedLine> = lines(&state.pool, quote.id).await?.iter().map(PricedLine::from).collect();
    let logo = match &snapshot.logo {
        Some(version) => db::invoice_logo(&state.pool, version).await?,
        None => None,
    };
    let owned = quote.clone();
    // Typst takes a moment and blocks; keep it off the async workers.
    let bytes = tokio::task::spawn_blocking(move || {
        crate::pdf::render_quote(&owned, &lines, &seller, &buyer, logo.as_ref().map(|(t, b)| (t.as_str(), b.as_slice())))
    })
    .await
    .map_err(|e| AppError::Internal(anyhow::anyhow!("PDF task: {e}")))??;
    Ok(Some((format!("{}.pdf", quote.display_number()), bytes)))
}

/// The PDF as a download, or 404 for a draft.
pub async fn pdf_response(state: &AppState, id: i64) -> AppResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let quote = get(&state.pool, id).await?;
    let Some((file, bytes)) = pdf(state, &quote).await? else {
        return Err(AppError::NotFound("this quote has no PDF: it is a draft".into()));
    };
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/pdf".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("inline; filename=\"{file}\"")),
        ],
        bytes,
    )
        .into_response())
}
