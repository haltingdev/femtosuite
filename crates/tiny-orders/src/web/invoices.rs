//! Web UI: the invoice page (ADR 39). A draft is edited on its page
//! with a plain form (no JavaScript needed): header, lines, and the
//! buttons Save, More lines and Issue. Issued invoices show their
//! lines, tax groups and totals and can be marked paid or cancelled.

use super::*;
use tiny_core::fmt::Fmt;

/// The draft editor's fields, as text.
#[derive(Clone, Default)]
pub(super) struct DraftForm {
    pub(super) company_id: String,
    pub(super) contact_id: String,
    pub(super) currency: String,
    pub(super) tax_case: String,
    pub(super) service_from: String,
    pub(super) service_to: String,
    pub(super) due_date: String,
    pub(super) note: String,
    pub(super) rows: Vec<RowForm>,
}

#[derive(Template)]
#[template(path = "invoice.html")]
pub(super) struct InvoicePageTemplate {
    pub(super) tr: Tr,
    pub(super) id: i64,
    /// "Invoice RE-…" or "Credit note GS-…".
    pub(super) heading: String,
    pub(super) status: String,
    pub(super) status_label: String,
    /// A credit note (plan B11, B18), and the invoice it corrects.
    pub(super) is_credit: bool,
    pub(super) corrects_id: i64,
    pub(super) corrects_number: String,
    /// An issued invoice's balance and payments (B12).
    pub(super) balance: Option<BalanceView>,
    pub(super) payments: Vec<PaymentView>,
    pub(super) can_record: bool,
    pub(super) pay_date: String,
    pub(super) pay_amount: String,
    pub(super) pay_note: String,
    pub(super) credit_notes: Vec<CreditView>,
    pub(super) can_credit_full: bool,
    pub(super) can_credit_partial: bool,
    /// Draft and allowed to edit: the form, else the read-only view.
    pub(super) editing: bool,
    pub(super) recipient: String,
    pub(super) has_order: bool,
    pub(super) order_id: i64,
    pub(super) order_external_id: String,
    /// The quote it was made from, 0 for none (ADR 64).
    pub(super) quote_id: i64,
    pub(super) quote_number: String,
    pub(super) issued_at: String,
    pub(super) due: String,
    pub(super) service_period: String,
    pub(super) tax_case_label: String,
    pub(super) tax_case_note: String,
    pub(super) note: String,
    pub(super) lines: Vec<LineView>,
    pub(super) groups: Vec<GroupView>,
    pub(super) net: String,
    pub(super) gross: String,
    /// Issued under ADR 40: seller and buyer as they were.
    pub(super) seller_lines: Vec<String>,
    pub(super) buyer_lines: Vec<String>,
    pub(super) form: DraftForm,
    pub(super) company_options: Vec<SelectOption>,
    pub(super) contact_options: Vec<SelectOption>,
    pub(super) tax_case_options: Vec<SelectOption>,
    pub(super) crm_down: bool,
    pub(super) case_fixes_tax: bool,
    /// The service types a line can pick, "none" first; empty when the
    /// org has none (plan B24).
    pub(super) service_options: Vec<SelectOption>,
    pub(super) has_error: bool,
    pub(super) error: String,
    pub(super) notice: String,
    /// Sending by email (ADR 43).
    pub(super) can_send: bool,
    pub(super) has_mailbox: bool,
    pub(super) send_to: String,
    pub(super) send_xml: bool,
    pub(super) sends: Vec<SendView>,
    /// Recurring invoices (plan reminders-recurring.md, R5): the series
    /// that drafted this invoice (0 for none) and whether it can start one.
    pub(super) series_id: i64,
    pub(super) series_name: String,
    pub(super) can_repeat: bool,
}

pub(super) struct BalanceView {
    pub(super) gross: String,
    pub(super) credited: String,
    pub(super) has_credit: bool,
    pub(super) paid: String,
    /// What is open, or (negative balance) owed back, as a positive amount.
    pub(super) open: String,
    pub(super) owed_back: bool,
    pub(super) settled: bool,
}

