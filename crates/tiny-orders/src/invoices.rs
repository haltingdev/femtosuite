//! Invoice operations shared by the REST API, the web UI and MCP
//! (ADR 39): creating (from an order or for a recipient), saving a
//! draft, issuing with its snapshot, and the detail view.

use tiny_core::error::{AppError, AppResult};
use tiny_orders_api::*;

use crate::crm::enrich_invoices;
use crate::db;
use crate::AppState;

/// Why an invoice operation failed: a rule of the contract (which each
/// surface renders in its own language) or anything else.
#[derive(Debug)]
pub enum Fail {
    Invalid(ValidationError),
    Other(AppError),
}

impl From<ValidationError> for Fail {
    fn from(e: ValidationError) -> Self {
        Fail::Invalid(e)
    }
}

impl From<AppError> for Fail {
    fn from(e: AppError) -> Self {
        Fail::Other(e)
    }
}

impl From<sqlx::Error> for Fail {
    fn from(e: sqlx::Error) -> Self {
        Fail::Other(e.into())
    }
}

impl From<Fail> for AppError {
    fn from(f: Fail) -> Self {
        match f {
            Fail::Invalid(e) => crate::i18n::validation_err(e),
            Fail::Other(e) => e,
        }
    }
}

pub type Outcome<T> = Result<T, Fail>;

/// Create a draft; with `status: "sent"`, issue it too. If issuing
/// fails, the draft is removed again, so the call does one or the other.
pub async fn create(state: &AppState, input: &CreateInvoice) -> Outcome<Invoice> {
    input.validate()?;
    // Due by the buyer's payment terms when they have some (ADR 40);
    // else the seller's default applies in `db::create_invoice`.
    let mut input = input.clone();
    if input.due_date.is_none() {
        let contact = match (input.crm_contact_id, input.order_id) {
            (Some(id), _) => Some(id),
            (None, Some(order_id)) => db::get_order(&state.pool, order_id).await?.crm_contact_id,
            _ => None,
        };
        if let Some(days) = state.crm.payment_terms(input.crm_company_id, contact).await {
            input.due_date = Some(crate::clock::plus_days(crate::clock::today(), days as i32));
        }
    }
    let input = &input;
    if let Some(order_id) = input.order_id {
        db::get_order(&state.pool, order_id).await?;
        if db::invoice_for_order(&state.pool, order_id).await?.is_some() {
            return Err(ValidationError::new("order-has-invoice").into());
        }
    }
    let invoice = db::create_invoice(&state.pool, input).await?;
    if input.status != "sent" {
        return Ok(invoice);
    }
    match issue(state, invoice.id).await {
        Ok(issued) => Ok(issued),
        Err(e) => {
            discard(state, invoice.id).await?;
            Err(e)
        }
    }
}

/// Take back a draft this request made itself, after a later step
/// failed. Only a draft is removed: if it was issued in between (by
/// another request), it stays, and that is logged.
pub async fn discard(state: &AppState, id: i64) -> Result<(), sqlx::Error> {
    if !db::delete_invoice(&state.pool, id).await? {
        tracing::warn!(target: "audit", log = "audit", event = "invoice.discard_skipped", invoice = id, "not a draft any more; kept");
    }
    Ok(())
}

/// Save a draft's header and lines. A credit note keeps its invoice's
/// recipient, currency and tax case (B18): only lines, period and
/// note change.
pub async fn save(state: &AppState, id: i64, draft: &InvoiceDraft) -> Outcome<Invoice> {
    draft.validate()?;
    let current = db::get_invoice(&state.pool, id).await?;
    let mut draft = draft.clone();
    if current.is_credit_note() {
        draft.crm_company_id = current.crm_company_id;
        draft.crm_contact_id = current.crm_contact_id;
        draft.currency = current.currency.clone();
        draft.tax_case = current.tax_case.clone();
    }
    // Which line prices came from a rate (plan B24).
    crate::rates::mark_rates(&state.pool, draft.crm_company_id, &draft.currency, draft.service_to.as_deref(), &mut draft.lines).await?;
    // Lines dropped from a billing run give their hours back (B27).
    if current.status == "draft" {
        draft.validate()?;
        crate::billing::before_save(state, &current, &draft).await?;
    }
    db::save_draft(&state.pool, id, &draft).await
}

