//! Server-rendered web UI (ADR 85). Every form works without JavaScript;
//! books.js only saves typing.

use askama::Template;
use axum::extract::{DefaultBodyLimit, Form, Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::{Locale, Tr};
use tiny_core::money::parse_decimal;
use tiny_core::settings::Settings;

use crate::access::{Person, Reader, ADVISER_GROUP};
use crate::i18n::{tr, validation_err};
use crate::web_billing::{billed_view, BilledView};
use crate::web_reading::ReadPanel;
use crate::{api, billing, db, einvoice, handover, reading, service, AppState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/receipts", post(upload).layer(DefaultBodyLimit::max(api::UPLOAD_BODY_BYTES)))
        .route("/receipts/{id}", get(show).post(save))
        .route("/receipts/{id}/file", get(file))
        .route("/receipts/{id}/set-aside", post(set_aside))
        .route("/receipts/{id}/reopen", post(reopen))
        .route("/receipts/{id}/delete", post(delete))
        .route("/receipts/{id}/payments", post(add_payment))
        .route("/receipts/{id}/payments/{payment}/delete", post(remove_payment))
        .merge(crate::web_bank::router())
        .merge(crate::web_billing::router())
        .merge(crate::web_reading::router())
        .merge(crate::web_mailbox::router())
        .route("/handovers", get(handovers).post(create_handover))
        .route("/handovers/{id}/zip", get(zip))
        .route("/settings", get(settings))
        .route("/settings/adviser", post(save_adviser))
        .route("/settings/categories", post(create_category))
        .route("/settings/categories/{id}", post(update_category))
        .route("/search", get(search_page))
        .route("/static/books.js", get(books_js))
}

pub(crate) struct HtmlTemplate<T>(pub(crate) T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

const PAGE: i64 = 50;

struct Choice {
    value: String,
    label: String,
    selected: bool,
}

fn category_label(tr: &Tr, c: &Category) -> String {
    match &c.key {
        Some(key) if c.name.is_empty() => tr.t_enum("category", key),
        _ => c.name.clone(),
    }
}

/// Cents for a form field, with the reader's decimal separator.
fn field_text(cents: Option<i64>, locale: Locale) -> String {
    let text = cents.map(cents_text).unwrap_or_default();
    local(&text, locale)
}

fn local(number: &str, locale: Locale) -> String {
    if locale == Locale::De {
        number.replace('.', ",")
    } else {
        number.to_string()
    }
}

/// Amounts and rates in a message, with the reader's decimal separator.
/// `value` is what someone typed and stays as it is.
pub(crate) fn local_args(args: &[(String, String)], locale: Locale) -> Vec<(String, String)> {
    let arg = |(k, v): &(String, String)| (k.clone(), if k == "value" { v.clone() } else { local(v, locale) });
    args.iter().map(arg).collect()
}

/// `2027-03` as people write it.
fn month_label(month: &str, locale: Locale) -> String {
    match month.split_once('-') {
        Some((y, m)) if locale == Locale::De => format!("{m}.{y}"),
        _ => month.to_string(),
    }
}

/// What a receipt is called while its supplier isn't typed in yet.
fn title(r: &Receipt) -> String {
    if r.supplier.is_empty() {
        r.file_name.clone()
    } else {
        r.supplier.clone()
    }
}

// ---- List ----

struct Tab {
    /// Keeps the search and the filters.
    url: String,
    label: String,
    count: i64,
    current: bool,
}

struct ReceiptRow {
    id: i64,
    title: String,
    number: String,
    date: String,
    category: String,
    total: String,
    by: String,
    /// A label and its colour: what is missing, or what is paid.
    status: String,
    status_class: &'static str,
    duplicate: bool,
    /// Something is new since it was handed over.
    changed: bool,
}

#[derive(Template)]
#[template(path = "home.html")]
struct HomeTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    tabs: Vec<Tab>,
    state: String,
    receipts: Vec<ReceiptRow>,
    total: i64,
    q: String,
    months: Vec<Choice>,
    categories: Vec<Choice>,
    filtered: bool,
    /// Links to the pages before and after this one; empty: none.
    newer: String,
    older: String,
    notice: String,
    /// The receipt that a photo has just become; 0: none.
    photo: i64,
    errors: Vec<String>,
    max_mb: String,
    /// That receipts can be sent by mail too; empty: they can't.
    by_mail: String,
}

#[derive(Debug, Default, Deserialize)]
struct HomeQuery {
    #[serde(default)]
    state: String,
    #[serde(default)]
    q: String,
    #[serde(default)]
    month: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    page: i64,
    /// How many files an upload added.
    #[serde(default)]
    added: Option<i64>,
    /// The receipt that a photo has just become.
    #[serde(default)]
    photo: Option<i64>,
    /// `set-aside` or `deleted`: what just happened to a receipt.
    #[serde(default)]
    done: String,
}

fn status_of(tr: &Tr, r: &Receipt) -> (String, &'static str) {
    match r.state.as_str() {
        STATE_INBOX if r.problems().is_empty() => (tr.t("status-ready"), "is-info"),
        STATE_INBOX => (tr.t("status-incomplete"), "is-warning"),
        STATE_CHECKED => match r.payment_state() {
            "paid" => (tr.t("payment-paid"), "is-success"),
            "partly" => (tr.t("payment-partly"), "is-warning"),
            _ => (tr.t("payment-open"), "is-warning"),
        },
        _ => (tr.t("state-set_aside"), "is-closed"),
    }
}

async fn render_home(state: &AppState, who: &Person, headers: &HeaderMap, q: HomeQuery, errors: Vec<String>) -> AppResult<HomeTemplate> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let shown = STATES.iter().copied().find(|s| *s == q.state).unwrap_or(STATE_INBOX);
    let shown = if who.adviser { STATE_CHECKED } else { shown };
    let mut page = q.page.max(0);
    let mut params = ListParams {
        state: Some(shown.to_string()),
        q: Some(q.q.trim().to_string()).filter(|q| !q.is_empty()),
        month: Some(q.month.clone()).filter(|m| check_month(m).is_ok()),
        category_id: q.category.parse().ok(),
        project_id: None,
        limit: Some(PAGE),
        offset: Some(page.saturating_mul(PAGE)),
    };
    let mut found = db::list(&state.pool, who, &params).await?;
    if found.receipts.is_empty() && found.total > 0 {
        // The list got shorter since the link was made: its last page.
        page = (found.total - 1) / PAGE;
        params.offset = Some(page * PAGE);
        found = db::list(&state.pool, who, &params).await?;
    }
    let counts = db::counts(&state.pool, who, &params).await?;
    let link = |state: &str, page: i64| {
        use tiny_core::web::urlencode as enc;
        let page = if page > 0 { format!("&page={page}") } else { String::new() };
        format!("/?state={state}&q={}&month={}&category={}{page}", enc(q.q.trim()), enc(&q.month), enc(&q.category))
    };
    let categories = db::categories(&state.pool).await?;
    let category = |id: Option<i64>| categories.iter().find(|c| Some(c.id) == id).map(|c| category_label(&tr, c)).unwrap_or_default();
    let tabs = STATES
        .iter()
        .map(|s| Tab { url: link(s, 0), label: tr.t_enum("state", s), count: counts.get(*s).copied().unwrap_or(0), current: *s == shown })
        .collect();
    let receipts = found
        .receipts
        .iter()
        .map(|r| {
            let (status, status_class) = status_of(&tr, r);
            ReceiptRow {
                id: r.id,
                title: title(r),
                number: r.number.clone(),
                date: r.receipt_date.as_deref().map(|d| fmt.date(d)).unwrap_or_default(),
                category: category(r.category_id),
                total: r.total_cents.map(|c| fmt.money(c, &r.currency)).unwrap_or_default(),
                by: r.uploaded_by.clone(),
                status,
                status_class,
                duplicate: !r.duplicates.is_empty(),
                changed: who.manages && r.changed_since_handover,
            }
        })
        .collect();
    let newer = if page > 0 { link(shown, page - 1) } else { String::new() };
    let older = if params.offset.unwrap_or(0).saturating_add(PAGE) < found.total { link(shown, page + 1) } else { String::new() };
    let mut months = db::months(&state.pool, who, shown).await?;
    // A month chosen in another tab may have nothing here; the filter
    // still has to show it.
    if let Some(m) = params.month.as_ref().filter(|m| !months.contains(m)) {
        months.push(m.clone());
        months.sort_by(|a, b| b.cmp(a));
    }
    let months = months
        .into_iter()
        .map(|m| Choice { label: month_label(&m, tr.locale()), selected: params.month.as_deref() == Some(&m), value: m })
        .collect();
    let choices = categories
        .iter()
        .map(|c| Choice { value: c.id.to_string(), label: category_label(&tr, c), selected: params.category_id == Some(c.id) })
        .collect();
    let notice = match (q.added, q.done.as_str()) {
        _ if q.photo.is_some() => tr.t("notice-photo"),
        (Some(n), _) if n > 0 => tr.t_var("notice-added", "count", n),
        (_, "set-aside") => tr.t("notice-set-aside"),
        (_, "deleted") => tr.t("notice-deleted"),
        (_, "checked") => tr.t("notice-checked-last"),
        _ => String::new(),
    };
    Ok(HomeTemplate {
        current: "receipts",
        manages: who.manages,
        adviser: who.adviser,
        tabs,
        state: shown.to_string(),
        receipts,
        total: found.total,
        filtered: params.q.is_some() || params.month.is_some() || params.category_id.is_some(),
        q: q.q,
        months,
        categories: choices,
        newer,
        older,
        notice,
        photo: q.photo.unwrap_or_default(),
        errors,
        max_mb: (MAX_FILE_BYTES / 1_000_000).to_string(),
        by_mail: match crate::mailbox::mailbox(&state.pool).await?.filter(|m| m.enabled && who.manages) {
            Some(m) => tr.t_var("upload-by-mail", "address", m.address),
            None => String::new(),
        },
        tr,
    })
}

