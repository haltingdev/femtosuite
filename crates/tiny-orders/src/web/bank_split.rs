//! Web UI: one bank transaction for several invoices (plan
//! bank-matching.md, M4). Also the way to record more than is open.

use tiny_core::money::{format_decimal, parse_decimal};

use super::*;
use crate::bank;

/// A split has at least two lines.
const MIN_LINES: usize = 2;
/// "Another line" stops here; what is left of the transaction stays
/// open, so more invoices only need another round.
const MAX_LINES: usize = 20;

#[derive(Default)]
pub(super) struct SplitLine {
    n: usize,
    number: String,
    amount: String,
}

#[derive(Template)]
#[template(path = "bank_split.html")]
pub(super) struct BankSplitTemplate {
    tr: Tr,
    id: i64,
    date: String,
    payer: String,
    purpose: String,
    amount: String,
    /// What there is to assign.
    left: String,
    refund: bool,
    lines: Vec<SplitLine>,
    overpayment: bool,
    open_invoices: Vec<OpenInvoice>,
    error: String,
}

/// The page; `sent` is a form that could not be saved.
async fn render(
    state: &AppState,
    headers: &HeaderMap,
    id: i64,
    sent: Option<(Vec<SplitLine>, bool)>,
    more: bool,
    error: String,
) -> AppResult<Response> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let mut p = bank::proposals(&state.pool).await?;
    let Some(i) = p.rows.iter().position(|(t, _)| t.id == id) else {
        // Assigned or set aside by now: the list says what there is.
        return super::bank::list_with(state, headers, error).await;
    };
    let (t, result) = p.rows.swap_remove(i);
    let sign = t.amount_cents.signum();
    let (mut lines, overpayment) = sent.unwrap_or_else(|| {
        let suggested = result.suggestion.map(|s| bank::request(&s.action).invoices).unwrap_or_default();
        let line = |s: tiny_orders_api::MatchShare| {
            let number = p.invoices.get(&s.invoice_id)?.number.clone();
            Some(SplitLine { n: 0, number, amount: s.amount_cents.map(|c| format_decimal(c * sign)).unwrap_or_default() })
        };
        (suggested.into_iter().filter_map(line).collect(), false)
    });
    // The lines in use and one to type into; "Another line" adds one.
    let wanted = (lines.len() + 1 + usize::from(more)).clamp(MIN_LINES, MAX_LINES);
    lines.resize_with(wanted.max(lines.len()), SplitLine::default);
    for (n, line) in lines.iter_mut().enumerate() {
        line.n = n + 1;
    }
    let page = BankSplitTemplate {
        id,
        date: fmt.date(&t.booked_on),
        payer: t.payer_name.clone(),
        purpose: t.purpose.clone(),
        amount: fmt.money(t.amount_cents.abs(), &t.currency),
        left: tr.t_var("bank-split-left", "amount", fmt.money(t.unassigned().abs(), &t.currency)),
        refund: sign < 0,
        lines,
        overpayment,
        open_invoices: open_invoices(&p.invoices, &fmt, |i| i.open.signum() == sign && i.currency == t.currency),
        error,
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

pub(super) async fn bank_split_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    render(&state, &headers, id, None, false, String::new()).await
}

/// The typed lines as a request. Amounts are typed without a sign,
/// also for refunds.
async fn request(
    state: &AppState,
    id: i64,
    lines: &[SplitLine],
    allow_overpayment: bool,
) -> Result<MatchTransaction, crate::invoices::Fail> {
    let sign = bank::transaction(&state.pool, id).await?.amount_cents.signum();
    let numbers: Vec<&str> = lines.iter().map(|l| l.number.trim()).collect();
    let mut invoices = Vec::new();
    for (invoice_id, line) in bank::invoices_by_number(&state.pool, &numbers).await?.into_iter().zip(lines) {
        let amount_cents = match line.amount.trim() {
            "" => None,
            typed => {
                let cents = parse_decimal(typed).ok().filter(|c| *c > 0);
                Some(cents.ok_or_else(|| ValidationError::new("payment-amount-invalid"))? * sign)
            }
        };
        invoices.push(MatchShare { invoice_id, amount_cents });
    }
    Ok(MatchTransaction { invoices, payments: Vec::new(), allow_overpayment })
}

pub(super) async fn bank_split_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let all = |name: &str| form.iter().filter(|(k, _)| k == name).map(|(_, v)| v.clone()).collect::<Vec<_>>();
    let mut lines: Vec<SplitLine> =
        all("number").into_iter().zip(all("amount")).map(|(number, amount)| SplitLine { n: 0, number, amount }).collect();
    lines.retain(|l| !l.number.trim().is_empty() || !l.amount.trim().is_empty());
    let overpayment = !all("overpayment").is_empty();
    if !all("more").is_empty() {
        // "Another line": the same page with what was typed, nothing saved.
        return render(&state, &headers, id, Some((lines, overpayment)), true, String::new()).await;
    }
    let done = match request(&state, id, &lines, overpayment).await {
        Ok(input) => bank::assign(&state.pool, id, &input, &by).await,
        Err(e) => Err(e),
    };
    match done {
        Ok(()) => Ok(Redirect::to("/bank?confirmed=1").into_response()),
        Err(e) => {
            let error = page_error(e, &tr(&headers))?;
            render(&state, &headers, id, Some((lines, overpayment)), false, error).await
        }
    }
}
