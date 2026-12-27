//! Web UI: quotes (plan quotes.md, ADR 64). The list, and a page per
//! quote: a draft is edited there with the same line editor as an
//! invoice (`lines.rs`), a finalised quote shows what was offered, its
//! versions and the PDF.

use super::*;

/// The list's views, first the default: everything but old versions.
const VIEWS: &[&str] = &["current", "draft", "open", "expired", "accepted", "declined", "replaced"];

pub(super) struct QuoteRow {
    pub(super) id: i64,
    pub(super) number: String,
    pub(super) title: String,
    pub(super) customer: String,
    pub(super) amount: String,
    pub(super) tag: &'static str,
    pub(super) status_label: String,
    pub(super) valid_until: String,
}

pub(super) struct ViewTab {
    pub(super) href: String,
    pub(super) label: String,
    pub(super) active: bool,
}

#[derive(Template)]
#[template(path = "quotes.html")]
pub(super) struct QuotesTemplate {
    pub(super) tr: Tr,
    pub(super) can_manage: bool,
    pub(super) tabs: Vec<ViewTab>,
    pub(super) quotes: Vec<QuoteRow>,
    /// The org has no quote at all, as opposed to none in this view.
    pub(super) none_yet: bool,
    /// What is open and not expired, per currency (never added up
    /// across currencies, ADR 15).
    pub(super) open_sums: Vec<String>,
}

#[derive(Template)]
#[template(path = "quote_new.html")]
pub(super) struct QuoteNewTemplate {
    pub(super) tr: Tr,
    pub(super) company_options: Vec<SelectOption>,
    pub(super) contact_options: Vec<SelectOption>,
    pub(super) title: String,
    pub(super) currency: String,
    /// The deal it is for, as an id; empty for none.
    pub(super) deal_id: String,
    pub(super) crm_down: bool,
    pub(super) error: String,
}

/// The draft editor's fields, as text.
#[derive(Clone, Default)]
pub(super) struct QuoteForm {
    pub(super) company_id: String,
    pub(super) contact_id: String,
    pub(super) title: String,
    pub(super) currency: String,
    pub(super) tax_case: String,
    pub(super) valid_until: String,
    pub(super) text_before: String,
    pub(super) text_after: String,
    pub(super) rows: Vec<RowForm>,
}

/// The answer form, as typed.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct AnswerForm {
    pub(super) answer: String,
    pub(super) answered_on: String,
    pub(super) note: String,
    pub(super) accept_expired: Option<String>,
    pub(super) update_deal: Option<String>,
}

pub(super) struct InvoiceLink {
    pub(super) id: i64,
    pub(super) number: String,
    pub(super) status: String,
    pub(super) status_label: String,
}

/// What was typed and what to say when a page is shown again.
#[derive(Default)]
struct Shown {
    form: Option<QuoteForm>,
    answer: Option<AnswerForm>,
    send_to: Option<String>,
    error: String,
    notice: String,
    warning: String,
}

impl Shown {
    fn error(error: String) -> Self {
        Shown { error, ..Default::default() }
    }
}

pub(super) struct VersionView {
    pub(super) id: i64,
    pub(super) number: String,
    pub(super) tag: &'static str,
    pub(super) status_label: String,
    pub(super) date: String,
    pub(super) amount: String,
    pub(super) current: bool,
}