async fn home(State(state): State<AppState>, Reader(who): Reader, headers: HeaderMap, Query(q): Query<HomeQuery>) -> AppResult<Response> {
    Ok(HtmlTemplate(render_home(&state, &who, &headers, q, Vec::new()).await?).into_response())
}

#[derive(Debug, Deserialize)]
struct UploadQuery {
    /// Taken with the camera button: the next photo is probably about to
    /// follow, so the list stays open.
    #[serde(default)]
    camera: bool,
}

async fn upload(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Query(q): Query<UploadQuery>,
    form: Multipart,
) -> AppResult<Response> {
    let (receipts, refused) = match api::receive(&state, &who, form).await {
        Ok(done) => done,
        Err(e @ AppError::BadRequestCode { .. }) => (Vec::new(), vec![(String::new(), e)]),
        Err(e) => return Err(e),
    };
    if refused.is_empty() {
        let to = match receipts.as_slice() {
            [photo] if q.camera => format!("/?photo={}", photo.id),
            // One receipt: straight to typing it in.
            [only] => format!("/receipts/{}", only.id),
            many => format!("/?added={}", many.len()),
        };
        return Ok(Redirect::to(&to).into_response());
    }
    let tr = tr(&headers);
    let errors = refused
        .into_iter()
        .map(|(name, e)| {
            let reason = match &e {
                AppError::Unavailable(_) => tr.t("files-unavailable"),
                AppError::Internal(e) => {
                    tracing::error!("a receipt could not be stored: {e:#}");
                    tr.t("upload-failed")
                }
                e => e.localized(&tr),
            };
            if name.is_empty() {
                reason
            } else {
                format!("{name}: {reason}")
            }
        })
        .collect();
    let added = Some(receipts.len() as i64);
    let page = render_home(&state, &who, &headers, HomeQuery { added, ..Default::default() }, errors).await?;
    Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
}

// ---- One receipt ----

/// A row of amounts as the form shows it.
#[derive(Debug, Clone, Default)]
struct RateFields {
    rate: String,
    net: String,
    tax: String,
    gross: String,
}

impl RateFields {
    /// As it was read from the file, with its gaps.
    fn read(t: &TaxEntry, locale: Locale) -> Self {
        Self {
            rate: t.rate_bp.map(|r| local(&rate_text(r), locale)).unwrap_or_default(),
            net: field_text(t.net_cents, locale),
            tax: field_text(t.tax_cents, locale),
            gross: field_text(t.gross_cents, locale),
        }
    }
}