/// Issue a draft: the checks, the recipient snapshot from tiny-crm,
/// then number and status (ADR 26, 39).
pub async fn issue(state: &AppState, id: i64) -> Outcome<Invoice> {
    let invoice = db::get_invoice(&state.pool, id).await?;
    invoice.validate_edit()?;
    let lines = db::invoice_lines(&state.pool, id).await?;
    check_issue(&invoice, &lines)?;
    if invoice.is_credit_note() {
        return issue_credit_note(state, invoice, &lines).await;
    }
    let t = totals(lines.iter().map(|l| (l.tax_category.as_str(), l.tax_rate_bp, l.net_cents)));
    let seller = db::get_seller(&state.pool).await?;
    let mut snapshot = state
        .crm
        .snapshot(invoice.crm_company_id, invoice.crm_contact_id, t, seller.clone())
        .await
        .ok_or_else(|| ValidationError::new("invoice-recipient-unresolved"))?;
    snapshot.logo = current_logo(state).await;
    // What the e-invoice needs of both parties (plan B15).
    check_parties(&seller, snapshot.buyer.as_ref().expect("snapshot has a buyer"), &invoice.tax_case)?;
    let json = serde_json::to_string(&snapshot).map_err(|e| AppError::Internal(e.into()))?;
    let issued = db::issue_invoice(&state.pool, id, &json).await?;
    tracing::info!(target: "audit", log = "audit", event = "invoice.issued", invoice = id, number = issued.number.as_deref().unwrap_or(""));
    Ok(issued)
}

/// The org logo from tiny-auth, kept for the invoice being issued or
/// the quote being finalised. A missing logo or an unreachable
/// tiny-auth goes without one: the logo is decoration, the document is
/// not held up for it.
pub(crate) async fn current_logo(state: &AppState) -> Option<String> {
    match state.auth.org_logo().await {
        Ok(Some((content_type, data))) if matches!(content_type.as_str(), "image/png" | "image/svg+xml") => {
            match db::keep_invoice_logo(&state.pool, &content_type, &data).await {
                Ok(version) => Some(version),
                Err(e) => {
                    tracing::warn!("keeping the org logo for an invoice failed: {e}");
                    None
                }
            }
        }
        Ok(Some((content_type, _))) => {
            tracing::warn!(%content_type, "the org logo has an unexpected type; issuing without it");
            None
        }
        Ok(None) => None,
        Err(e) => {
            tracing::warn!("tiny-auth didn't hand out the org logo ({e}); issuing without it");
            None
        }
    }
}

/// A credit note takes its invoice's snapshot (seller and buyer as
/// invoiced), with its own totals (B6, B18).
async fn issue_credit_note(state: &AppState, credit: Invoice, lines: &[InvoiceLine]) -> Outcome<Invoice> {
    let original = db::get_invoice(&state.pool, credit.corrects_id.expect("a credit note corrects an invoice")).await?;
    let mut snapshot = crate::crm::Snapshot::of(&original).unwrap_or_default();
    // `db::issue_invoice` puts the final ones in (ADR 69).
    snapshot.totals = tiny_orders_api::invoice_totals(lines);
    snapshot.corrects = Some(crate::einvoice::Corrected {
        number: original.number.clone().unwrap_or_default(),
        issued_at: original.issued_at.clone().unwrap_or_default(),
    });
    let json = serde_json::to_string(&snapshot).map_err(|e| AppError::Internal(e.into()))?;
    let issued = db::issue_invoice(&state.pool, credit.id, &json).await?;
    tracing::info!(target: "audit", log = "audit", event = "credit_note.issued", credit_note = credit.id,
        number = issued.number.as_deref().unwrap_or(""), invoice = original.id);
    Ok(issued)
}