#[derive(Template)]
#[template(path = "quote.html")]
pub(super) struct QuotePageTemplate {
    pub(super) tr: Tr,
    pub(super) id: i64,
    pub(super) heading: String,
    pub(super) title: String,
    pub(super) tag: &'static str,
    pub(super) status_label: String,
    pub(super) recipient: String,
    pub(super) finalised_on: String,
    pub(super) valid_until: String,
    /// Draft and allowed to edit: the form, else the read-only view.
    pub(super) editing: bool,
    pub(super) is_draft: bool,
    /// An open or declined quote that has no newer version yet.
    pub(super) can_version: bool,
    /// The newer version, 0 for none, and whether it is still a draft.
    pub(super) next_id: i64,
    pub(super) next_number: String,
    pub(super) next_is_draft: bool,
    /// For a draft that is a new version: the number it will replace.
    pub(super) replaces: String,
    /// The version this draft replaces was accepted meanwhile, so
    /// finalising would be refused.
    pub(super) replaces_blocked: bool,
    pub(super) text_before: String,
    pub(super) text_after: String,
    pub(super) lines: Vec<LineView>,
    pub(super) groups: Vec<GroupView>,
    pub(super) net: String,
    pub(super) gross: String,
    pub(super) seller_lines: Vec<String>,
    pub(super) buyer_lines: Vec<String>,
    pub(super) versions: Vec<VersionView>,
    /// The deal it belongs to: its title and page in tiny-crm.
    pub(super) has_deal: bool,
    pub(super) deal_title: String,
    pub(super) deal_url: String,
    /// The project made from it, and the button for one.
    pub(super) has_project: bool,
    pub(super) project_name: String,
    pub(super) project_url: String,
    pub(super) can_project: bool,
    pub(super) budget: String,
    /// Before making the invoice: its project's hours are billed too, or
    /// tiny-time can't say.
    pub(super) billed_twice: String,
    pub(super) warning: String,
    /// Sending by email.
    pub(super) can_send: bool,
    pub(super) has_mailbox: bool,
    pub(super) send_to: String,
    pub(super) sends: Vec<SendView>,
    /// The customer's answer: the form while the quote is open, then
    /// what was recorded.
    pub(super) can_answer: bool,
    pub(super) expired: bool,
    pub(super) answer: AnswerForm,
    /// "Accepted on …, recorded by …"; empty without an answer.
    pub(super) answer_line: String,
    pub(super) answer_note: String,
    pub(super) can_undo: bool,
    /// The invoices made from it.
    pub(super) accepted: bool,
    pub(super) can_invoice: bool,
    pub(super) invoices: Vec<InvoiceLink>,
    pub(super) form: QuoteForm,
    pub(super) valid_help: String,
    pub(super) company_options: Vec<SelectOption>,
    pub(super) contact_options: Vec<SelectOption>,
    pub(super) tax_case_options: Vec<SelectOption>,
    pub(super) tax_case_label: String,
    pub(super) tax_case_note: String,
    pub(super) case_fixes_tax: bool,
    pub(super) service_options: Vec<SelectOption>,
    pub(super) crm_down: bool,
    pub(super) error: String,
    pub(super) notice: String,
}

/// A status' word and lamp (`.tag.is-…` in suite.css).
fn status_view(status: &str, expired: bool, tr: &Tr) -> (&'static str, String) {
    let status = if expired { "expired" } else { status };
    let tag = match status {
        "open" => "open",
        "expired" => "warning",
        "accepted" => "success",
        "declined" => "closed",
        "replaced" => "archived",
        _ => "draft",
    };
    (tag, tr.t_enum("quote-status", status))
}

fn recipient_name(v: &QuoteView) -> String {
    [&v.company_name, &v.contact_name].into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ")
}

// ---- List ----

#[derive(Deserialize, Default)]
pub(super) struct QuotesQuery {
    #[serde(default)]
    view: String,
}

pub(super) async fn quotes_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<QuotesQuery>,
) -> AppResult<Response> {
    let (fmt, tr) = (Fmt::from_headers(&headers), tr(&headers));
    let view = VIEWS.iter().copied().find(|v| *v == q.view).unwrap_or("current");
    let all = crate::quotes::list(&state, None, None).await?;
    let mut sums: std::collections::BTreeMap<String, i64> = Default::default();
    for v in all.iter().filter(|v| v.quote.status == "open" && !v.expired) {
        *sums.entry(v.quote.currency.clone()).or_default() += v.quote.amount_cents;
    }
    let shown = |v: &&QuoteView| match view {
        "current" => v.quote.status != "replaced",
        "expired" => v.expired,
        "open" => v.quote.status == "open" && !v.expired,
        other => v.quote.status == other,
    };
    let quotes = all
        .iter()
        .filter(shown)
        .map(|v| {
            let (tag, status_label) = status_view(&v.quote.status, v.expired, &tr);
            QuoteRow {
                id: v.quote.id,
                number: v.display_number.clone(),
                title: v.quote.title.clone(),
                customer: recipient_name(v),
                amount: fmt.money(v.quote.amount_cents, &v.quote.currency),
                tag,
                status_label,
                valid_until: v.quote.valid_until.as_deref().map(|d| fmt.date(d)).unwrap_or_default(),
            }
        })
        .collect();
    let tabs = VIEWS
        .iter()
        .map(|v| ViewTab {
            href: if *v == "current" { "/quotes".into() } else { format!("/quotes?view={v}") },
            label: tr.t_enum("quotes-view", v),
            active: *v == view,
        })
        .collect();
    Ok(HtmlTemplate(QuotesTemplate {
        can_manage: crate::can_manage_quotes(&caller),
        tabs,
        quotes,
        none_yet: all.is_empty(),
        open_sums: sums.iter().map(|(currency, cents)| fmt.money(*cents, currency)).collect(),
        tr,
    })
    .into_response())
}