/// The form's fields as text, so that what someone typed comes back with
/// the message about what is wrong with it.
#[derive(Debug, Clone, Default)]
struct Fields {
    revision: i64,
    supplier: String,
    supplier_vat_id: String,
    number: String,
    receipt_date: String,
    service_from: String,
    service_to: String,
    currency: String,
    total: String,
    booked: String,
    tax_case: String,
    category_id: String,
    project_id: String,
    note: String,
    on_the_spot: bool,
    rates: Vec<RateFields>,
}

impl Fields {
    fn of(r: &Receipt, locale: Locale) -> Fields {
        let id = |id: Option<i64>| id.map(|id| id.to_string()).unwrap_or_default();
        Fields {
            revision: r.revision,
            supplier: r.supplier.clone(),
            supplier_vat_id: r.supplier_vat_id.clone(),
            number: r.number.clone(),
            receipt_date: r.receipt_date.clone().unwrap_or_default(),
            service_from: r.service_from.clone().unwrap_or_default(),
            service_to: r.service_to.clone().unwrap_or_default(),
            currency: r.currency.clone(),
            total: field_text(r.total_cents, locale),
            booked: field_text(r.booked_cents, locale),
            tax_case: r.tax_case.clone(),
            category_id: id(r.category_id),
            project_id: id(r.project_id),
            note: r.note.clone(),
            on_the_spot: false,
            rates: r
                .taxes
                .iter()
                .map(|t| RateFields {
                    rate: local(&rate_text(t.rate_bp), locale),
                    net: field_text(Some(t.net_cents), locale),
                    tax: field_text(Some(t.tax_cents), locale),
                    gross: field_text(Some(t.gross_cents), locale),
                })
                .collect(),
        }
    }

    /// From the posted pairs; the four amount fields repeat per rate.
    fn from_pairs(pairs: &[(String, String)]) -> Fields {
        let all = |name: &str| pairs.iter().filter(|(k, _)| k == name).map(|(_, v)| v.clone()).collect::<Vec<_>>();
        let one = |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).unwrap_or_default();
        let (rates, nets, taxes, grosses) = (all("rate"), all("net"), all("tax"), all("gross"));
        let at = |list: &[String], i: usize| list.get(i).cloned().unwrap_or_default();
        Fields {
            revision: one("revision").parse().unwrap_or(0),
            supplier: one("supplier"),
            supplier_vat_id: one("supplier_vat_id"),
            number: one("number"),
            receipt_date: one("receipt_date"),
            service_from: one("service_from"),
            service_to: one("service_to"),
            currency: one("currency"),
            total: one("total"),
            booked: one("booked"),
            tax_case: one("tax_case"),
            category_id: one("category_id"),
            project_id: one("project_id"),
            note: one("note"),
            on_the_spot: one("on_the_spot") == "1",
            rates: (0..rates.len().min(MAX_TAX_LINES + 1))
                .map(|i| RateFields { rate: at(&rates, i), net: at(&nets, i), tax: at(&taxes, i), gross: at(&grosses, i) })
                .collect(),
        }
    }

    fn input(&self) -> AppResult<ReceiptInput> {
        let cents = |text: &str| -> AppResult<Option<i64>> {
            if text.trim().is_empty() {
                return Ok(None);
            }
            parse_decimal(text).map(Some).map_err(|e| validation_err(ValidationError { code: e.code, args: e.args }))
        };
        // "19", "19 %" and "7,7" are all rates; two decimals are basis points.
        let rate = |text: &str| cents(text.trim().trim_end_matches('%'));
        let mut entries = Vec::new();
        for r in &self.rates {
            entries.push(TaxEntry {
                rate_bp: rate(&r.rate)?,
                net_cents: cents(&r.net)?,
                tax_cents: cents(&r.tax)?,
                gross_cents: cents(&r.gross)?,
            });
        }
        let (total_cents, taxes) = complete(cents(&self.total)?, &entries).map_err(validation_err)?;
        Ok(ReceiptInput {
            revision: self.revision,
            supplier: self.supplier.clone(),
            supplier_vat_id: self.supplier_vat_id.clone(),
            number: self.number.clone(),
            receipt_date: Some(self.receipt_date.clone()),
            service_from: Some(self.service_from.clone()),
            service_to: Some(self.service_to.clone()),
            currency: self.currency.clone(),
            total_cents,
            booked_cents: cents(&self.booked)?,
            tax_case: self.tax_case.clone(),
            category_id: self.category_id.parse().ok(),
            project_id: self.project_id.parse().ok(),
            note: self.note.clone(),
            taxes,
            paid_on_the_spot: self.on_the_spot,
        })
    }
}

struct DuplicateView {
    id: i64,
    text: String,
}

struct PaymentView {
    id: i64,
    date: String,
    amount: String,
    from_bank: bool,
    /// For the label of its remove button.
    label: String,
}

struct EventView {
    what: String,
    by: String,
    at: String,
    changes: Vec<String>,
}

struct Fact {
    label: String,
    value: String,
}

struct RateView {
    rate: String,
    net: String,
    tax: String,
    gross: String,
}

/// An e-invoice for people to read.
struct InvoiceView {
    credit_note: bool,
    facts: Vec<Fact>,
    lines: Vec<ELineView>,
    /// That the file has more lines than are shown.
    more_lines: String,
    rates: Vec<RateView>,
    notes: Vec<String>,
}

struct ELineView {
    text: String,
    quantity: String,
    net: String,
}