pub(super) struct PaymentView {
    pub(super) id: i64,
    pub(super) date: String,
    pub(super) amount: String,
    pub(super) is_refund: bool,
    pub(super) note: String,
    pub(super) by: String,
    /// Linked to a bank transaction.
    pub(super) from_bank: bool,
}

pub(super) struct CreditView {
    pub(super) id: i64,
    pub(super) number: String,
    pub(super) status: String,
    pub(super) status_label: String,
    pub(super) date: String,
    pub(super) amount: String,
}

/// An invoice's or credit note's status for display: an issued credit
/// note is "issued", not "sent".
fn status_label(invoice_kind: &str, status: &str, tr: &Tr) -> String {
    if invoice_kind == tiny_orders_api::KIND_CREDIT_NOTE && status != "draft" {
        tr.t("credit-status-issued")
    } else {
        tr.t_enum("status", status)
    }
}

/// One line of the send log.
pub(super) struct SendView {
    pub(super) when: String,
    pub(super) to: String,
    pub(super) ok: bool,
    pub(super) detail: String,
}

#[derive(Template)]
#[template(path = "invoice_new.html")]
pub(super) struct InvoiceNewTemplate {
    pub(super) tr: Tr,
    pub(super) company_options: Vec<SelectOption>,
    pub(super) contact_options: Vec<SelectOption>,
    pub(super) currency: String,
    pub(super) crm_down: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
}

// ---- Building the page ----

/// Stored lines as the shared line code takes them.
fn priced(lines: &[InvoiceLine]) -> Vec<PricedLine> {
    lines.iter().map(PricedLine::from).collect()
}

fn draft_form(invoice: &Invoice, lines: &[InvoiceLine], fmt: &Fmt, tr: &Tr) -> DraftForm {
    let draft = crate::invoices::draft_of(invoice, lines);
    let rows = rows_of(&priced(lines), &invoice.currency, fmt);
    DraftForm {
        company_id: draft.crm_company_id.map(|i| i.to_string()).unwrap_or_default(),
        contact_id: draft.crm_contact_id.map(|i| i.to_string()).unwrap_or_default(),
        currency: draft.currency,
        tax_case: draft.tax_case,
        service_from: draft.service_from.unwrap_or_default(),
        service_to: draft.service_to.unwrap_or_default(),
        due_date: draft.due_date,
        note: draft.note,
        rows: with_blank_rows(rows, BLANK_ROWS, tr),
    }
}

async fn render_page(
    state: &AppState,
    caller: &crate::CallerExt,
    headers: &HeaderMap,
    invoice: Invoice,
    form: Option<DraftForm>,
    error: String,
    notice: String,
) -> AppResult<Response> {
    render_typed(state, caller, headers, invoice, Typed { draft: form, ..Default::default() }, error, notice).await
}

/// What a refused form of the page had typed, to show it again.
#[derive(Default)]
struct Typed {
    draft: Option<DraftForm>,
    payment: Option<PaymentForm>,
    send: Option<SendForm>,
}