// ---- New ----

/// `?title=` from the command bar, `?deal_id=` from a deal in tiny-crm.
#[derive(Deserialize, Default)]
pub(super) struct NewQuoteQuery {
    #[serde(default)]
    title: String,
    #[serde(default)]
    deal_id: Option<i64>,
}

async fn render_new(state: &AppState, tr: Tr, input: CreateQuote, error: String) -> Response {
    let text = |id: Option<i64>| id.map(|i| i.to_string()).unwrap_or_default();
    let (company_options, contact_options, crm_down) =
        recipient_options(state, &text(input.crm_company_id), &text(input.crm_contact_id), &tr).await;
    HtmlTemplate(QuoteNewTemplate {
        tr,
        company_options,
        contact_options,
        title: input.title,
        currency: input.currency.unwrap_or_else(tiny_core::org::default_currency),
        deal_id: text(input.crm_deal_id),
        crm_down,
        error,
    })
    .into_response()
}

pub(super) async fn new_quote_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<NewQuoteQuery>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let mut input = CreateQuote { title: q.title.trim().to_string(), crm_deal_id: q.deal_id, ..Default::default() };
    // A deal brings its title, currency, contact and the contact's company.
    if let Some(deal) = match q.deal_id {
        Some(id) => state.crm.deal(id).await,
        None => None,
    } {
        input.title = deal.title;
        input.currency = Some(deal.currency);
        input.crm_contact_id = deal.contact_id;
        if let Some(contact) = deal.contact_id {
            let found = state.crm.contacts_by_ids(&[contact]).await.unwrap_or_default();
            input.crm_company_id = found.into_iter().find(|c| c.id == contact).and_then(|c| c.company_id);
        }
    }
    Ok(render_new(&state, tr(&headers), input, String::new()).await)
}

pub(super) async fn create_quote_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(raw): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let tr = tr(&headers);
    let get = |name: &str| field(&raw, name).trim().to_string();
    let (company, contact, title, currency) = (get("crm_company_id"), get("crm_contact_id"), get("title"), get("currency").to_uppercase());
    let input = CreateQuote {
        crm_company_id: company.parse().ok(),
        crm_contact_id: contact.parse().ok(),
        title,
        currency: Some(currency),
        crm_deal_id: get("crm_deal_id").parse().ok(),
    };
    match crate::quotes::create(&state, &input, &by).await {
        Ok(q) => Ok(Redirect::to(&format!("/quotes/{}", q.id)).into_response()),
        Err(e) => {
            let error = page_error(e, &tr)?;
            Ok(render_new(&state, tr, input, error).await)
        }
    }
}

// ---- The quote page ----

fn priced(lines: &[QuoteLine]) -> Vec<PricedLine> {
    lines.iter().map(PricedLine::from).collect()
}

fn quote_form(quote: &Quote, lines: &[QuoteLine], blanks: usize, fmt: &Fmt, tr: &Tr) -> QuoteForm {
    QuoteForm {
        company_id: quote.crm_company_id.map(|i| i.to_string()).unwrap_or_default(),
        contact_id: quote.crm_contact_id.map(|i| i.to_string()).unwrap_or_default(),
        title: quote.title.clone(),
        currency: quote.currency.clone(),
        tax_case: quote.tax_case.clone(),
        valid_until: quote.valid_until.clone().unwrap_or_default(),
        text_before: quote.text_before.clone(),
        text_after: quote.text_after.clone(),
        rows: with_blank_rows(rows_of(&priced(lines), &quote.currency, fmt), blanks, tr),
    }
}

fn read_quote_form(raw: &[(String, String)], tr: &Tr) -> QuoteForm {
    let get = |name: &str| field(raw, name).trim().to_string();
    QuoteForm {
        company_id: get("crm_company_id"),
        contact_id: get("crm_contact_id"),
        title: get("title"),
        currency: get("currency").to_uppercase(),
        tax_case: get("tax_case"),
        valid_until: get("valid_until"),
        text_before: get("text_before"),
        text_after: get("text_after"),
        rows: read_rows(raw, tr),
    }
}