fn invoice_view(tr: &Tr, fmt: &Fmt, i: EInvoice) -> InvoiceView {
    let locale = tr.locale();
    let money = |c: i64| fmt.money(c, &i.currency);
    let day = |d: &Option<String>| d.as_deref().map(|d| fmt.date(d)).unwrap_or_default();
    let amount = |c: Option<i64>| c.map(money).unwrap_or_default();
    let party = |p: &EParty| [&p.name, &p.address, &p.vat_id].into_iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join("\n");
    // Paid in advance: only then does what is left say something new.
    let left = i.payable_cents.filter(|_| i.prepaid_cents.is_some());
    let facts = [
        (tr.t("change-supplier"), party(&i.seller)),
        (tr.t("einvoice-buyer"), party(&i.buyer)),
        (tr.t("change-number"), i.number.clone()),
        (tr.t("change-date"), day(&i.issue_date)),
        (tr.t("change-service-from"), day(&i.service_from)),
        (tr.t("change-service-to"), day(&i.service_to)),
        (tr.t("einvoice-due"), day(&i.due_date)),
        (tr.t("einvoice-iban"), i.iban.clone()),
        (tr.t("gross"), amount(i.total_cents)),
        (tr.t("einvoice-prepaid"), amount(i.prepaid_cents)),
        (tr.t("einvoice-left"), amount(left)),
    ];
    let rate = |t: &ETax| RateView {
        rate: format!("{} %", local(&rate_text(t.rate_bp), locale)),
        net: money(t.net_cents),
        tax: money(t.tax_cents),
        gross: money(t.net_cents + t.tax_cents),
    };
    let line = |l: &ELine| ELineView { text: l.text.clone(), quantity: local(&l.quantity, locale), net: amount(l.net_cents) };
    let mut notes: Vec<String> = i.taxes.iter().map(|t| t.reason.clone()).filter(|r| !r.is_empty()).collect();
    for n in &i.notes {
        if !notes.contains(n) {
            notes.push(n.clone());
        }
    }
    InvoiceView {
        credit_note: i.credit_note,
        facts: facts.into_iter().filter(|(_, v)| !v.is_empty()).map(|(label, value)| Fact { label, value }).collect(),
        lines: i.lines.iter().map(line).collect(),
        more_lines: match i.lines_total - i.lines.len() as i64 {
            0 => String::new(),
            n => tr.t_var("einvoice-more-lines", "count", n),
        },
        rates: i.taxes.iter().map(rate).collect(),
        notes,
    }
}

#[derive(Template)]
#[template(path = "receipt.html")]
struct ReceiptTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    id: i64,
    revision: i64,
    title: String,
    state: String,
    state_label: String,
    state_class: &'static str,
    notice: String,
    error: String,
    /// What keeps it from being checked.
    problems: Vec<String>,
    duplicates: Vec<DuplicateView>,
    /// What to know about the details that came from an e-invoice.
    einvoice_note: String,
    /// The details that say something else than the e-invoice.
    differences: Vec<String>,
    /// An e-invoice in XML, in place of a picture of the original.
    invoice: Option<InvoiceView>,
    handed_over: String,
    /// Printed tax a cent or two from ours.
    rounding: Vec<String>,
    has_file: bool,
    /// `image`, `pdf` or `other`.
    file_kind: &'static str,
    file_url: String,
    file_name: String,
    file_size: String,
    file_locked: bool,
    handed_in: String,
    checked: String,
    can_edit: bool,
    can_delete: bool,
    can_pay: bool,
    fields: Fields,
    /// Reading the file, or what to do about it (ADR 103).
    read_panel: Option<ReadPanel>,
    /// That fields were filled from the file, and which.
    read_note: String,
    from_file: Vec<&'static str>,
    suppliers: Vec<String>,
    home_currency: String,
    tax_cases: Vec<Choice>,
    categories: Vec<Choice>,
    /// `None`: tiny-projects doesn't answer; the link stays as it is.
    projects: Option<Vec<Choice>>,
    facts: Vec<Fact>,
    rates: Vec<RateView>,
    payments: Vec<PaymentView>,
    payment_label: String,
    payment_class: &'static str,
    /// The form for another payment.
    payment: PaymentForm,
    /// The invoice it is billed on (ADR 102).
    billed: Option<BilledView>,
    /// tiny-orders can't say whether it is billed.
    billing_unknown: bool,
    can_bill: bool,
    events: Vec<EventView>,
}

impl ReceiptTemplate {
    /// Whether a field was filled from the file.
    fn is_read(&self, field: &str) -> bool {
        self.from_file.contains(&field)
    }

    fn mark(&self, field: &str) -> &'static str {
        if self.is_read(field) {
            " is-suggested"
        } else {
            ""
        }
    }
}

/// The projects this person sees, by name; `None` when tiny-projects
/// isn't there or doesn't answer (ADR 6).
async fn projects(state: &AppState, who: &Person) -> Option<Vec<(i64, String)>> {
    if !tiny_core::availability::is_available(&state.projects_url).await {
        return None;
    }
    let mut client = tiny_projects_client::TinyProjectsClient::with_timeout(state.projects_url.clone(), std::time::Duration::from_secs(2));
    if let Some(token) = &who.token {
        client = client.with_user_token(token);
    }
    match client.list_projects().await {
        Ok(list) => {
            let mut names: Vec<(i64, String)> = list.into_iter().map(|p| (p.id, p.name)).collect();
            names.sort_by_key(|(_, name)| name.to_lowercase());
            Some(names)
        }
        Err(e) => {
            tracing::warn!("projects for the receipt form: {e}");
            None
        }
    }
}

/// One change in the history as a sentence.
fn change_text(tr: &Tr, fmt: &Fmt, currency: &str, c: &Change) -> String {
    let value = |v: &str| match c.field.as_str() {
        "date" | "service-from" | "service-to" => fmt.date(v),
        "tax-case" => tr.t_enum("tax-case", v),
        "category" => tr.t_enum("category", v),
        "total" | "booked" | "taxes" => local(v, tr.locale()),
        "payment" => match v.split_once(": ") {
            Some((day, amount)) => format!("{} {}, {}", local(amount, tr.locale()), currency, fmt.date(day)),
            None => v.to_string(),
        },
        _ => v.to_string(),
    };
    let args =
        [("field".to_string(), tr.t_enum("change", &c.field)), ("from".to_string(), value(&c.from)), ("to".to_string(), value(&c.to))];
    match (c.from.is_empty(), c.to.is_empty()) {
        (true, _) => tr.t_code("history-set", &args),
        (_, true) => tr.t_code("history-cleared", &args),
        _ => tr.t_code("history-changed", &args),
    }
}

#[derive(Default)]
pub(crate) struct Shown {
    /// What was typed, when it couldn't be saved.
    fields: Option<Fields>,
    /// The same for a payment.
    payment: Option<PaymentForm>,
    notice: String,
    error: String,
}