/// Start a credit note for an issued invoice (B18): `full` issues one
/// for the whole invoice at once, otherwise a draft to lower. Returns
/// the credit note.
pub async fn credit(state: &AppState, invoice_id: i64, full: bool) -> Outcome<Invoice> {
    let invoice = db::get_invoice(&state.pool, invoice_id).await?;
    let balance = db::balance(&state.pool, &invoice).await?.unwrap_or_default();
    check_can_credit(&invoice, &balance, full)?;
    let draft = db::create_credit_note(&state.pool, &invoice).await?;
    tracing::info!(target: "audit", log = "audit", event = "credit_note.created", credit_note = draft.id, invoice = invoice_id, full);
    if !full {
        return Ok(draft);
    }
    match issue(state, draft.id).await {
        Ok(issued) => Ok(issued),
        Err(e) => {
            discard(state, draft.id).await?;
            Err(e)
        }
    }
}

/// The status endpoint (ADR 26) after step 4: a draft can still be
/// cancelled; asking for `paid` records a payment of the open amount
/// today, asking for `cancelled` issues a full credit note (B11).
pub async fn set_status(state: &AppState, id: i64, to: &str, by: &str) -> Outcome<Invoice> {
    let invoice = db::get_invoice(&state.pool, id).await?;
    invoice.validate_status(to)?;
    if invoice.status == to {
        return Ok(invoice);
    }
    match (invoice.status.as_str(), to) {
        (_, "paid") => {
            let balance = db::balance(&state.pool, &invoice).await?.unwrap_or_default();
            let input = RecordPayment { paid_on: crate::clock::today().to_string(), amount_cents: balance.open_cents, note: String::new() };
            record_payment(state, id, &input, by).await?;
        }
        ("sent" | "paid", "cancelled") => {
            credit(state, id, true).await?;
        }
        // A cancelled draft is as gone as a deleted one: its hours go
        // back to tiny-time and its order can be invoiced again.
        ("draft", "cancelled") => {
            crate::billing::cancel_draft(state, &invoice).await?;
            tracing::info!(target: "audit", log = "audit", event = "invoice.status_changed", invoice = id, status = to);
        }
        _ => {
            db::set_invoice_status(&state.pool, id, to).await?;
            tracing::info!(target: "audit", log = "audit", event = "invoice.status_changed", invoice = id, status = to);
        }
    }
    Ok(db::get_invoice(&state.pool, id).await?)
}

/// Record a payment or refund (B12, B21).
pub async fn record_payment(state: &AppState, id: i64, input: &RecordPayment, by: &str) -> Outcome<Payment> {
    input.validate()?;
    let payment = db::record_payment(&state.pool, id, input, by).await?;
    tracing::info!(target: "audit", log = "audit", event = "invoice.payment_recorded", invoice = id, payment = payment.id,
        amount_cents = payment.amount_cents, paid_on = %payment.paid_on, by = %by);
    Ok(payment)
}

/// Delete a payment entered by mistake (B19).
pub async fn delete_payment(state: &AppState, id: i64, payment_id: i64, by: &str) -> Outcome<()> {
    let payment = db::delete_payment(&state.pool, id, payment_id).await?;
    tracing::info!(target: "audit", log = "audit", event = "invoice.payment_deleted", invoice = id, payment = payment.id,
        amount_cents = payment.amount_cents, paid_on = %payment.paid_on, by = %by);
    Ok(())
}

pub async fn with_order(state: &AppState, invoice: Invoice) -> InvoiceWithOrder {
    enrich_invoices(&state.pool, &state.crm, vec![invoice]).await.into_iter().next().expect("one invoice")
}

