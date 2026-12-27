//! Web UI: bank matching (plan bank-matching.md). One page: upload a
//! statement, confirm the sure matches together and the others one by
//! one. Everything works without JavaScript; everything needs
//! `orders.payments.record`, reading included (M10).

use std::collections::HashMap;

use axum::extract::Multipart;

use super::*;
use crate::bank::matching::{Action, Reason};
use crate::bank::{self, InvoiceLabel, Transaction, View};
use crate::invoices::Fail;

/// All files of one upload.
pub(super) const BANK_BODY_LIMIT: usize = bank::MAX_FILE_BYTES * 4;
/// Rows shown per section; the rest follow once these are done.
const SHOWN: usize = 200;
/// Invoices named in a hint.
const HINTED: usize = 3;

/// An invoice in a row, with what goes on it.
pub(super) struct BankTarget {
    id: i64,
    number: String,
    customer: String,
    /// The share, or empty when it is the whole transaction.
    amount: String,
}

pub(super) struct BankRow {
    id: i64,
    date: String,
    payer: String,
    purpose: String,
    amount: String,
    /// Money out: a refund.
    refund: bool,
    /// Something of it is assigned and can be undone.
    assigned: bool,
    /// "80.00 EUR of it are not assigned", or empty.
    rest: String,
    targets: Vec<BankTarget>,
    reason: String,
    /// What confirming posts: the suggestion as it was shown.
    value: String,
    /// The checkbox's or button's accessible name.
    confirm_label: String,
    hint: String,
}

pub(super) struct OpenInvoice {
    pub(super) number: String,
    pub(super) label: String,
}

#[derive(Template)]
#[template(path = "bank.html")]
pub(super) struct BankTemplate {
    tr: Tr,
    /// `open`, `matched` or `set_aside`.
    view: &'static str,
    through: String,
    sure: Vec<BankRow>,
    likely: Vec<BankRow>,
    unclear: Vec<BankRow>,
    /// Rows of the two other views.
    rows: Vec<BankRow>,
    open_invoices: Vec<OpenInvoice>,
    max_mb: usize,
    /// The last import left some out: offer to import them after all.
    offer_similar: bool,
    /// "Only the newest 200 are shown."
    more: String,
    notices: Vec<String>,
    warning: String,
    errors: Vec<String>,
}

#[derive(Deserialize, Default)]
pub(super) struct BankQuery {
    #[serde(default)]
    view: String,
    // What the last import did.
    added: Option<i64>,
    refunds: Option<i64>,
    known: Option<i64>,
    outgoing: Option<i64>,
    pending: Option<i64>,
    other_account: Option<i64>,
    /// Left out: probably there already from another file.
    similar: Option<i64>,
    // What became of the outgoing ones in tiny-books.
    books_added: Option<i64>,
    books_known: Option<i64>,
    books_similar: Option<i64>,
    books_failed: Option<i64>,
    /// Transactions confirmed just now.
    confirmed: Option<i64>,
}

#[derive(Default)]
struct Messages {
    notices: Vec<String>,
    warning: String,
    errors: Vec<String>,
    offer_similar: bool,
}

fn action_value(id: i64, action: &Action) -> String {
    let list = |items: Vec<String>| items.join(",");
    match action {
        Action::Book(shares) => format!("{id}:book:{}", list(shares.iter().map(|(i, c)| format!("{i}={c}")).collect())),
        Action::Link(payments) => format!("{id}:link:{}", list(payments.iter().map(i64::to_string).collect())),
    }
}

/// The inverse of [`action_value`]; `None` for anything else.
fn parse_action(value: &str) -> Option<(i64, Action)> {
    let mut parts = value.splitn(3, ':');
    let (id, kind, rest) = (parts.next()?.parse().ok()?, parts.next()?, parts.next()?);
    let action = match kind {
        "book" => Action::Book(
            rest.split(',')
                .map(|s| s.split_once('=').and_then(|(i, c)| Some((i.parse().ok()?, c.parse().ok()?))))
                .collect::<Option<_>>()?,
        ),
        "link" => Action::Link(rest.split(',').map(|s| s.parse().ok()).collect::<Option<_>>()?),
        _ => return None,
    };
    Some((id, action))
}

fn base_row(t: &Transaction, tr: &Tr, fmt: &Fmt) -> BankRow {
    BankRow {
        id: t.id,
        date: fmt.date(&t.booked_on),
        payer: t.payer_name.clone(),
        purpose: t.purpose.clone(),
        amount: fmt.money(t.amount_cents, &t.currency),
        refund: t.amount_cents < 0,
        assigned: t.assigned_cents != 0,
        rest: if t.assigned_cents != 0 && t.unassigned() != 0 {
            tr.t_var("bank-rest", "amount", fmt.money(t.unassigned(), &t.currency))
        } else {
            String::new()
        },
        targets: Vec::new(),
        reason: String::new(),
        value: String::new(),
        confirm_label: String::new(),
        hint: String::new(),
    }
}