async fn render_receipt(state: &AppState, who: &Person, headers: &HeaderMap, id: i64, shown: Shown) -> AppResult<ReceiptTemplate> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let locale = tr.locale();
    let mut r = service::get(state, who, id).await?;
    let can_edit = service::may_edit(who, &r);
    let name = title(&r);
    // What was read from the file is only in the form, and only until it
    // was sent once: then what the person typed counts.
    let read = if can_edit { reading::suggested(&state.pool, id).await? } else { None };
    let read_panel = if can_edit && read.is_none() { crate::web_reading::panel(state, who, &tr, &r).await? } else { None };
    let (mut from_file, mut read_note, mut read_rates) = (Vec::new(), String::new(), None);
    if let Some(read) = read.filter(|_| shown.fields.is_none()) {
        (r, from_file) = reading::answer::fill(&r, &read);
        read_note = tr.t_var("reading-filled", "host", read.host);
        if read.pages_read < read.pages_total {
            let args = [("read", read.pages_read), ("total", read.pages_total)].map(|(k, v)| (k.to_string(), v.to_string()));
            read_note = format!("{read_note} {}", tr.t_code("reading-filled-part", &args));
        }
        read_rates = from_file.contains(&"taxes").then_some(read.taxes);
    }
    let money = |c: i64| fmt.money(c, &r.currency);
    let mut fields = shown.fields.unwrap_or_else(|| Fields::of(&r, locale));
    if let Some(rates) = read_rates {
        fields.rates = rates.iter().map(|t| RateFields::read(t, locale)).collect();
    }
    // Room for a supermarket receipt; books.js hides what isn't needed.
    let rows = (fields.rates.iter().filter(|r| !r.rate.is_empty() || !r.gross.is_empty() || !r.net.is_empty()).count() + 1)
        .clamp(3, MAX_TAX_LINES);
    if fields.rates.len() < rows {
        fields.rates.resize(rows, RateFields::default());
    }

    let all_categories = db::categories(&state.pool).await?;
    let categories = all_categories
        .iter()
        .filter(|c| !c.archived || fields.category_id == c.id.to_string())
        .map(|c| Choice { value: c.id.to_string(), label: category_label(&tr, c), selected: fields.category_id == c.id.to_string() })
        .collect();
    // The tax adviser has no part in the projects.
    let known = if who.adviser { None } else { projects(state, who).await };
    let unnamed = |id: &str| tr.t_var("project-unnamed", "id", id);
    let project_name = known
        .iter()
        .flatten()
        .find(|(id, _)| Some(*id) == r.project_id)
        .map(|(_, name)| name.clone())
        .or_else(|| r.project_id.filter(|_| !who.adviser).map(|id| unnamed(&id.to_string())));
    let projects = known.map(|list| {
        let mut out: Vec<Choice> = list
            .into_iter()
            .map(|(id, label)| Choice { selected: fields.project_id == id.to_string(), value: id.to_string(), label })
            .collect();
        // One this person can't see, or that is gone: keep it, unnamed.
        if !fields.project_id.is_empty() && !out.iter().any(|c| c.selected) {
            out.push(Choice { value: fields.project_id.clone(), label: unnamed(&fields.project_id), selected: true });
        }
        out
    });

    let home_currency = tiny_core::org::default_currency();
    let mut facts = Vec::new();
    if !can_edit {
        let mut fact = |label: &str, value: String| {
            if !value.is_empty() {
                facts.push(Fact { label: tr.t_enum("change", label), value });
            }
        };
        let day = |d: &Option<String>| d.as_deref().map(|d| fmt.date(d)).unwrap_or_default();
        fact("supplier", r.supplier.clone());
        fact("vat-id", r.supplier_vat_id.clone());
        fact("number", r.number.clone());
        fact("date", day(&r.receipt_date));
        fact("service-from", day(&r.service_from));
        fact("service-to", day(&r.service_to));
        fact("total", r.total_cents.map(money).unwrap_or_default());
        fact("booked", r.booked_cents.map(|c| fmt.money(c, &home_currency)).unwrap_or_default());
        fact("tax-case", tr.t_enum("tax-case", &r.tax_case));
        fact("category", all_categories.iter().find(|c| Some(c.id) == r.category_id).map(|c| category_label(&tr, c)).unwrap_or_default());
        fact("project", project_name.unwrap_or_default());
        fact("note", r.note.clone());
    }
    let rates = r
        .taxes
        .iter()
        .map(|t| RateView {
            rate: format!("{} %", local(&rate_text(t.rate_bp), locale)),
            net: money(t.net_cents),
            tax: money(t.tax_cents),
            gross: money(t.gross_cents),
        })
        .collect();
    let duplicates = r
        .duplicates
        .iter()
        .map(|d| {
            let mut text = if d.supplier.is_empty() { tr.t_var("receipt-unnamed", "id", d.id) } else { d.supplier.clone() };
            for part in [d.number.clone(), d.receipt_date.as_deref().map(|d| fmt.date(d)).unwrap_or_default()] {
                if !part.is_empty() {
                    text = format!("{text}, {part}");
                }
            }
            if d.same_file {
                text = format!("{text} ({})", tr.t("duplicate-same-file"));
            }
            DuplicateView { id: d.id, text }
        })
        .collect();
    let problems = match r.state.as_str() {
        STATE_INBOX => r.problems().iter().map(|e| tr.t_code(e.code, &local_args(&e.args, locale))).collect(),
        _ => Vec::new(),
    };
    let rounding = r
        .rounding()
        .iter()
        .map(|t| {
            let args = [
                ("rate".to_string(), local(&rate_text(t.rate_bp), locale)),
                ("printed".to_string(), money(t.tax_cents)),
                ("expected".to_string(), money(tax_on_net(t.net_cents, t.rate_bp))),
            ];
            tr.t_code("rounding-note", &args)
        })
        .collect();
    let payments = r
        .payments
        .iter()
        .map(|p| {
            let (date, amount) = (fmt.date(&p.paid_on), money(p.amount_cents));
            let args = [("amount".to_string(), amount.clone()), ("date".to_string(), date.clone())];
            PaymentView {
                id: p.id,
                from_bank: who.manages && p.from_bank && tiny_core::features::on("books.bank"),
                label: tr.t_code("payment-remove", &args),
                date,
                amount,
            }
        })
        .collect();
    let payment_state = r.payment_state();
    let payment = shown.payment.unwrap_or_else(|| PaymentForm {
        paid_on: fmt.today(),
        amount: field_text(r.total_cents.map(|t| t - r.paid_cents).filter(|c| *c != 0), locale),
    });
    let read = db::einvoice(&state.pool, id).await?;
    let differences: Vec<String> = match &read {
        Some(i) if can_edit => einvoice::differences(i, &r).iter().map(|f| tr.t_enum("change", f)).collect(),
        _ => Vec::new(),
    };
    let einvoice_note = match (r.einvoice.as_str(), &read) {
        _ if !can_edit => String::new(),
        ("unreadable", _) => tr.t("einvoice-unreadable"),
        ("read", Some(i)) if differences.is_empty() && i.embedded => tr.t("einvoice-read-embedded"),
        ("read", _) if differences.is_empty() => tr.t("einvoice-read"),
        _ => String::new(),
    };
    let invoice = read.filter(|i| !i.embedded).map(|i| invoice_view(&tr, &fmt, i));
    let handed_over = match &r.handed_over_at {
        Some(at) if who.manages && r.changed_since_handover => tr.t_var("handed-over-changed", "date", fmt.day(at)),
        Some(at) if who.manages => tr.t_var("handed-over-on", "date", fmt.day(at)),
        _ => String::new(),
    };
    // Once checked it may be on an invoice, also after it was reopened.
    let (billed, billing_unknown) = if r.file_locked && !who.adviser && billing::in_use() {
        match billing::billed(state, who, id).await {
            Ok(b) => (b.map(|b| billed_view(&tr, &fmt, &b)), false),
            Err(_) => (None, who.bills),
        }
    } else {
        (None, false)
    };
    // Who did what, and every earlier value, stays among the members.
    let events = if who.adviser { Vec::new() } else { db::events(&state.pool, id).await? };
    let events = events
        .into_iter()
        .rev()
        .map(|e| EventView {
            what: tr.t_enum("event", &e.kind),
            by: e.by,
            at: fmt.datetime(&e.at),
            changes: e.changes.iter().map(|c| change_text(&tr, &fmt, &r.currency, c)).collect(),
        })
        .collect();
    let by_at = |key: &str, by: &str, at: &str| {
        let args = [("by".to_string(), by.to_string()), ("at".to_string(), fmt.datetime(at))];
        tr.t_code(key, &args)
    };
    let handed_in = if r.source == "mail" {
        let subject = crate::mailbox::subject_of(&state.pool, id).await?;
        let about = if subject.is_empty() { String::new() } else { tr.t_var("handed-in-subject", "subject", subject) };
        format!("{} {about}", by_at("handed-in-mail", &r.uploaded_by, &r.created_at)).trim_end().to_string()
    } else {
        by_at("handed-in-by", &r.uploaded_by, &r.created_at)
    };
    Ok(ReceiptTemplate {
        current: "receipts",
        manages: who.manages,
        adviser: who.adviser,
        id,
        revision: r.revision,
        title: name,
        state_label: tr.t_enum("state", &r.state),
        state_class: match r.state.as_str() {
            STATE_CHECKED => "is-success",
            STATE_INBOX => "is-warning",
            _ => "is-closed",
        },
        notice: shown.notice,
        error: shown.error,
        problems,
        duplicates,
        einvoice_note,
        differences,
        invoice,
        handed_over,
        rounding,
        has_file: r.file_id.is_some(),
        file_kind: match r.content_type.as_str() {
            "application/pdf" => "pdf",
            "image/jpeg" | "image/png" => "image",
            _ => "other",
        },
        // The hash changes with the content.
        file_url: format!("/receipts/{id}/file?v={}", r.sha256.chars().take(12).collect::<String>()),
        file_name: r.file_name.clone(),
        file_size: tiny_files_client::api::human_size(r.file_size, locale == Locale::De),
        file_locked: r.file_locked,
        handed_in,
        checked: r.checked_at.as_deref().map(|at| by_at("checked-by", &r.checked_by, at)).unwrap_or_default(),
        can_edit,
        can_delete: service::may_delete(who, &r),
        can_pay: service::may_pay(who, &r),
        suppliers: if can_edit { db::suppliers(&state.pool, who).await? } else { Vec::new() },
        tax_cases: TAX_CASES
            .iter()
            .map(|c| Choice { value: c.to_string(), label: tr.t_enum("tax-case", c), selected: fields.tax_case == *c })
            .collect(),
        categories,
        projects,
        facts,
        rates,
        payments,
        payment_label: tr.t_enum("payment", payment_state),
        payment_class: if payment_state == "paid" { "is-success" } else { "is-warning" },
        payment,
        can_bill: who.bills && billing::in_use() && r.state == STATE_CHECKED && billed.is_none() && !billing_unknown,
        billed,
        billing_unknown,
        events,
        home_currency,
        state: r.state,
        read_panel,
        read_note,
        from_file,
        fields,
        tr,
    })
}