/// The draft the form describes, or the first problem (localized).
fn draft_from_quote_form(form: &QuoteForm, tr: &Tr) -> Result<QuoteDraft, String> {
    let code = |e: ValidationError| tr.t_code(e.code, &e.args);
    let draft = QuoteDraft {
        crm_company_id: opt_id(&form.company_id).map_err(code)?,
        crm_contact_id: opt_id(&form.contact_id).map_err(code)?,
        title: form.title.clone(),
        currency: form.currency.clone(),
        tax_case: form.tax_case.clone(),
        valid_until: opt_date(&form.valid_until),
        text_before: form.text_before.clone(),
        text_after: form.text_after.clone(),
        lines: line_inputs(&form.rows, tr)?,
    };
    draft.validate().map_err(code)?;
    Ok(draft)
}

async fn render_quote(
    state: &AppState,
    caller: &crate::CallerExt,
    headers: &HeaderMap,
    quote: Quote,
    Shown { form, answer, send_to, error, notice, warning }: Shown,
) -> AppResult<Response> {
    let (fmt, tr) = (Fmt::from_headers(headers), tr(headers));
    let can_manage = crate::can_manage_quotes(caller);
    let QuoteDetail { quote: view, lines, groups: _, versions, sends, invoices, deal_updated: _ } =
        crate::quotes::detail(state, quote).await?;
    let q = &view.quote;
    let is_draft = q.status == "draft";
    let editing = is_draft && can_manage;
    let form = match form {
        Some(f) => f,
        None if editing => quote_form(q, &lines, BLANK_ROWS, &fmt, &tr),
        None => QuoteForm::default(),
    };
    let (company_options, contact_options, crm_down) =
        if editing { recipient_options(state, &form.company_id, &form.contact_id, &tr).await } else { (Vec::new(), Vec::new(), false) };
    let service_options = if editing { service_options(state, &form.rows, &tr).await? } else { Vec::new() };
    let days = db::quote_defaults(&state.pool).await?.valid_days();
    let tax_case = if editing { form.tax_case.clone() } else { q.tax_case.clone() };
    let priced = priced(&lines);
    let t = line_totals(&priced);
    let snapshot = crate::quotes::snapshot(q);
    let next = versions.iter().find(|v| v.version == q.version + 1);
    let today = crate::clock::today().to_string();
    let live_invoice = invoices.iter().any(|i| i.status != "cancelled");
    let answer_line = match &q.answered_on {
        Some(day) => tr.t_code(
            if q.answered_by.is_empty() { "quote-answer-line" } else { "quote-answer-line-by" },
            &[
                ("answer".to_string(), tr.t_enum("quote-answer", if q.status == "accepted" { "accepted" } else { "declined" })),
                ("date".to_string(), fmt.date(day)),
                ("by".to_string(), q.answered_by.clone()),
            ],
        ),
        None => String::new(),
    };
    let token = tiny_core::web::session_token(headers);
    let app_url = |id: &str| tiny_core::config::visible_apps().into_iter().find(|a| a.id == id).map(|a| a.public_url);
    let deal_url = q.crm_deal_id.zip(app_url("crm")).map(|(id, url)| format!("{url}/deals/{id}/edit"));
    let deal_title = match q.crm_deal_id {
        Some(id) if state.crm.is_available().await => state.crm.deal(id).await.map(|d| d.title),
        _ => None,
    };
    let project_url = q.project_id.zip(app_url("projects")).map(|(id, url)| format!("{url}/projects/{id}"));
    let project_name = match q.project_id {
        Some(id) => crate::quote_links::project_name(token, id).await.unwrap_or_else(|| format!("#{id}")),
        None => String::new(),
    };
    let can_invoice = !live_invoice && q.validate_invoice().is_ok() && crate::can_issue(caller);
    let billed_twice = match q.project_id {
        // Without tiny-time there is no billing run to clash with.
        Some(id) if can_invoice && tiny_core::features::on("time") => match crate::quote_links::billable_minutes(id).await {
            Some(0) => String::new(),
            Some(minutes) => tr.t_var("quote-billed-twice", "hours", hours(minutes, &fmt)),
            None => tr.t("quote-billed-twice-unknown"),
        },
        _ => String::new(),
    };
    let (tag, status_label) = status_view(&q.status, view.expired, &tr);
    let page = QuotePageTemplate {
        id: q.id,
        heading: tr.t_var("quote-heading", "number", view.display_number.as_str()),
        title: q.title.clone(),
        tag,
        status_label,
        recipient: recipient_name(&view),
        finalised_on: q.finalised_on.as_deref().map(|d| fmt.date(d)).unwrap_or_default(),
        valid_until: q.valid_until.as_deref().map(|d| fmt.date(d)).unwrap_or_default(),
        editing,
        is_draft,
        can_version: can_manage && next.is_none() && q.validate_new_version().is_ok(),
        next_id: next.map(|v| v.id).unwrap_or(0),
        next_number: next.map(|v| v.display_number.clone()).unwrap_or_default(),
        next_is_draft: next.is_some_and(|v| v.status == "draft"),
        replaces: versions.iter().find(|v| is_draft && Some(v.id) == q.replaces_id).map(|v| v.display_number.clone()).unwrap_or_default(),
        replaces_blocked: is_draft
            && versions.iter().any(|v| Some(v.id) == q.replaces_id && !matches!(v.status.as_str(), "open" | "declined")),
        text_before: q.text_before.clone(),
        text_after: q.text_after.clone(),
        lines: line_views(&priced, &q.currency, &fmt, &tr),
        groups: group_views(&t, &q.currency, &fmt, &tr),
        net: fmt.money(t.net_cents, &q.currency),
        gross: fmt.money(t.gross_cents, &q.currency),
        seller_lines: snapshot.as_ref().and_then(|s| s.seller.as_ref()).map(|s| seller_lines(s, &tr)).unwrap_or_default(),
        buyer_lines: snapshot.as_ref().and_then(|s| s.buyer.as_ref()).map(|b| buyer_lines(b, &tr)).unwrap_or_default(),
        versions: if versions.len() < 2 {
            Vec::new()
        } else {
            versions
                .iter()
                .map(|v| {
                    // The page's own quote knows if it expired; an older
                    // open version can too, while the next is a draft.
                    let expired = v.status == "open" && v.valid_until.as_deref().is_some_and(|d| d < today.as_str());
                    let (tag, status_label) = status_view(&v.status, expired, &tr);
                    VersionView {
                        id: v.id,
                        number: v.display_number.clone(),
                        tag,
                        status_label,
                        date: v.finalised_on.as_deref().map(|d| fmt.date(d)).unwrap_or_default(),
                        amount: fmt.money(v.amount_cents, &q.currency),
                        current: v.id == q.id,
                    }
                })
                .collect()
        },
        has_deal: q.crm_deal_id.is_some() && tiny_core::features::on("crm.deals"),
        deal_title: deal_title.or(q.crm_deal_id.map(|id| format!("#{id}"))).unwrap_or_default(),
        deal_url: deal_url.unwrap_or_default(),
        has_project: q.project_id.is_some(),
        project_name,
        project_url: project_url.unwrap_or_default(),
        can_project: can_manage && q.project_id.is_none() && q.validate_project().is_ok() && app_url("projects").is_some(),
        budget: hour_budget(&lines).map(|m| tr.t_var("quote-project-budget", "hours", hours(m, &fmt))).unwrap_or_default(),
        billed_twice,
        warning,
        can_send: can_manage && q.validate_send(&today).is_ok(),
        has_mailbox: db::get_seller(&state.pool).await?.send_mailbox_id.is_some(),
        send_to: send_to.unwrap_or_else(|| snapshot.as_ref().map(crate::quotes::default_recipient).unwrap_or_default()),
        sends: sends
            .into_iter()
            .map(|s| SendView {
                when: fmt.datetime(&s.sent_at),
                detail: if s.ok { tr.t("invoice-sent-pdf") } else { s.error },
                to: s.to_email,
                ok: s.ok,
            })
            .collect(),
        can_answer: can_manage && q.status == "open",
        expired: view.expired,
        answer: answer.unwrap_or_else(|| AnswerForm { answered_on: today.clone(), update_deal: Some("1".into()), ..Default::default() }),
        answer_line,
        answer_note: q.answer_note.clone(),
        can_undo: can_manage && !live_invoice && q.validate_undo_answer().is_ok(),
        accepted: q.status == "accepted",
        can_invoice,
        invoices: invoices
            .into_iter()
            .map(|i| InvoiceLink {
                id: i.id,
                number: i.number.unwrap_or_else(|| format!("#{}", i.id)),
                status_label: tr.t_enum("status", &i.status),
                status: i.status,
            })
            .collect(),
        valid_help: tr.t_var("quote-valid-until-help", "days", days),
        tax_case_options: opts_enum(TAX_CASES, &form.tax_case, &tr, "tax-case"),
        tax_case_label: tr.t_enum("tax-case", &tax_case),
        tax_case_note: tr.t_enum("tax-case-note", &tax_case),
        case_fixes_tax: tax_case != "standard",
        form,
        company_options,
        contact_options,
        service_options,
        crm_down,
        error,
        notice,
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

pub(super) async fn quote_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(q): Query<PageQuery>,
) -> AppResult<Response> {
    let quote = crate::quotes::get(&state.pool, id).await?;
    let tr = tr(&headers);
    let mut notice = match q.notice.as_str() {
        "saved" | "finalised" | "version" | "mailed" | "accepted" | "declined" | "undone" | "project" => {
            tr.t(&format!("quote-notice-{}", q.notice))
        }
        _ => String::new(),
    };
    if q.deal == "moved" && !notice.is_empty() {
        let stage = tr.t(if quote.status == "accepted" { "quote-deal-won" } else { "quote-deal-proposal" });
        notice = format!("{notice} {stage}");
    }
    let warning = if q.deal == "failed" { tr.t("quote-deal-failed") } else { String::new() };
    render_quote(&state, &caller, &headers, quote, Shown { notice, warning, ..Default::default() }).await
}

/// The editor's buttons: save, more lines, or save and finalise.
pub(super) async fn save_quote_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(raw): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let (fmt, tr) = (Fmt::from_headers(&headers), tr(&headers));
    let quote = crate::quotes::get(&state.pool, id).await?;
    if quote.status != "draft" {
        // Finalised in another tab: say so instead of dropping the edits
        // silently.
        let error = quote.validate_edit().map_err(|e| tr.t_code(e.code, &e.args)).err().unwrap_or_default();
        return render_quote(&state, &caller, &headers, quote, Shown::error(error)).await;
    }
    let mut form = read_quote_form(&raw, &tr);
    let company = form.company_id.parse().ok();
    let currency = form.currency.clone();
    let priced = price_from_rates(&state, company, &currency, None, &mut form.rows, &fmt, &tr).await?;
    let saved = match priced.and_then(|()| draft_from_quote_form(&form, &tr)) {
        Ok(draft) => match crate::quotes::save(&state, id, &draft).await {
            Ok(q) => Ok(q),
            Err(e) => Err(page_error(e, &tr)?),
        },
        Err(msg) => Err(msg),
    };
    let saved = match saved {
        Ok(q) => q,
        Err(msg) => {
            form.rows = with_blank_rows(form.rows, BLANK_ROWS, &tr);
            return render_quote(&state, &caller, &headers, quote, Shown { form: Some(form), ..Shown::error(msg) }).await;
        }
    };
    match field(&raw, "intent") {
        "more" => {
            let lines = crate::quotes::lines(&state.pool, id).await?;
            let form = quote_form(&saved, &lines, MORE_ROWS + BLANK_ROWS, &fmt, &tr);
            render_quote(&state, &caller, &headers, saved, Shown { form: Some(form), ..Default::default() }).await
        }
        "finalise" => match crate::quotes::finalise(&state, id, &by).await {
            Ok(_) => Ok(Redirect::to(&format!("/quotes/{id}?notice=finalised")).into_response()),
            Err(e) => {
                let msg = page_error(e, &tr)?;
                render_quote(&state, &caller, &headers, saved, Shown::error(msg)).await
            }
        },
        _ => Ok(Redirect::to(&format!("/quotes/{id}?notice=saved")).into_response()),
    }
}