pub async fn detail(state: &AppState, invoice: Invoice) -> AppResult<InvoiceDetail> {
    let lines = db::invoice_lines(&state.pool, invoice.id).await?;
    let groups = db::document_totals(&state.pool, &invoice, &lines).await?.groups;
    let note = invoice.note.clone();
    let sends = db::invoice_sends(&state.pool, invoice.id).await?;
    let balance = db::balance(&state.pool, &invoice).await?;
    let payments = db::payments(&state.pool, invoice.id).await?;
    let credits = db::credit_notes_of(&state.pool, invoice.id).await?;
    let credit_notes = enrich_invoices(&state.pool, &state.crm, credits).await;
    Ok(InvoiceDetail { invoice: with_order(state, invoice).await, note, lines, groups, sends, balance, payments, credit_notes })
}

/// The XRechnung XML of an issued invoice (ADR 41), with its file name.
/// `None` for drafts and for invoices issued before ADR 40, whose
/// snapshot has no seller and buyer.
pub async fn xrechnung(state: &AppState, invoice: &Invoice) -> AppResult<Option<(String, String)>> {
    let Some(number) = invoice.number.clone().filter(|_| invoice.status != "draft") else {
        return Ok(None);
    };
    let Some(snapshot) = crate::crm::Snapshot::of(invoice) else {
        return Ok(None);
    };
    let (Some(seller), Some(buyer)) = (snapshot.seller, snapshot.buyer) else {
        return Ok(None);
    };
    let lines = db::invoice_lines(&state.pool, invoice.id).await?;
    let corrects = snapshot.corrects.filter(|_| invoice.is_credit_note());
    let doc = crate::einvoice::Document { invoice, lines: &lines, seller: &seller, buyer: &buyer, corrects: corrects.as_ref() };
    Ok(Some((format!("{number}.xml"), crate::einvoice::cii(&doc, &crate::i18n::tr_de()))))
}

/// The ZUGFeRD PDF of an issued invoice (ADR 42), with its file name.
/// `None` where there is no e-invoice (see `xrechnung`).
pub async fn pdf(state: &AppState, invoice: &Invoice) -> AppResult<Option<(String, Vec<u8>)>> {
    let Some((_, xml)) = xrechnung(state, invoice).await? else {
        return Ok(None);
    };
    let snapshot = crate::crm::Snapshot::of(invoice).expect("xrechnung checked the snapshot");
    let (seller, buyer) = (snapshot.seller.expect("seller"), snapshot.buyer.expect("buyer"));
    let corrects = snapshot.corrects.filter(|_| invoice.is_credit_note());
    let lines = db::invoice_lines(&state.pool, invoice.id).await?;
    let logo = match &snapshot.logo {
        Some(version) => db::invoice_logo(&state.pool, version).await?,
        None => None,
    };
    // Typst takes a moment and blocks; keep it off the async workers.
    let owned = invoice.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        let doc = crate::einvoice::Document { invoice: &owned, lines: &lines, seller: &seller, buyer: &buyer, corrects: corrects.as_ref() };
        crate::pdf::render(&doc, &xml, logo.as_ref().map(|(t, b)| (t.as_str(), b.as_slice())))
    })
    .await
    .map_err(|e| AppError::Internal(anyhow::anyhow!("PDF task: {e}")))??;
    Ok(Some((format!("{}.pdf", invoice.number.as_deref().unwrap_or("invoice")), bytes)))
}