#[derive(Debug, Default, Deserialize)]
struct ShowQuery {
    #[serde(default)]
    done: String,
}

async fn show(
    State(state): State<AppState>,
    Reader(who): Reader,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<ShowQuery>,
) -> AppResult<Response> {
    let t = tr(&headers);
    let notice = match q.done.as_str() {
        "saved" => t.t("notice-saved"),
        "next" => t.t("notice-checked-next"),
        "reopened" => t.t("notice-reopened"),
        "billed" => t.t("notice-billed"),
        _ => String::new(),
    };
    let error = if q.done == "billing-unknown" { t.t("billing-no-answer") } else { String::new() };
    let page = render_receipt(&state, &who, &headers, id, Shown { notice, error, ..Default::default() }).await?;
    Ok(HtmlTemplate(page).into_response())
}

/// The receipt again, with what went wrong. Anything that isn't for the
/// person to put right goes on as an error.
pub(crate) async fn again(state: &AppState, who: &Person, headers: &HeaderMap, id: i64, typed: Shown, e: AppError) -> AppResult<Response> {
    // What was typed over someone else's change is gone; the page says so
    // and shows the current details.
    let fields = typed.fields.filter(|_| e.code() != Some("receipt-changed"));
    let (status, error) = match &e {
        AppError::BadRequestCode { code, args, .. } => {
            let tr = tr(headers);
            (StatusCode::UNPROCESSABLE_ENTITY, tr.t_code(code, &local_args(args, tr.locale())))
        }
        AppError::ConflictCode { .. } => (StatusCode::CONFLICT, e.localized(&tr(headers))),
        AppError::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, tr(headers).t("files-unavailable")),
        _ => return Err(e),
    };
    let page = render_receipt(state, who, headers, id, Shown { fields, error, ..typed }).await?;
    Ok((status, HtmlTemplate(page)).into_response())
}