pub(super) async fn new_version_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    match crate::quotes::new_version(&state, id, &by).await {
        Ok(next) => Ok(Redirect::to(&format!("/quotes/{}?notice=version", next.id)).into_response()),
        Err(e) => {
            let msg = page_error(e, &tr(&headers))?;
            let quote = crate::quotes::get(&state.pool, id).await?;
            render_quote(&state, &caller, &headers, quote, Shown::error(msg)).await
        }
    }
}

pub(super) async fn delete_quote_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    if let Err(e) = crate::quotes::delete(&state, id, &by).await {
        return Err(AppError::bad_request(page_error(e, &tr(&headers))?));
    }
    Ok(redirect_response(&headers, "/quotes"))
}

#[derive(Deserialize)]
pub(super) struct SendQuoteForm {
    #[serde(default)]
    to: String,
    #[serde(default)]
    update_deal: Option<String>,
}

/// Move the deal on if the box was ticked; what to add to the redirect.
async fn deal_param(state: &AppState, headers: &HeaderMap, id: i64, ticked: bool, by: &str) -> AppResult<&'static str> {
    if !ticked {
        return Ok("");
    }
    let quote = crate::quotes::get(&state.pool, id).await?;
    Ok(match crate::quote_links::follow_deal(state, tiny_core::web::session_token(headers), &quote, by).await {
        Some(true) => "&deal=moved",
        Some(false) => "&deal=failed",
        None => "",
    })
}