async fn render_typed(
    state: &AppState,
    caller: &crate::CallerExt,
    headers: &HeaderMap,
    invoice: Invoice,
    typed: Typed,
    error: String,
    notice: String,
) -> AppResult<Response> {
    let Typed { draft: form, payment, send } = typed;
    let fmt = Fmt::from_headers(headers);
    let tr = tr(headers);
    let can_issue = crate::can_issue(caller);
    let lines = db::invoice_lines(&state.pool, invoice.id).await?;
    let t = db::document_totals(&state.pool, &invoice, &lines).await?;
    let is_draft = invoice.status == "draft";
    let editing = is_draft && can_issue;
    let form = match form {
        Some(f) => f,
        None if editing => draft_form(&invoice, &lines, &fmt, &tr),
        None => DraftForm::default(),
    };
    let (company_options, contact_options, crm_down) =
        if editing { recipient_options(state, &form.company_id, &form.contact_id, &tr).await } else { (Vec::new(), Vec::new(), false) };
    let tax_case_options = opts_enum(TAX_CASES, &form.tax_case, &tr, "tax-case");
    let service_options = if editing { service_options(state, &form.rows, &tr).await? } else { Vec::new() };
    let view = crate::invoices::with_order(state, invoice.clone()).await;
    let recipient = [view.company_name.clone(), view.customer_name.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let recipient = if recipient.is_empty() { view.customer_email.clone() } else { recipient };
    let service_period = match (&invoice.service_from, &invoice.service_to) {
        (Some(a), Some(b)) if a == b => fmt.date(a),
        (Some(a), Some(b)) => format!("{} – {}", fmt.date(a), fmt.date(b)),
        _ => String::new(),
    };
    let tax_case = if editing { form.tax_case.clone() } else { invoice.tax_case.clone() };
    let money = |c: i64| fmt.money(c, &invoice.currency);
    let snapshot = crate::crm::Snapshot::of(&invoice);
    let sends = db::invoice_sends(&state.pool, invoice.id).await?;
    let seller_mailbox = db::get_seller(&state.pool).await?.send_mailbox_id;
    let is_credit = invoice.is_credit_note();
    let balance = db::balance(&state.pool, &invoice).await?;
    let payments = db::payments(&state.pool, invoice.id).await?;
    let from_bank = crate::bank::payments_from_bank(&state.pool, invoice.id).await?;
    let credit_notes = if is_credit { Vec::new() } else { db::credit_notes_of(&state.pool, invoice.id).await? };
    let can_record = crate::can_record_payments(caller) && balance.is_some();
    let can_credit = |full| can_issue && balance.is_some_and(|b| tiny_orders_api::check_can_credit(&invoice, &b, full).is_ok());
    let open = balance.map(|b| b.open_cents).unwrap_or(0);
    let number = invoice.display_number();
    let payment = payment.unwrap_or_else(|| PaymentForm {
        paid_on: crate::clock::today().to_string(),
        amount: if open == 0 { String::new() } else { price_input(open, &fmt) },
        note: String::new(),
    });
    let send = send.unwrap_or_else(|| {
        let buyer = snapshot.as_ref().and_then(|s| s.buyer.as_ref());
        SendForm {
            to: buyer.map(|b| b.email.clone()).unwrap_or_default(),
            include_xml: buyer.filter(|b| !b.buyer_reference.trim().is_empty()).map(|_| "1".into()),
        }
    });
    // Links into areas that are switched off lead nowhere (ADR 97).
    let quote_id = invoice.quote_id.filter(|_| tiny_core::features::on("orders.quotes"));
    let series_id = invoice.recurring_id.filter(|_| tiny_core::features::on("orders.recurring"));
    let page = InvoicePageTemplate {
        id: invoice.id,
        heading: tr.t_var(if is_credit { "credit-heading" } else { "invoice-heading" }, "number", number.as_str()),
        status: invoice.status.clone(),
        status_label: status_label(&invoice.kind, &invoice.status, &tr),
        is_credit,
        corrects_id: invoice.corrects_id.unwrap_or(0),
        corrects_number: view.corrects_number.clone().unwrap_or_default(),
        balance: balance.map(|b| BalanceView {
            gross: money(invoice.amount_cents),
            credited: money(b.credited_cents),
            has_credit: b.credited_cents != 0,
            paid: money(b.paid_cents),
            open: money(b.open_cents.abs()),
            owed_back: b.open_cents < 0,
            settled: b.open_cents == 0,
        }),
        payments: payments
            .iter()
            .map(|p| PaymentView {
                id: p.id,
                date: fmt.date(&p.paid_on),
                amount: money(p.amount_cents.abs()),
                is_refund: p.amount_cents < 0,
                note: p.note.clone(),
                by: p.created_by.clone(),
                from_bank: from_bank.contains(&p.id),
            })
            .collect(),
        can_record,
        pay_date: payment.paid_on,
        pay_amount: payment.amount,
        pay_note: payment.note,
        credit_notes: credit_notes
            .iter()
            .map(|c| CreditView {
                id: c.id,
                number: c.display_number(),
                status: c.status.clone(),
                status_label: status_label(&c.kind, &c.status, &tr),
                date: c.issued_at.as_deref().map(|d| fmt.date(d)).unwrap_or_default(),
                amount: money(c.amount_cents),
            })
            .collect(),
        can_credit_full: can_credit(true),
        can_credit_partial: can_credit(false),
        editing,
        recipient,
        has_order: invoice.order_id.is_some() && tiny_core::features::on("orders.sources"),
        order_id: invoice.order_id.unwrap_or(0),
        order_external_id: view.order_external_id.clone(),
        quote_id: quote_id.unwrap_or(0),
        quote_number: match quote_id {
            Some(qid) => crate::quotes::get(&state.pool, qid).await?.display_number(),
            None => String::new(),
        },
        issued_at: invoice.issued_at.as_deref().map(|d| fmt.date(d)).unwrap_or_default(),
        due: fmt.date(&invoice.due_date),
        service_period,
        tax_case_label: tr.t_enum("tax-case", &tax_case),
        tax_case_note: tr.t_enum("tax-case-note", &tax_case),
        note: invoice.note.clone(),
        lines: line_views(&priced(&lines), &invoice.currency, &fmt, &tr),
        groups: group_views(&t, &invoice.currency, &fmt, &tr),
        net: money(t.net_cents),
        gross: money(t.gross_cents),
        seller_lines: snapshot.as_ref().and_then(|s| s.seller.as_ref()).map(|s| seller_lines(s, &tr)).unwrap_or_default(),
        buyer_lines: snapshot.as_ref().and_then(|s| s.buyer.as_ref()).map(|b| buyer_lines(b, &tr)).unwrap_or_default(),
        can_send: can_issue && matches!(invoice.status.as_str(), "sent" | "paid") && snapshot.as_ref().is_some_and(|s| s.buyer.is_some()),
        has_mailbox: seller_mailbox.is_some(),
        send_to: send.to,
        send_xml: send.include_xml.is_some(),
        sends: sends
            .into_iter()
            .map(|s| SendView {
                when: fmt.datetime(&s.sent_at),
                detail: if s.ok && s.reminder_level > 0 {
                    super::reminders::level_name(&tr, s.reminder_level)
                } else if s.ok {
                    if s.with_xml {
                        tr.t("invoice-sent-with-xml")
                    } else {
                        tr.t("invoice-sent-pdf")
                    }
                } else {
                    s.error.clone()
                },
                to: s.to_email,
                ok: s.ok,
            })
            .collect(),
        service_options,
        case_fixes_tax: tax_case != "standard",
        form,
        company_options,
        contact_options,
        tax_case_options,
        crm_down,
        has_error: !error.is_empty(),
        error,
        notice,
        series_name: match series_id {
            Some(rid) => crate::recurring::get(&state.pool, rid).await.map(|s| s.name).unwrap_or_default(),
            None => String::new(),
        },
        series_id: series_id.unwrap_or(0),
        can_repeat: tiny_core::features::on("orders.recurring") && can_issue && !invoice.is_credit_note(),
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

// ---- Handlers ----

pub(super) async fn invoice_pdf_web(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<axum::response::Response> {
    crate::invoices::pdf_response(&state, id).await
}

pub(super) async fn invoice_xrechnung_web(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<axum::response::Response> {
    crate::invoices::xrechnung_response(&state, id).await
}

#[derive(Deserialize, Default)]
pub(super) struct PageQuery {
    #[serde(default)]
    pub(super) notice: String,
    /// On a quote: `moved` or `failed`, what became of its deal.
    #[serde(default)]
    pub(super) deal: String,
}

pub(super) async fn invoice_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(q): Query<PageQuery>,
) -> AppResult<Response> {
    let invoice = db::get_invoice(&state.pool, id).await?;
    let notice = match q.notice.as_str() {
        "saved" | "issued" | "paid" | "cancelled" | "mailed" | "payment" | "payment_deleted" | "credited" | "credit_draft"
        | "credit_issued" | "billed" | "template_taken" | "from-quote" => tr(&headers).t(&format!("invoice-notice-{}", q.notice)),
        _ => String::new(),
    };
    render_page(&state, &caller, &headers, invoice, None, String::new(), notice).await
}

/// Old edit links (ADR 26's modal) lead to the page.
pub(super) async fn edit_invoice_redirect(Path(id): Path<i64>) -> Redirect {
    Redirect::to(&format!("/invoices/{id}"))
}

/// The editor's form, as text: header fields plus `l{i}_*` rows.
fn read_form(form: &[(String, String)], tr: &Tr) -> DraftForm {
    DraftForm {
        company_id: field(form, "crm_company_id").trim().to_string(),
        contact_id: field(form, "crm_contact_id").trim().to_string(),
        currency: field(form, "currency").trim().to_uppercase(),
        tax_case: field(form, "tax_case").to_string(),
        service_from: field(form, "service_from").trim().to_string(),
        service_to: field(form, "service_to").trim().to_string(),
        due_date: field(form, "due_date").trim().to_string(),
        note: field(form, "note").to_string(),
        rows: read_rows(form, tr),
    }
}

/// The draft the form describes, or the first problem (localized).
fn draft_from_form(form: &DraftForm, tr: &Tr) -> Result<InvoiceDraft, String> {
    let code = |e: ValidationError| tr.t_code(e.code, &e.args);
    let lines = line_inputs(&form.rows, tr)?;
    let draft = InvoiceDraft {
        crm_company_id: opt_id(&form.company_id).map_err(code)?,
        crm_contact_id: opt_id(&form.contact_id).map_err(code)?,
        currency: form.currency.clone(),
        tax_case: form.tax_case.clone(),
        service_from: opt_date(&form.service_from),
        service_to: opt_date(&form.service_to),
        due_date: form.due_date.clone(),
        note: form.note.clone(),
        lines,
    };
    draft.validate().map_err(code)?;
    Ok(draft)
}

/// The message of a failure for the page, in the request's language;
/// anything but a rule of the contract stays an error.
pub(super) fn page_error(f: crate::invoices::Fail, tr: &Tr) -> Result<String, AppError> {
    match f {
        crate::invoices::Fail::Invalid(e) => Ok(tr.t_code(e.code, &e.args)),
        crate::invoices::Fail::Other(AppError::BadRequest(m)) => Ok(m),
        crate::invoices::Fail::Other(e) => Err(e),
    }
}

pub(super) async fn save_invoice_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(raw): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let tr = tr(&headers);
    let invoice = db::get_invoice(&state.pool, id).await?;
    if invoice.status != "draft" {
        // Issued in another tab: say so instead of dropping the edits
        // silently.
        return render_page(&state, &caller, &headers, invoice, None, tr.t("invoice-edit-not-draft"), String::new()).await;
    }
    // Enter in a field presses the first button of the form, a hidden "save".
    let intent = field(&raw, "intent").to_string();
    let mut form = read_form(&raw, &tr);
    // A credit note keeps its invoice's recipient and currency; its form
    // has no fields for them.
    let (company, currency) = if invoice.is_credit_note() {
        (invoice.crm_company_id, invoice.currency.clone())
    } else {
        (form.company_id.parse().ok(), form.currency.clone())
    };
    let service_to = opt_date(&form.service_to);
    let fmt = Fmt::from_headers(&headers);
    let priced = price_from_rates(&state, company, &currency, service_to.as_deref(), &mut form.rows, &fmt, &tr).await?;
    if let Err(msg) = priced {
        form.rows = with_blank_rows(form.rows, BLANK_ROWS, &tr);
        return render_page(&state, &caller, &headers, invoice, Some(form), msg, String::new()).await;
    }
    let draft = match draft_from_form(&form, &tr) {
        Ok(d) => d,
        Err(msg) => {
            form.rows = with_blank_rows(form.rows, BLANK_ROWS, &tr);
            return render_page(&state, &caller, &headers, invoice, Some(form), msg, String::new()).await;
        }
    };
    let saved = match crate::invoices::save(&state, id, &draft).await {
        Ok(i) => i,
        Err(e) => {
            let msg = page_error(e, &tr)?;
            form.rows = with_blank_rows(form.rows, BLANK_ROWS, &tr);
            return render_page(&state, &caller, &headers, invoice, Some(form), msg, String::new()).await;
        }
    };
    match intent.as_str() {
        "more" => {
            let lines = db::invoice_lines(&state.pool, id).await?;
            let mut form = draft_form(&saved, &lines, &fmt, &tr);
            form.rows = with_blank_rows(form.rows, MORE_ROWS + BLANK_ROWS, &tr);
            render_page(&state, &caller, &headers, saved, Some(form), String::new(), String::new()).await
        }
        "issue" => match crate::invoices::issue(&state, id).await {
            Ok(issued) => {
                let notice = if issued.is_credit_note() { "credit_issued" } else { "issued" };
                Ok(Redirect::to(&format!("/invoices/{id}?notice={notice}")).into_response())
            }
            Err(e) => {
                let msg = page_error(e, &tr)?;
                render_page(&state, &caller, &headers, saved, None, msg, String::new()).await
            }
        },
        _ => Ok(Redirect::to(&format!("/invoices/{id}?notice=saved")).into_response()),
    }
}

#[derive(Deserialize)]
pub(super) struct StatusForm {
    #[serde(default)]
    pub(super) status: String,
}

pub(super) async fn set_status_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<StatusForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, crate::status_capability(&input.status))?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    match crate::invoices::set_status(&state, id, &input.status, &by).await {
        Ok(_) => Ok(Redirect::to(&format!("/invoices/{id}?notice={}", urlencode(&input.status))).into_response()),
        Err(e) => {
            let tr = tr(&headers);
            let msg = page_error(e, &tr)?;
            let invoice = db::get_invoice(&state.pool, id).await?;
            render_page(&state, &caller, &headers, invoice, None, msg, String::new()).await
        }
    }
}

#[derive(Deserialize)]
pub(super) struct SendForm {
    #[serde(default)]
    pub(super) to: String,
    #[serde(default)]
    pub(super) include_xml: Option<String>,
}

pub(super) async fn send_invoice_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<SendForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let send = SendInvoice { to: Some(input.to.clone()), include_xml: Some(input.include_xml.is_some()) };
    match crate::invoices::send(&state, id, &send, &by).await {
        Ok(_) => Ok(Redirect::to(&format!("/invoices/{id}?notice=mailed")).into_response()),
        Err(e) => {
            let tr = tr(&headers);
            let msg = page_error(e, &tr)?;
            let invoice = db::get_invoice(&state.pool, id).await?;
            let typed = Typed { send: Some(input), ..Default::default() };
            render_typed(&state, &caller, &headers, invoice, typed, msg, String::new()).await
        }
    }
}