/// Send an issued invoice by email (ADR 43): the ZUGFeRD PDF, and the
/// XML when asked or when the buyer has a buyer reference, through the
/// seller's tiny-crm mailbox. Every attempt is logged on the invoice; a
/// failed one leaves the invoice as it was and says why.
pub async fn send(state: &AppState, id: i64, input: &SendInvoice, by: &str) -> Outcome<InvoiceSend> {
    let invoice = db::get_invoice(&state.pool, id).await?;
    if !matches!(invoice.status.as_str(), "sent" | "paid") {
        return Err(ValidationError::new("invoice-send-not-issued").into());
    }
    let seller = db::get_seller(&state.pool).await?;
    let Some(mailbox_id) = seller.send_mailbox_id else {
        return Err(ValidationError::new("invoice-send-no-mailbox").into());
    };
    let buyer = crate::crm::Snapshot::of(&invoice).and_then(|s| s.buyer);
    let Some(buyer) = buyer else {
        return Err(ValidationError::new("invoice-send-no-einvoice").into());
    };
    let to = input.to.clone().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| buyer.email.clone());
    if !is_plausible_email(&to) {
        return Err(ValidationError::new("email-invalid").arg("value", to.as_str()).into());
    }
    let with_xml = input.include_xml.unwrap_or(!buyer.buyer_reference.trim().is_empty());
    let Some((pdf_name, pdf_bytes)) = pdf(state, &invoice).await? else {
        return Err(ValidationError::new("invoice-send-no-einvoice").into());
    };
    let mut attachments = vec![(pdf_name, "application/pdf".to_string(), pdf_bytes)];
    if with_xml {
        if let Some((xml_name, xml)) = xrechnung(state, &invoice).await? {
            attachments.push((xml_name, "application/xml".to_string(), xml.into_bytes()));
        }
    }
    let tr = crate::i18n::tr_de();
    let fmt = tiny_core::fmt::Fmt::new(tiny_core::i18n::Locale::De);
    let number = invoice.number.clone().unwrap_or_default();
    let seller_name = crate::crm::Snapshot::of(&invoice).and_then(|s| s.seller).map(|s| s.name).unwrap_or(seller.name.clone());
    let args = |extra: &[(&str, String)]| -> Vec<(String, String)> {
        let mut a = vec![("number".to_string(), number.clone()), ("seller".to_string(), seller_name.clone())];
        a.extend(extra.iter().map(|(k, v)| (k.to_string(), v.clone())));
        a
    };
    let amount = fmt.money(invoice.amount_cents, &invoice.currency);
    let (subject, text) = if invoice.is_credit_note() {
        let original = match invoice.corrects_id {
            Some(oid) => db::get_invoice(&state.pool, oid).await?.number.unwrap_or_default(),
            None => String::new(),
        };
        (tr.t_code("credit-mail-subject", &args(&[])), tr.t_code("credit-mail-text", &args(&[("amount", amount), ("invoice", original)])))
    } else {
        (
            tr.t_code("invoice-mail-subject", &args(&[])),
            tr.t_code("invoice-mail-text", &args(&[("amount", amount), ("date", fmt.date(&invoice.due_date))])),
        )
    };
    let body = format!(
        "{}\n\n{text}\n\n{}\n\n{}\n{seller_name}\n",
        tr.t("invoice-mail-greeting"),
        tr.t("invoice-mail-einvoice"),
        tr.t("invoice-mail-closing"),
    );
    let result = state.crm.send_mail(mailbox_id, &to, &subject, &body, &attachments).await;
    let record = db::record_send(&state.pool, id, &to, with_xml, &result, by, 0).await?;
    match result {
        Ok(message_id) => {
            tracing::info!(target: "audit", log = "audit", event = "invoice.sent", invoice = id, number = %number, to = %to, message_id = %message_id, by = %by);
            Ok(record)
        }
        Err(error) => {
            tracing::warn!(target: "audit", log = "audit", event = "invoice.send_failed", invoice = id, number = %number, to = %to, error = %error, by = %by);
            Err(ValidationError::new("invoice-send-failed").arg("value", error).into())
        }
    }
}

/// Overdue invoices with their reminder state (R1).
/// The suite's dates (ADR 94): open invoices on the day they are due.
pub async fn dates(state: &AppState, params: &tiny_core::dates::DatesParams) -> AppResult<tiny_core::dates::DatesResponse> {
    use tiny_core::dates::{DatesResponse, SuiteDate, INVOICE};
    let (from, to) = params.window()?;
    let invoices = db::invoices_due(&state.pool, &from.to_string(), &to.to_string()).await?;
    let dates = enrich_invoices(&state.pool, &state.crm, invoices).await.into_iter().map(|i| SuiteDate {
        kind: INVOICE.into(),
        date: i.due_date,
        title: [i.number, i.company_name.or(i.customer_name)].into_iter().flatten().collect::<Vec<_>>().join(" · "),
        half_day: false,
        path: Some(format!("/invoices/{}", i.id)),
    });
    Ok(DatesResponse { app: "orders".into(), dates: dates.collect() })
}