pub(super) async fn send_quote_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<SendQuoteForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    match crate::quotes::send(&state, id, &SendQuote { to: Some(input.to.clone()), update_deal: false }, &by).await {
        Ok(_) => {
            let deal = deal_param(&state, &headers, id, input.update_deal.is_some(), &by).await?;
            Ok(Redirect::to(&format!("/quotes/{id}?notice=mailed{deal}")).into_response())
        }
        Err(e) => {
            let msg = page_error(e, &tr(&headers))?;
            let quote = crate::quotes::get(&state.pool, id).await?;
            render_quote(&state, &caller, &headers, quote, Shown { send_to: Some(input.to), ..Shown::error(msg) }).await
        }
    }
}

/// The form starts with a switched-off button, so that Enter in a field
/// doesn't accept the quote.
pub(super) async fn answer_quote_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<AnswerForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let input = AnswerQuote {
        answer: form.answer.clone(),
        answered_on: opt_date(&form.answered_on),
        note: form.note.clone(),
        accept_expired: form.accept_expired.is_some(),
        update_deal: form.update_deal.is_some(),
    };
    match crate::quotes::answer(&state, id, &input, &by).await {
        Ok(q) => {
            // A declined quote leaves the deal as it is (Q10).
            let deal = deal_param(&state, &headers, id, input.update_deal, &by).await?;
            Ok(Redirect::to(&format!("/quotes/{id}?notice={}{deal}", q.status)).into_response())
        }
        Err(e) => {
            let msg = page_error(e, &tr(&headers))?;
            let quote = crate::quotes::get(&state.pool, id).await?;
            render_quote(&state, &caller, &headers, quote, Shown { answer: Some(form), ..Shown::error(msg) }).await
        }
    }
}