/// Invoices to pick a number from.
pub(super) fn open_invoices(all: &HashMap<i64, InvoiceLabel>, fmt: &Fmt, keep: impl Fn(&InvoiceLabel) -> bool) -> Vec<OpenInvoice> {
    let mut open: Vec<&InvoiceLabel> = all.values().filter(|i| i.open != 0 && keep(i)).collect();
    open.sort_by(|a, b| a.number.cmp(&b.number));
    open.iter()
        .map(|i| OpenInvoice { number: i.number.clone(), label: format!("{} · {}", i.customer, fmt.money(i.open, &i.currency)) })
        .collect()
}

async fn render(state: &AppState, headers: &HeaderMap, view: View, messages: Messages) -> AppResult<Response> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let mut page = BankTemplate {
        view: view.key(),
        through: bank::through(&state.pool).await?.map(|d| tr.t_var("bank-through", "date", fmt.date(&d))).unwrap_or_default(),
        sure: Vec::new(),
        likely: Vec::new(),
        unclear: Vec::new(),
        rows: Vec::new(),
        open_invoices: Vec::new(),
        offer_similar: messages.offer_similar,
        max_mb: bank::MAX_FILE_BYTES / 1024 / 1024,
        more: String::new(),
        notices: messages.notices,
        warning: messages.warning,
        errors: messages.errors,
        tr,
    };
    let tr = &page.tr;
    let mut cut = false;
    if view == View::Open {
        let p = bank::proposals(&state.pool).await?;
        let numbers = |ids: &[i64]| {
            let named: Vec<&str> = ids.iter().filter_map(|i| p.invoices.get(i)).take(HINTED).map(|i| i.number.as_str()).collect();
            if ids.len() > HINTED {
                format!("{}, …", named.join(", "))
            } else {
                named.join(", ")
            }
        };
        for (t, result) in &p.rows {
            let mut row = base_row(t, tr, &fmt);
            let Some(s) = &result.suggestion else {
                row.hint = if !result.named_settled.is_empty() {
                    tr.t_var("bank-hint-settled", "numbers", numbers(&result.named_settled))
                } else if !result.same_amount.is_empty() {
                    tr.t_var("bank-hint-same-amount", "numbers", numbers(&result.same_amount))
                } else {
                    String::new()
                };
                if page.unclear.len() < SHOWN {
                    page.unclear.push(row);
                } else {
                    cut = true;
                }
                continue;
            };
            let target = |label: &InvoiceLabel, cents: Option<i64>| BankTarget {
                id: label.id,
                number: label.number.clone(),
                customer: label.customer.clone(),
                amount: cents.filter(|c| *c != t.unassigned()).map(|c| fmt.money(c, &t.currency)).unwrap_or_default(),
            };
            row.targets = match &s.action {
                Action::Book(shares) => shares.iter().filter_map(|(i, c)| Some(target(p.invoices.get(i)?, Some(*c)))).collect(),
                Action::Link(ids) => ids.iter().filter_map(|i| Some(target(p.invoices.get(&p.manual.get(i)?.0)?, None))).collect(),
            };
            row.reason = match s.reason {
                Reason::NumberAndAmount => tr.t("bank-reason-number-amount"),
                Reason::NumberOnly => {
                    let open: i64 = match &s.action {
                        Action::Book(shares) => shares.iter().filter_map(|(i, _)| p.invoices.get(i)).map(|i| i.open).sum(),
                        Action::Link(_) => 0,
                    };
                    let key = if open < 0 { "bank-reason-number-refund" } else { "bank-reason-number" };
                    tr.t_var(key, "open", fmt.money(open.abs(), &t.currency))
                }
                Reason::AmountAndPayer => tr.t("bank-reason-payer"),
                Reason::AmountAndPayerSeveral => tr.t("bank-reason-payer-several"),
                Reason::ByHand => {
                    let on = match &s.action {
                        Action::Link(ids) => ids.first().and_then(|i| p.manual.get(i)).map(|m| fmt.date(&m.1)),
                        Action::Book(_) => None,
                    };
                    tr.t_var("bank-reason-by-hand", "date", on.unwrap_or_default())
                }
            };
            row.value = action_value(t.id, &s.action);
            let on: Vec<&str> = row.targets.iter().map(|t| t.number.as_str()).collect();
            row.confirm_label =
                tr.t_code("bank-confirm-named", &[("amount".into(), row.amount.clone()), ("numbers".into(), on.join(", "))]);
            let section = if s.sure { &mut page.sure } else { &mut page.likely };
            if section.len() < SHOWN {
                section.push(row);
            } else {
                cut = true;
            }
        }
        page.open_invoices = open_invoices(&p.invoices, &fmt, |i| i.open != 0);
    } else {
        let mut list = bank::transactions(&state.pool, view, SHOWN as i64 + 1).await?;
        cut = list.len() > SHOWN;
        list.truncate(SHOWN);
        let ids: Vec<i64> = list.iter().map(|t| t.id).collect();
        let matched = bank::matches(&state.pool, &ids).await?;
        page.rows = list
            .iter()
            .map(|t| {
                let mut row = base_row(t, tr, &fmt);
                let on = matched.get(&t.id).map(Vec::as_slice).unwrap_or_default();
                row.targets = on
                    .iter()
                    .map(|m| BankTarget {
                        id: m.invoice_id,
                        number: m.invoice_number.clone(),
                        customer: String::new(),
                        amount: if on.len() > 1 { fmt.money(m.amount_cents, &t.currency) } else { String::new() },
                    })
                    .collect();
                row
            })
            .collect();
    }
    if cut {
        page.more = page.tr.t_var("bank-more", "count", SHOWN as i64);
    }
    Ok(HtmlTemplate(page).into_response())
}

