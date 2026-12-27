//! Web UI: recurring invoices (plan reminders-recurring.md, R3–R5). The
//! list, the series form, and the links from an invoice page.

use super::*;
use crate::invoices::Fail;

pub(super) struct SeriesRow {
    id: i64,
    name: String,
    customer: String,
    schedule: String,
    next: String,
    paused: bool,
}

#[derive(Template)]
#[template(path = "recurring.html")]
pub(super) struct RecurringListTemplate {
    tr: Tr,
    can_issue: bool,
    rows: Vec<SeriesRow>,
    notice: String,
}

pub(super) struct SeriesInvoiceRow {
    id: i64,
    label: String,
    period: String,
    status_label: String,
}

#[derive(Template)]
#[template(path = "recurring_edit.html")]
pub(super) struct RecurringEditTemplate {
    tr: Tr,
    /// 0 for a new series.
    id: i64,
    from_invoice: i64,
    form_action: String,
    cancel_url: String,
    heading: String,
    name: String,
    interval_options: Vec<SelectOption>,
    timing_options: Vec<SelectOption>,
    start_date: String,
    paused: bool,
    /// Interval and start can't change after the first draft.
    locked: bool,
    lines: Vec<String>,
    customer: String,
    next: String,
    invoices: Vec<SeriesInvoiceRow>,
    error: String,
}

fn period_text(fmt: &Fmt, from: &str, to: &str) -> String {
    format!("{} – {}", fmt.date(from), fmt.date(to))
}

fn schedule_text(tr: &Tr, s: &RecurringInvoice) -> String {
    format!("{} · {}", tr.t_enum("recurring-interval", &s.interval), tr.t_enum("recurring-timing", &s.timing))
}

fn next_text(tr: &Tr, fmt: &Fmt, s: &RecurringInvoice) -> String {
    tr.t_code(
        "recurring-next",
        &[("period".into(), period_text(fmt, &s.next_from, &s.next_to)), ("date".into(), fmt.date(&s.next_draft_on))],
    )
}

async fn customer_of(state: &AppState, t: &InvoiceDraft) -> String {
    let mut names = Vec::new();
    if let Some(id) = t.crm_company_id {
        if let Some(n) = state.crm.company_names(&[id]).await.remove(&id) {
            names.push(n);
        }
    }
    if let Some(id) = t.crm_contact_id {
        if let Some(n) = state.crm.contact_names(&[id]).await.remove(&id) {
            names.push(n);
        }
    }
    names.join(" · ")
}

#[derive(Deserialize, Default)]
pub(super) struct ListQuery {
    #[serde(default)]
    drafted: Option<usize>,
    #[serde(default)]
    notice: String,
}

pub(super) async fn recurring_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    let fmt = Fmt::from_headers(&headers);
    let mut rows = Vec::new();
    for s in crate::recurring::list(&state.pool).await? {
        rows.push(SeriesRow {
            id: s.id,
            customer: customer_of(&state, &s.template).await,
            schedule: schedule_text(&tr, &s),
            next: next_text(&tr, &fmt, &s),
            paused: s.paused,
            name: s.name,
        });
    }
    let notice = match (q.drafted, q.notice.as_str()) {
        (Some(n), _) => tr.t_var("recurring-drafted", "count", n),
        (_, "deleted") => tr.t("recurring-notice-deleted"),
        (_, "saved") => tr.t("recurring-notice-saved"),
        _ => String::new(),
    };
    Ok(HtmlTemplate(RecurringListTemplate { can_issue: crate::can_issue(&caller), rows, notice, tr }).into_response())
}

/// "Draft due invoices now": the same run as the daily job.
pub(super) async fn recurring_run_web(State(state): State<AppState>, caller: crate::CallerExt) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let run = crate::recurring::run_due(&state, crate::clock::today()).await?;
    Ok(Redirect::to(&format!("/recurring?drafted={}", run.drafted.len())).into_response())
}

#[derive(Deserialize, Default)]
pub(super) struct NewQuery {
    #[serde(default)]
    from_invoice: i64,
}