pub(super) async fn undo_quote_answer_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    match crate::quotes::undo_answer(&state, id, &by).await {
        Ok(_) => Ok(Redirect::to(&format!("/quotes/{id}?notice=undone")).into_response()),
        Err(e) => {
            let msg = page_error(e, &tr(&headers))?;
            let quote = crate::quotes::get(&state.pool, id).await?;
            render_quote(&state, &caller, &headers, quote, Shown::error(msg)).await
        }
    }
}

/// Creates the project in tiny-projects and shows it on the quote.
pub(super) async fn project_quote_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let tr = tr(&headers);
    let number = crate::quotes::get(&state.pool, id).await?.display_number();
    let description = tr.t_var("quote-heading", "number", number);
    match crate::quote_links::create_project(&state, tiny_core::web::session_token(&headers), id, &description, &by).await {
        Ok(_) => Ok(Redirect::to(&format!("/quotes/{id}?notice=project")).into_response()),
        Err(e) => {
            let msg = page_error(e, &tr)?;
            let quote = crate::quotes::get(&state.pool, id).await?;
            render_quote(&state, &caller, &headers, quote, Shown::error(msg)).await
        }
    }
}

/// Makes the invoice draft and opens it.
pub(super) async fn invoice_quote_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    match crate::quotes::invoice(&state, id, &by).await {
        Ok(invoice) => Ok(Redirect::to(&format!("/invoices/{}?notice=from-quote", invoice.id)).into_response()),
        Err(e) => {
            let msg = page_error(e, &tr(&headers))?;
            let quote = crate::quotes::get(&state.pool, id).await?;
            render_quote(&state, &caller, &headers, quote, Shown::error(msg)).await
        }
    }
}

pub(super) async fn quote_pdf_web(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Response> {
    crate::quotes::pdf_response(&state, id).await
}