pub(super) async fn bank_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<BankQuery>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let tr = tr(&headers);
    let mut messages = Messages::default();
    if let Some(added) = q.added {
        messages.notices.push(tr.t_var("bank-imported", "count", added));
        // tiny-books took the outgoing ones, or at least some.
        let taken = [q.books_added, q.books_known, q.books_similar].into_iter().flatten().any(|n| n > 0);
        for (key, count) in [
            ("bank-imported-refunds", q.refunds),
            ("bank-imported-known", q.known),
            ("bank-imported-outgoing", q.outgoing.filter(|_| !taken)),
            ("bank-imported-books", q.books_added),
            ("bank-imported-books-known", q.books_known),
            ("bank-imported-pending", q.pending),
        ] {
            if let Some(count) = count.filter(|c| *c > 0) {
                messages.notices.push(tr.t_var(key, "count", count));
            }
        }
        if q.other_account.is_some() {
            messages.warning = tr.t("bank-other-account");
        }
        for (key, count) in [("bank-imported-similar", q.similar), ("bank-imported-books-similar", q.books_similar)] {
            if let Some(count) = count.filter(|c| *c > 0) {
                messages.warning = [messages.warning, tr.t_var(key, "count", count)].join(" ").trim().to_string();
                messages.offer_similar = true;
            }
        }
        if q.books_failed.is_some() {
            messages.warning = [messages.warning, tr.t("bank-imported-books-failed")].join(" ").trim().to_string();
        }
    }
    if let Some(count) = q.confirmed.filter(|c| *c > 0) {
        messages.notices.push(tr.t_var("bank-confirmed", "count", count));
    }
    let view = View::parse(&q.view).unwrap_or(View::Open);
    render(&state, &headers, view, messages).await
}

/// The files of the form.
async fn read_files(mut form: Multipart) -> Result<(Vec<Vec<u8>>, bank::Take), ValidationError> {
    let too_large = || ValidationError::new("bank-file-too-large").arg("max", (bank::MAX_FILE_BYTES / 1024 / 1024).to_string());
    let unreadable = |e: axum::extract::multipart::MultipartError| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            too_large()
        } else {
            ValidationError::new("bank-file-missing")
        }
    };
    let (mut files, mut take) = (Vec::new(), bank::Take::None);
    while let Some(field) = form.next_field().await.map_err(unreadable)? {
        if field.name() == Some("take_similar") {
            take = bank::Take::All;
        }
        if field.name() != Some("file") {
            continue;
        }
        let bytes = field.bytes().await.map_err(unreadable)?;
        if bytes.len() > bank::MAX_FILE_BYTES {
            return Err(too_large());
        }
        if !bytes.is_empty() {
            files.push(bytes.to_vec());
        }
    }
    if files.is_empty() {
        return Err(ValidationError::new("bank-file-missing"));
    }
    Ok((files, take))
}

/// To the bank page, which says what the import did.
pub(super) fn imported(i: &BankImport) -> Response {
    let mut url = format!(
        "/bank?added={}&refunds={}&known={}&outgoing={}&pending={}&similar={}",
        i.added, i.refunds, i.known, i.outgoing, i.pending, i.similar
    );
    if i.other_account {
        url.push_str("&other_account=1");
    }
    if let Some(b) = i.books {
        url.push_str(&format!("&books_added={}&books_known={}&books_similar={}", b.added, b.known, b.similar));
        if b.failed {
            url.push_str("&books_failed=1");
        }
    }
    Redirect::to(&url).into_response()
}