#[allow(clippy::too_many_arguments, reason = "the form's fields and its page context")]
async fn form_page(
    state: &AppState,
    headers: &HeaderMap,
    series: Option<&RecurringInvoice>,
    from_invoice: i64,
    name: String,
    interval: &str,
    timing: &str,
    start_date: String,
    paused: bool,
    error: String,
) -> AppResult<Response> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let template = match series {
        Some(s) => s.template.clone(),
        None => {
            let invoice = db::get_invoice(&state.pool, from_invoice).await?;
            crate::invoices::draft_of(&invoice, &db::invoice_lines(&state.pool, invoice.id).await?)
        }
    };
    let lines = template
        .lines
        .iter()
        .map(|l| {
            format!("{} × {} – {}", format_quantity(l.quantity_milli, &fmt), l.text, fmt.money(l.unit_price_cents, &template.currency))
        })
        .collect();
    let mut invoices = Vec::new();
    if let Some(s) = series {
        for i in crate::recurring::invoices_of(&state.pool, s.id).await? {
            invoices.push(SeriesInvoiceRow {
                id: i.id,
                label: i.number.clone().unwrap_or_else(|| tr.t("recurring-draft-label")),
                period: match (&i.service_from, &i.service_to) {
                    (Some(a), Some(b)) => period_text(&fmt, a, b),
                    _ => String::new(),
                },
                status_label: tr.t_enum("status", &i.status),
            });
        }
    }
    let page = RecurringEditTemplate {
        id: series.map(|s| s.id).unwrap_or(0),
        from_invoice,
        form_action: match series {
            Some(s) => format!("/recurring/{}", s.id),
            None => "/recurring/new".into(),
        },
        cancel_url: match series {
            Some(_) => "/recurring".into(),
            None => format!("/invoices/{from_invoice}"),
        },
        heading: match series {
            Some(s) => s.name.clone(),
            None => tr.t("recurring-new-heading"),
        },
        name,
        interval_options: opts_enum(&RECURRING_INTERVALS, interval, &tr, "recurring-interval"),
        timing_options: opts_enum(&RECURRING_TIMINGS, timing, &tr, "recurring-timing"),
        start_date,
        paused,
        locked: series.is_some_and(|s| s.drafted > 0),
        lines,
        customer: customer_of(state, &template).await,
        next: series.map(|s| next_text(&tr, &fmt, s)).unwrap_or_default(),
        invoices,
        error,
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

pub(super) async fn new_recurring_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<NewQuery>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let start = crate::recurring::default_start(crate::clock::today()).to_string();
    form_page(&state, &headers, None, q.from_invoice, String::new(), "month", "advance", start, false, String::new()).await
}

#[derive(Deserialize)]
pub(super) struct SeriesForm {
    #[serde(default)]
    from_invoice: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    interval: String,
    #[serde(default)]
    timing: String,
    #[serde(default)]
    start_date: String,
    #[serde(default)]
    paused: Option<String>,
}

fn invalid(f: Fail, tr: &Tr) -> Result<String, AppError> {
    page_error(f, tr)
}

pub(super) async fn create_recurring_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(f): Form<SeriesForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let input = CreateRecurring {
        from_invoice_id: f.from_invoice,
        name: f.name.clone(),
        interval: f.interval.clone(),
        timing: f.timing.clone(),
        start_date: Some(f.start_date.clone()),
    };
    match crate::recurring::create(&state, &input, &by).await {
        Ok(s) => Ok(Redirect::to(&format!("/recurring/{}", s.id)).into_response()),
        Err(e) => {
            let msg = invalid(e, &tr(&headers))?;
            form_page(&state, &headers, None, f.from_invoice, f.name, &f.interval, &f.timing, f.start_date, false, msg).await
        }
    }
}

pub(super) async fn edit_recurring_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let s = crate::recurring::get(&state.pool, id).await?;
    form_page(&state, &headers, Some(&s), 0, s.name.clone(), &s.interval, &s.timing, s.start_date.clone(), s.paused, String::new()).await
}

pub(super) async fn save_recurring_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(f): Form<SeriesForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let current = crate::recurring::get(&state.pool, id).await?;
    // A locked schedule isn't in the form; keep what is stored.
    let (interval, start_date) = if current.drafted > 0 {
        (current.interval.clone(), current.start_date.clone())
    } else {
        (f.interval.clone(), f.start_date.clone())
    };
    let input = UpdateRecurring { name: f.name.clone(), interval, timing: f.timing.clone(), start_date, paused: f.paused.is_some() };
    match crate::recurring::update(&state, id, &input, &by).await {
        Ok(_) => Ok(Redirect::to("/recurring?notice=saved").into_response()),
        Err(e) => {
            let msg = invalid(e, &tr(&headers))?;
            form_page(&state, &headers, Some(&current), 0, f.name, &input.interval, &f.timing, input.start_date.clone(), input.paused, msg)
                .await
        }
    }
}

pub(super) async fn delete_recurring_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::recurring::delete(&state, id, &by).await?;
    Ok(redirect_response(&headers, "/recurring?notice=deleted"))
}

/// "Use this invoice for the series" on an invoice page (R5).
pub(super) async fn take_template_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path((id, invoice_id)): Path<(i64, i64)>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::recurring::take_template(&state, id, invoice_id, &by).await.map_err(AppError::from)?;
    Ok(Redirect::to(&format!("/invoices/{invoice_id}?notice=template_taken")).into_response())
}