/// "Save", or "Save and check", which goes on to the next receipt.
async fn save(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let fields = Fields::from_pairs(&pairs);
    let saved = match fields.input() {
        Ok(input) => service::update(&state, &who, id, input).await,
        Err(e) => Err(e),
    };
    let receipt = match saved {
        Ok(r) => r,
        Err(e) => return again(&state, &who, &headers, id, Shown { fields: Some(fields), ..Default::default() }, e).await,
    };
    if !pairs.iter().any(|(k, v)| k == "action" && v == "check") {
        return Ok(Redirect::to(&format!("/receipts/{id}?done=saved")).into_response());
    }
    if let Err(e) = service::check(&state, &who, id, receipt.revision).await {
        // Saved already: the form shows what is stored.
        return again(&state, &who, &headers, id, Shown::default(), e).await;
    }
    let to = match db::next_in_inbox(&state.pool, &who, id).await? {
        Some(next) => format!("/receipts/{next}?done=next"),
        None => "/?state=checked&done=checked".to_string(),
    };
    Ok(Redirect::to(&to).into_response())
}

#[derive(Debug, Deserialize)]
struct SeenForm {
    revision: i64,
}

async fn set_aside(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<SeenForm>,
) -> AppResult<Response> {
    match service::set_aside(&state, &who, id, f.revision).await {
        Ok(_) => Ok(Redirect::to("/?done=set-aside").into_response()),
        Err(e) => again(&state, &who, &headers, id, Shown::default(), e).await,
    }
}

async fn reopen(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<SeenForm>,
) -> AppResult<Response> {
    match service::reopen(&state, &who, id, f.revision).await {
        Ok(_) => Ok(Redirect::to(&format!("/receipts/{id}?done=reopened")).into_response()),
        Err(e) => again(&state, &who, &headers, id, Shown::default(), e).await,
    }
}

async fn delete(State(state): State<AppState>, who: Person, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    match service::delete(&state, &who, id).await {
        Ok(()) => Ok(Redirect::to("/?done=deleted").into_response()),
        Err(e) => again(&state, &who, &headers, id, Shown::default(), e).await,
    }
}

#[derive(Debug, Deserialize)]
struct PaymentForm {
    #[serde(default)]
    paid_on: String,
    #[serde(default)]
    amount: String,
}

async fn add_payment(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<PaymentForm>,
) -> AppResult<Response> {
    let result = match parse_decimal(&f.amount) {
        Ok(amount_cents) => service::add_payment(&state, &who, id, &NewPayment { paid_on: f.paid_on.trim().into(), amount_cents }).await,
        Err(e) => Err(validation_err(ValidationError { code: e.code, args: e.args })),
    };
    match result {
        Ok(_) => Ok(Redirect::to(&format!("/receipts/{id}?done=saved")).into_response()),
        Err(e) => again(&state, &who, &headers, id, Shown { payment: Some(f), ..Default::default() }, e).await,
    }
}

async fn remove_payment(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path((id, payment)): Path<(i64, i64)>,
) -> AppResult<Response> {
    match service::remove_payment(&state, &who, id, payment).await {
        Ok(_) => Ok(Redirect::to(&format!("/receipts/{id}?done=saved")).into_response()),
        Err(e) => again(&state, &who, &headers, id, Shown::default(), e).await,
    }
}

async fn file(State(state): State<AppState>, Reader(who): Reader, Path(id): Path<i64>) -> AppResult<Response> {
    api::file_response(&state, &who, id).await
}

// ---- Handover (ADR 88) ----

struct MonthRow {
    month: String,
    label: String,
    checked: i64,
    open: i64,
    /// When it was handed over and what is new since; empty: not yet.
    handed_over: String,
    news: String,
    /// The main action: something of this month wasn't handed over yet.
    due: bool,
}

struct HandoverRow {
    id: i64,
    label: String,
    at: String,
    by: String,
    receipts: i64,
    supplements: i64,
}

#[derive(Template)]
#[template(path = "handovers.html")]
struct HandoversTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    months: Vec<MonthRow>,
    undated: i64,
    handovers: Vec<HandoverRow>,
    /// The one just made.
    made: Option<i64>,
    error: String,
}

async fn render_handovers(
    state: &AppState,
    who: &Person,
    headers: &HeaderMap,
    made: Option<i64>,
    error: String,
) -> AppResult<HtmlTemplate<HandoversTemplate>> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let handovers: Vec<HandoverRow> = handover::list(state, who)
        .await?
        .into_iter()
        .map(|h| HandoverRow {
            id: h.id,
            label: month_label(&h.month, tr.locale()),
            at: fmt.datetime(&h.created_at),
            by: h.by,
            receipts: h.receipts,
            supplements: h.supplements,
        })
        .collect();
    let (months, undated) = match who.manages {
        true => (handover::months(state, who).await?, handover::undated(state, who).await?),
        false => (Vec::new(), 0),
    };
    let months = months
        .into_iter()
        .map(|m| {
            let news = m.fresh + m.changed;
            MonthRow {
                label: month_label(&m.month, tr.locale()),
                checked: m.checked,
                open: m.open,
                news: if m.handed_over_at.is_some() && news > 0 { tr.t_var("month-news", "count", news) } else { String::new() },
                handed_over: m.handed_over_at.map(|at| fmt.day(&at)).unwrap_or_default(),
                due: news > 0,
                month: m.month,
            }
        })
        .collect();
    let made = made.filter(|id| handovers.iter().any(|h| h.id == *id));
    let page =
        HandoversTemplate { current: "handovers", manages: who.manages, adviser: who.adviser, months, undated, handovers, made, error, tr };
    Ok(HtmlTemplate(page))
}