pub(super) async fn new_invoice_page(State(state): State<AppState>, caller: crate::CallerExt, headers: HeaderMap) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let tr = tr(&headers);
    let (company_options, contact_options, crm_down) = recipient_options(&state, "", "", &tr).await;
    Ok(HtmlTemplate(InvoiceNewTemplate {
        tr,
        company_options,
        contact_options,
        currency: tiny_core::org::default_currency(),
        crm_down,
        has_error: false,
        error: String::new(),
    })
    .into_response())
}

#[derive(Deserialize)]
pub(super) struct NewInvoiceForm {
    #[serde(default)]
    pub(super) crm_company_id: String,
    #[serde(default)]
    pub(super) crm_contact_id: String,
    #[serde(default)]
    pub(super) currency: String,
}

pub(super) async fn create_invoice_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(input): Form<NewInvoiceForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let tr = tr(&headers);
    let currency = input.currency.trim().to_uppercase();
    let create = CreateInvoice {
        crm_company_id: input.crm_company_id.trim().parse().ok(),
        crm_contact_id: input.crm_contact_id.trim().parse().ok(),
        currency: Some(currency.clone()),
        status: "draft".into(),
        ..Default::default()
    };
    match crate::invoices::create(&state, &create).await {
        Ok(invoice) => Ok(Redirect::to(&format!("/invoices/{}", invoice.id)).into_response()),
        Err(e) => {
            let error = page_error(e, &tr)?;
            let (company_options, contact_options, crm_down) =
                recipient_options(&state, input.crm_company_id.trim(), input.crm_contact_id.trim(), &tr).await;
            Ok(HtmlTemplate(InvoiceNewTemplate { tr, company_options, contact_options, currency, crm_down, has_error: true, error })
                .into_response())
        }
    }
}