pub async fn overdue(state: &AppState) -> AppResult<Vec<OverdueInvoice>> {
    let today = crate::clock::today();
    let invoices = db::overdue_invoices(&state.pool, &today.to_string()).await?;
    let ids: Vec<i64> = invoices.iter().map(|i| i.id).collect();
    let levels = db::reminder_levels(&state.pool, &ids).await?;
    Ok(enrich_invoices(&state.pool, &state.crm, invoices)
        .await
        .into_iter()
        .filter_map(|inv| {
            let open_cents = inv.open_cents.filter(|c| *c > 0)?;
            let due: jiff::civil::Date = inv.due_date.parse().ok()?;
            let days_overdue = (today - due).get_days() as i64;
            let (last_level, last_reminded_at) = match levels.get(&inv.id) {
                Some((l, at)) => (*l, Some(at.clone())),
                None => (0, None),
            };
            Some(OverdueInvoice {
                invoice: inv,
                open_cents,
                days_overdue,
                last_level,
                last_reminded_at,
                next_level: next_reminder_level(last_level),
            })
        })
        .collect())
}

/// Send the next reminder level of an overdue invoice (R1, R2): the
/// open amount and a new deadline, with the invoice PDF attached,
/// through the seller's mailbox. Logged like a send; a failed attempt
/// doesn't count as sent.
///
/// A level goes out once, and never by accident:
/// - `expected_level`, when given, must be the next level, so the same
///   request sent twice doesn't send the level after;
/// - the level after a reminder waits until that reminder's deadline
///   (`REMINDER_DAYS` from the day it was sent) has passed;
/// - the level is claimed in the database before the mail is sent, so
///   two requests at once send one mail.
pub async fn remind(state: &AppState, id: i64, input: &SendReminder, by: &str) -> Outcome<InvoiceSend> {
    let Some(entry) = overdue(state).await?.into_iter().find(|o| o.invoice.id == id) else {
        db::get_invoice(&state.pool, id).await?; // 404 for an unknown id
        return Err(ValidationError::new("reminder-not-overdue").into());
    };
    let Some(level) = entry.next_level else {
        return Err(ValidationError::new("reminder-all-sent").into());
    };
    if input.expected_level.is_some_and(|expected| expected != level) {
        return Err(ValidationError::new("reminder-level-changed").into());
    }
    let today = crate::clock::today();
    if let Some(sent_on) = entry.last_reminded_at.as_deref().filter(|_| entry.last_level > 0).and_then(crate::clock::date_of) {
        let last_deadline = crate::clock::plus_days(sent_on, REMINDER_DAYS);
        if today.to_string() <= last_deadline {
            return Err(ValidationError::new("reminder-too-early").arg("date", last_deadline).into());
        }
    }
    let invoice = db::get_invoice(&state.pool, id).await?;
    let seller = db::get_seller(&state.pool).await?;
    let Some(mailbox_id) = seller.send_mailbox_id else {
        return Err(ValidationError::new("invoice-send-no-mailbox").into());
    };
    let snapshot = crate::crm::Snapshot::of(&invoice);
    let Some(buyer) = snapshot.as_ref().and_then(|s| s.buyer.clone()) else {
        return Err(ValidationError::new("invoice-send-no-einvoice").into());
    };
    let to = input.to.clone().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| buyer.email.clone());
    if !is_plausible_email(&to) {
        return Err(ValidationError::new("email-invalid").arg("value", to.as_str()).into());
    }
    let Some((pdf_name, pdf_bytes)) = pdf(state, &invoice).await? else {
        return Err(ValidationError::new("invoice-send-no-einvoice").into());
    };
    let tr = crate::i18n::tr_de();
    let fmt = tiny_core::fmt::Fmt::new(tiny_core::i18n::Locale::De);
    let number = invoice.number.clone().unwrap_or_default();
    let seller_name = snapshot.and_then(|s| s.seller).map(|s| s.name).unwrap_or(seller.name.clone());
    let deadline = crate::clock::plus_days(today, REMINDER_DAYS);
    let args: Vec<(String, String)> = vec![
        ("number".into(), number.clone()),
        ("seller".into(), seller_name.clone()),
        ("amount".into(), fmt.money(entry.open_cents, &invoice.currency)),
        ("due".into(), fmt.date(&invoice.due_date)),
        ("deadline".into(), fmt.date(&deadline)),
    ];
    let subject = tr.t_code(&format!("reminder-mail-subject-{level}"), &args);
    let text = tr.t_code(&format!("reminder-mail-text-{level}"), &args);
    let body = format!(
        "{}\n\n{text}\n\n{}\n\n{}\n{seller_name}\n",
        tr.t("invoice-mail-greeting"),
        tr.t("reminder-mail-settled"),
        tr.t("invoice-mail-closing"),
    );
    let attachments = vec![(pdf_name, "application/pdf".to_string(), pdf_bytes)];
    // Everything is ready: take the level, then send. Whoever loses
    // the claim sends nothing.
    if !db::claim_reminder(&state.pool, id, level).await? {
        return Err(ValidationError::new("reminder-in-progress").into());
    }
    let result = state.crm.send_mail(mailbox_id, &to, &subject, &body, &attachments).await;
    let record = db::record_send(&state.pool, id, &to, false, &result, by, level).await;
    if result.is_err() {
        // Not sent: the level can be tried again.
        db::release_reminder(&state.pool, id, level).await?;
    }
    let record = record?;
    match result {
        Ok(message_id) => {
            tracing::info!(target: "audit", log = "audit", event = "invoice.reminder_sent", invoice = id, number = %number, level, to = %to, message_id = %message_id, by = %by);
            Ok(record)
        }
        Err(error) => {
            tracing::warn!(target: "audit", log = "audit", event = "invoice.reminder_failed", invoice = id, number = %number, level, to = %to, error = %error, by = %by);
            Err(ValidationError::new("invoice-send-failed").arg("value", error).into())
        }
    }
}