pub(super) async fn bank_import_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    form: Multipart,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let (files, take) = match read_files(form).await {
        Ok(read) => read,
        Err(e) => return failed(&state, &headers, e.into()).await,
    };
    let books = bank::books::of(&state, &caller, &headers);
    match bank::csv_in(&files) {
        Ok(Some(csv)) => {
            let to_books = bank::books::ready(&state, &caller, &headers).await;
            return bank_csv_page(&state, &headers, csv, to_books).await;
        }
        Ok(None) => {}
        Err(e) => return failed(&state, &headers, e.into()).await,
    }
    match bank::import(&state.pool, files, &take, &by).await {
        Ok(done) => Ok(imported(&bank::books::pass_on(&state, books, done, &take).await)),
        Err(e) => failed(&state, &headers, e).await,
    }
}

/// The page with the reason nothing was done.
async fn failed(state: &AppState, headers: &HeaderMap, e: Fail) -> AppResult<Response> {
    let error = page_error(e, &tr(headers))?;
    list_with(state, headers, error).await
}

/// The open payments, with an error above them unless it is empty.
pub(super) async fn list_with(state: &AppState, headers: &HeaderMap, error: String) -> AppResult<Response> {
    let errors = if error.is_empty() { Vec::new() } else { vec![error] };
    render(state, headers, View::Open, Messages { errors, ..Messages::default() }).await
}

/// Confirm one suggestion or all ticked ones. Each stands on its own:
/// what can't be booked any more is named, the others are booked.
pub(super) async fn bank_confirm_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(form): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let tr = tr(&headers);
    let (mut confirmed, mut errors) = (0i64, Vec::new());
    for (_, value) in form.iter().filter(|(k, _)| k == "match") {
        let (id, action) = parse_action(value).ok_or_else(|| AppError::BadRequest(format!("not a match: {value}")))?;
        match bank::assign(&state.pool, id, &bank::request(&action), &by).await {
            Ok(()) => confirmed += 1,
            Err(e) => errors.push(page_error(e, &tr)?),
        }
    }
    if errors.is_empty() {
        return Ok(Redirect::to(&format!("/bank?confirmed={confirmed}")).into_response());
    }
    errors.dedup();
    let notices = if confirmed > 0 { vec![tr.t_var("bank-confirmed", "count", confirmed)] } else { Vec::new() };
    render(&state, &headers, View::Open, Messages { notices, errors, ..Messages::default() }).await
}

#[derive(Deserialize)]
pub(super) struct AssignForm {
    number: String,
}

pub(super) async fn bank_assign_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<AssignForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let done = match bank::invoices_by_number(&state.pool, &[form.number.as_str()]).await {
        Ok(found) => {
            let invoices = found.into_iter().map(|invoice_id| MatchShare { invoice_id, amount_cents: None }).collect();
            bank::assign(&state.pool, id, &MatchTransaction { invoices, ..MatchTransaction::default() }, &by).await
        }
        Err(e) => Err(e),
    };
    match done {
        Ok(()) => Ok(Redirect::to("/bank?confirmed=1").into_response()),
        Err(e) => failed(&state, &headers, e).await,
    }
}

pub(super) async fn bank_undo_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    match bank::undo(&state.pool, id, &by).await {
        Ok(()) => Ok(redirect_response(&headers, "/bank")),
        Err(e) => failed(&state, &headers, e).await,
    }
}

pub(super) async fn bank_set_aside_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    match bank::set_aside(&state.pool, id, &by).await {
        Ok(()) => Ok(redirect_response(&headers, "/bank")),
        Err(e) => failed(&state, &headers, e).await,
    }
}

pub(super) async fn bank_take_back_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    match bank::take_back(&state.pool, id, &by).await {
        Ok(()) => Ok(redirect_response(&headers, "/bank")),
        Err(e) => failed(&state, &headers, e).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_survives_the_form() {
        for action in [Action::Book(vec![(3, 1000), (4, 5)]), Action::Link(vec![7, 8]), Action::Book(vec![(3, -1000)])] {
            assert_eq!(parse_action(&action_value(12, &action)), Some((12, action)));
        }
        for bad in ["", "1", "1:book:", "1:book:3", "x:link:1", "1:drop:1", "1:link:a"] {
            assert_eq!(parse_action(bad), None, "{bad}");
        }
    }
}