#[derive(Debug, Deserialize)]
struct HandoversQuery {
    #[serde(default)]
    made: Option<i64>,
}

async fn handovers(
    State(state): State<AppState>,
    Reader(who): Reader,
    headers: HeaderMap,
    Query(q): Query<HandoversQuery>,
) -> AppResult<Response> {
    Ok(render_handovers(&state, &who, &headers, q.made, String::new()).await?.into_response())
}

async fn create_handover(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Form(f): Form<NewHandover>,
) -> AppResult<Response> {
    match handover::create(&state, &who, &f.month).await {
        Ok(h) => Ok(Redirect::to(&format!("/handovers?made={}", h.id)).into_response()),
        Err(e @ AppError::BadRequestCode { .. }) => {
            let page = render_handovers(&state, &who, &headers, None, e.localized(&tr(&headers))).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response())
        }
        Err(e) => Err(e),
    }
}

async fn zip(State(state): State<AppState>, Reader(who): Reader, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let (status, error) = match api::zip_response(&state, &who, &headers, id).await {
        Err(AppError::Unavailable(_)) => (StatusCode::SERVICE_UNAVAILABLE, tr(&headers).t("zip-files-unavailable")),
        Err(e @ AppError::ConflictCode { .. }) => (StatusCode::CONFLICT, e.localized(&tr(&headers))),
        done => return done,
    };
    Ok((status, render_handovers(&state, &who, &headers, None, error).await?).into_response())
}

// ---- Settings ----

struct CategoryRow {
    id: i64,
    label: String,
    /// The built-in name, when it has one: what an empty field means.
    built_in: String,
    archived: bool,
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    /// The shared page head (ADR 51), rendered by tiny-ui.
    head: String,
    categories: Vec<CategoryRow>,
    /// `None`: tiny-auth doesn't answer, or there is no sign-in.
    groups: Option<Vec<Choice>>,
    error: String,
}

#[derive(Debug, Default, Deserialize)]
struct SettingsQuery {
    #[serde(default)]
    saved: Option<String>,
}

async fn render_settings(state: &AppState, headers: &HeaderMap, saved: bool, error: String) -> AppResult<HtmlTemplate<SettingsTemplate>> {
    let tr = tr(headers);
    let categories = db::categories(&state.pool)
        .await?
        .into_iter()
        .map(|c| CategoryRow {
            id: c.id,
            label: category_label(&tr, &c),
            built_in: c.key.as_deref().map(|k| tr.t_enum("category", k)).unwrap_or_default(),
            archived: c.archived,
        })
        .collect();
    let chosen = Settings::load(&state.pool).await?.number(ADVISER_GROUP, 0);
    let groups = state.auth.list_groups().await.ok().flatten().map(|list| {
        let mut out: Vec<Choice> =
            list.into_iter().map(|g| Choice { value: g.id.to_string(), label: g.name, selected: g.id == chosen }).collect();
        // Deleted in tiny-auth: say so instead of showing "nobody".
        if chosen != 0 && !out.iter().any(|c| c.selected) {
            out.push(Choice { value: chosen.to_string(), label: tr.t_var("adviser-group-gone", "id", chosen), selected: true });
        }
        out
    });
    let sections = [
        tiny_ui::SettingsSection::new(tr.t("settings-categories"), "#categories"),
        tiny_ui::SettingsSection::new(tr.t("settings-adviser"), "#adviser"),
        tiny_ui::SettingsSection::new(tr.t("reading-heading"), "#reading"),
        tiny_ui::SettingsSection::new(tr.t("mail-heading"), "#mailbox"),
    ];
    let head = tiny_ui::settings_head(&tr, &sections, saved, false);
    Ok(HtmlTemplate(SettingsTemplate { tr, current: "settings", manages: true, adviser: false, head, categories, groups, error }))
}

async fn settings(State(state): State<AppState>, who: Person, headers: HeaderMap, Query(q): Query<SettingsQuery>) -> AppResult<Response> {
    who.require_manage()?;
    Ok(render_settings(&state, &headers, q.saved.is_some(), String::new()).await?.into_response())
}

#[derive(Debug, Deserialize)]
struct AdviserForm {
    group: i64,
}

async fn save_adviser(State(state): State<AppState>, who: Person, headers: HeaderMap, Form(f): Form<AdviserForm>) -> AppResult<Response> {
    settings_saved(&state, &headers, service::set_adviser_group(&state, &who, f.group).await).await
}

#[derive(Debug, Deserialize)]
struct CategoryForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    archived: String,
}

async fn settings_saved<T>(state: &AppState, headers: &HeaderMap, result: AppResult<T>) -> AppResult<Response> {
    match result {
        Ok(_) => Ok(Redirect::to("/settings?saved=1").into_response()),
        Err(e @ AppError::BadRequestCode { .. }) => {
            let page = render_settings(state, headers, false, e.localized(&tr(headers))).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, page).into_response())
        }
        Err(e) => Err(e),
    }
}

async fn create_category(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Form(f): Form<CategoryForm>,
) -> AppResult<Response> {
    let result = service::create_category(&state, &who, &CategoryInput { name: f.name, archived: false }).await;
    settings_saved(&state, &headers, result).await
}

async fn update_category(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<CategoryForm>,
) -> AppResult<Response> {
    // Its own built-in name, typed or left as it was, is no new name.
    let key = db::categories(&state.pool).await?.into_iter().find(|c| c.id == id).and_then(|c| c.key);
    let name = match key {
        Some(k) if tr(&headers).t_enum("category", &k) == f.name.trim() => String::new(),
        _ => f.name,
    };
    let result = service::update_category(&state, &who, id, &CategoryInput { name, archived: f.archived == "1" }).await;
    settings_saved(&state, &headers, result).await
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
struct SearchTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(Reader(who): Reader, headers: HeaderMap, Query(q): Query<tiny_ui::search::SearchQuery>) -> AppResult<Response> {
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    Ok(HtmlTemplate(SearchTemplate { tr: tr(&headers), current: "", manages: who.manages, adviser: who.adviser, q: q.q, results })
        .into_response())
}

pub const BOOKS_JS: &str = include_str!("../assets/books.js");

async fn books_js() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], BOOKS_JS).into_response()
}