pub(super) async fn delete_invoice_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let invoice = db::get_invoice(&state.pool, id).await?;
    // ADR 15: only drafts may be hard-deleted; issued invoices must
    // be cancelled instead (GoBD bookkeeping). A run's hours go back
    // to tiny-time first (B9).
    if let Err(e) = crate::billing::delete_draft(&state, &invoice).await {
        return Err(AppError::bad_request(page_error(e, &tr(&headers))?));
    }
    let next = safe_next(&form.next);
    // The deleted draft's own page is gone.
    let next = if next == format!("/invoices/{id}") { "/invoices".to_string() } else { next };
    Ok(redirect_response(&headers, &next))
}

#[derive(Deserialize)]
pub(super) struct PaymentForm {
    #[serde(default)]
    pub(super) paid_on: String,
    #[serde(default)]
    pub(super) amount: String,
    #[serde(default)]
    pub(super) note: String,
}

/// Record a payment or, with a negative amount, a refund (plan B12, B21).
pub(super) async fn record_payment_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<PaymentForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let tr = tr(&headers);
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let result = match tiny_core::money::parse_decimal(&form.amount) {
        Ok(amount_cents) => {
            let input = tiny_orders_api::RecordPayment { paid_on: form.paid_on.trim().to_string(), amount_cents, note: form.note.clone() };
            crate::invoices::record_payment(&state, id, &input, &by).await.map(|_| ())
        }
        Err(e) => Err(ValidationError::new(e.code).arg("value", form.amount.as_str()).into()),
    };
    match result {
        Ok(()) => Ok(redirect_response(&headers, &format!("/invoices/{id}?notice=payment#payments"))),
        Err(e) => {
            let msg = page_error(e, &tr)?;
            let invoice = db::get_invoice(&state.pool, id).await?;
            let typed = Typed { payment: Some(form), ..Default::default() };
            render_typed(&state, &caller, &headers, invoice, typed, msg, String::new()).await
        }
    }
}

/// Delete a payment entered by mistake (B19).
pub(super) async fn delete_payment_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path((id, payment_id)): Path<(i64, i64)>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::invoices::delete_payment(&state, id, payment_id, &by).await.map_err(AppError::from)?;
    Ok(redirect_response(&headers, &format!("/invoices/{id}?notice=payment_deleted#payments")))
}

#[derive(Deserialize)]
pub(super) struct CreditForm {
    #[serde(default)]
    pub(super) full: String,
}

/// Start a credit note (B18): in full, issued at once, or a draft to
/// lower. Goes to the credit note.
pub(super) async fn credit_note_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<CreditForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let full = !form.full.is_empty();
    match crate::invoices::credit(&state, id, full).await {
        Ok(credit) => {
            let notice = if full { "credited" } else { "credit_draft" };
            Ok(redirect_response(&headers, &format!("/invoices/{}?notice={notice}", credit.id)))
        }
        Err(e) => {
            let msg = page_error(e, &tr(&headers))?;
            let invoice = db::get_invoice(&state.pool, id).await?;
            render_page(&state, &caller, &headers, invoice, None, msg, String::new()).await
        }
    }
}