/// The PDF as a download, or 404 when the invoice has none.
pub async fn pdf_response(state: &AppState, id: i64) -> AppResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let invoice = db::get_invoice(&state.pool, id).await?;
    let Some((file, bytes)) = pdf(state, &invoice).await? else {
        return Err(AppError::NotFound("this invoice has no PDF: it is a draft or was issued before ADR 40".into()));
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

/// The XML as a download, or 404 when the invoice has none.
pub async fn xrechnung_response(state: &AppState, id: i64) -> AppResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let invoice = db::get_invoice(&state.pool, id).await?;
    let Some((file, xml)) = xrechnung(state, &invoice).await? else {
        return Err(AppError::NotFound("this invoice has no e-invoice: it is a draft or was issued before ADR 40".into()));
    };
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/xml; charset=utf-8".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"{file}\"")),
        ],
        xml,
    )
        .into_response())
}

/// A draft as it is stored, for editing (the inverse of `save`).
pub fn draft_of(invoice: &Invoice, lines: &[InvoiceLine]) -> InvoiceDraft {
    InvoiceDraft {
        crm_company_id: invoice.crm_company_id,
        crm_contact_id: invoice.crm_contact_id,
        currency: invoice.currency.clone(),
        tax_case: if invoice.tax_case == TAX_CASE_LEGACY { "standard".into() } else { invoice.tax_case.clone() },
        service_from: invoice.service_from.clone(),
        service_to: invoice.service_to.clone(),
        due_date: invoice.due_date.clone(),
        note: invoice.note.clone(),
        lines: lines.iter().map(|l| PricedLine::from(l).to_input()).collect(),
    }
}
