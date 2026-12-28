//! The bank pages (ADR 98), for people who manage receipts: which receipt
//! each outgoing payment belongs to, and which have none.

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;
use tiny_core::money::parse_decimal;

use crate::access::Person;
use crate::bank::matching::{Action, Found, Reason};
use crate::bank::{self, Label, Proposals, Transaction, View};
use crate::i18n::{tr, validation_err};
use crate::web::{local_args, HtmlTemplate};
use crate::AppState;

/// Transactions of a view on one page.
const SHOWN: usize = 200;
/// Receipts to choose from.
const CHOICES: i64 = 30;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/bank", get(page))
        .route("/bank/confirm", post(confirm))
        .route("/bank/set-aside", post(set_aside))
        .route("/bank/{id}", get(choose).post(assign))
        .route("/bank/{id}/undo", post(undo))
        .route("/bank/{id}/take-back", post(take_back))
}

struct Target {
    id: i64,
    label: String,
    detail: String,
}

struct Row {
    id: i64,
    date: String,
    amount: String,
    payee: String,
    purpose: String,
    /// How much of it has no receipt yet, when a part has one.
    rest: String,
    targets: Vec<Target>,
    /// Why it is suggested, or why nothing is.
    reason: String,
    /// What confirming sends.
    value: String,
    /// "Payment of 12.00 € on 1 March to Acme", for its controls.
    name: String,
}

struct Tab {
    view: &'static str,
    label: String,
    current: bool,
}

#[derive(Template)]
#[template(path = "bank.html")]
struct BankTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    view: &'static str,
    tabs: Vec<Tab>,
    notice: String,
    errors: Vec<String>,
    /// Where statements are read in; empty: tiny-orders isn't there.
    import_url: String,
    /// Nothing was ever imported.
    first: bool,
    sure: Vec<Row>,
    likely: Vec<Row>,
    /// Without a receipt, or the rows of the other views.
    rows: Vec<Row>,
    /// That there are more than are shown.
    more: String,
}

#[derive(Debug, Default, Deserialize)]
struct BankQuery {
    #[serde(default)]
    view: String,
    #[serde(default)]
    done: String,
    #[serde(default)]
    count: i64,
}

fn target(fmt: &Fmt, l: &Label) -> Target {
    let mut detail = Vec::new();
    if !l.number.is_empty() {
        detail.push(l.number.clone());
    }
    detail.extend(l.receipt_date.as_deref().map(|d| fmt.date(d)));
    // The amount and its currency stay on one line.
    detail.extend(l.total_cents.map(|c| fmt.money(c, &l.currency).replace(' ', "\u{a0}")));
    Target { id: l.id, label: l.name().to_string(), detail: detail.join(", ") }
}

fn row(tr: &Tr, fmt: &Fmt, t: &Transaction) -> Row {
    let (date, amount) = (fmt.date(&t.booked_on), fmt.money(-t.amount_cents, &t.currency));
    let payee = if t.payee_name.is_empty() { tr.t("bank-payee-unknown") } else { t.payee_name.clone() };
    let args = [("amount".to_string(), amount.clone()), ("date".to_string(), date.clone()), ("payee".to_string(), payee.clone())];
    Row {
        id: t.id,
        name: tr.t_code("bank-payment-name", &args),
        rest: if t.used_cents > 0 && t.open() > 0 {
            tr.t_var("bank-rest", "amount", fmt.money(t.open(), &t.currency))
        } else {
            String::new()
        },
        date,
        amount,
        payee,
        purpose: t.purpose.clone(),
        targets: Vec::new(),
        reason: String::new(),
        value: String::new(),
    }
}

/// A transaction with its suggestion in words; `None` in place of
/// whether it is sure: there is none.
fn proposal(tr: &Tr, fmt: &Fmt, p: &Proposals, t: &Transaction, found: &Found) -> (Option<bool>, Row) {
    let mut row = row(tr, fmt, t);
    let Some(s) = &found.suggestion else {
        if !found.same_amount.is_empty() {
            row.reason = tr.t_var("bank-hint-amount", "count", found.same_amount.len());
        }
        return (None, row);
    };
    let mut open = String::new();
    let mut day = String::new();
    match &s.action {
        Action::Record(shares) => {
            for label in shares.iter().filter_map(|(id, _)| p.receipts.get(id)) {
                open = label.open().map(|c| fmt.money(c, &label.currency)).unwrap_or_default();
                row.targets.push(target(fmt, label));
            }
        }
        Action::Link(payments) => {
            for (receipt, paid_on) in payments.iter().filter_map(|id| p.manual.get(id)) {
                day = fmt.date(paid_on);
                row.targets.extend(p.receipts.get(receipt).map(|l| target(fmt, l)));
            }
        }
    }
    row.reason = match s.reason {
        Reason::NumberAndAmount => tr.t("bank-reason-number-and-amount"),
        Reason::NumberOnly => tr.t_var("bank-reason-number-only", "open", open),
        Reason::OneOfSeveral => tr.t("bank-reason-one-of-several"),
        Reason::AmountAndSupplier => tr.t("bank-reason-amount-and-supplier"),
        Reason::OtherCurrency => tr.t("bank-reason-other-currency"),
        Reason::ByHand => tr.t_var("bank-reason-by-hand", "date", day),
    };
    // Can't fail: numbers in a struct.
    row.value = format!("{}:{}", t.id, serde_json::to_string(&bank::request(&s.action)).unwrap_or_default());
    (Some(s.sure), row)
}

async fn render(
    state: &AppState,
    who: &Person,
    headers: &HeaderMap,
    view: View,
    notice: String,
    errors: Vec<String>,
) -> AppResult<BankTemplate> {
    who.require_manage()?;
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let (mut sure, mut likely, mut rows, mut more) = (Vec::new(), Vec::new(), Vec::new(), String::new());
    if view == View::Open {
        let p = bank::proposals(state, who).await?;
        for (t, found) in &p.rows {
            match proposal(&tr, &fmt, &p, t, found) {
                (Some(true), row) => sure.push(row),
                (Some(false), row) => likely.push(row),
                (None, row) => rows.push(row),
            }
        }
    } else {
        let found = bank::transactions(state, who, view, SHOWN as i64 + 1).await?;
        let ids: Vec<i64> = found.iter().map(|t| t.id).collect();
        let mut matches = bank::matches(&state.pool, &ids).await?;
        for t in &found {
            let mut row = row(&tr, &fmt, t);
            row.targets = matches.remove(&t.id).unwrap_or_default().iter().map(|m| matched(&fmt, t, m)).collect();
            rows.push(row);
        }
    }
    if rows.len() > SHOWN {
        rows.truncate(SHOWN);
        more = tr.t_var("bank-more", "count", SHOWN);
    }
    let orders = tiny_core::config::visible_apps().into_iter().find(|a| a.id == "orders" && tiny_core::features::on("orders.bank"));
    let import_url = match orders {
        Some(a) if tiny_core::availability::is_available(&a.url).await => format!("{}/bank", a.public_url),
        _ => String::new(),
    };
    Ok(BankTemplate {
        current: "bank",
        manages: who.manages,
        adviser: who.adviser,
        view: view.key(),
        tabs: View::ALL.into_iter().map(|v| Tab { view: v.key(), label: tr.t_enum("bank-view", v.key()), current: v == view }).collect(),
        notice,
        errors,
        import_url,
        first: !bank::any_imported(&state.pool).await?,
        sure,
        likely,
        rows,
        more,
        tr,
    })
}

fn matched(fmt: &Fmt, t: &Transaction, m: &BankMatch) -> Target {
    let amount = fmt.money(m.bank_cents, &t.currency);
    let detail = if m.number.is_empty() { amount } else { format!("{}, {amount}", m.number) };
    Target { id: m.receipt_id, label: m.supplier.clone(), detail }
}

async fn page(State(state): State<AppState>, who: Person, headers: HeaderMap, Query(q): Query<BankQuery>) -> AppResult<Response> {
    let t = tr(&headers);
    let notice = match q.done.as_str() {
        "confirmed" => t.t_var("bank-notice-confirmed", "count", q.count),
        "set-aside" => t.t_var("bank-notice-set-aside", "count", q.count),
        "matched" => t.t("bank-notice-matched"),
        "undone" => t.t("bank-notice-undone"),
        "taken-back" => t.t("bank-notice-taken-back"),
        _ => String::new(),
    };
    let view = View::parse(&q.view).unwrap_or(View::Open);
    Ok(HtmlTemplate(render(&state, &who, &headers, view, notice, Vec::new()).await?).into_response())
}

/// What is for the person to put right, in their words.
fn message(headers: &HeaderMap, e: AppError) -> AppResult<String> {
    let tr = tr(headers);
    match &e {
        AppError::BadRequestCode { code, args, .. } => Ok(tr.t_code(code, &local_args(args, tr.locale()))),
        AppError::ConflictCode { .. } => Ok(e.localized(&tr)),
        _ => Err(e),
    }
}

/// Each on its own: one that no longer fits doesn't stop the others.
async fn confirm(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    who.require_manage()?;
    let (mut count, mut errors) = (0, Vec::new());
    for (_, value) in pairs.iter().filter(|(k, _)| k == "match") {
        let parsed = value.split_once(':').and_then(|(id, json)| Some((id.parse::<i64>().ok()?, serde_json::from_str(json).ok()?)));
        let Some((id, input)) = parsed else {
            return Err(validation_err(ValidationError::new("bank-match-stale")));
        };
        match bank::assign(&state, &who, id, &input).await {
            Ok(()) => count += 1,
            Err(e) => {
                let (tr, fmt) = (tr(&headers), Fmt::from_headers(&headers));
                let reason = message(&headers, e)?;
                errors.push(format!("{}: {reason}", row(&tr, &fmt, &bank::transaction(&state, &who, id).await?).name));
            }
        }
    }
    if errors.is_empty() {
        return Ok(Redirect::to(&format!("/bank?done=confirmed&count={count}")).into_response());
    }
    let notice = if count > 0 { tr(&headers).t_var("bank-notice-confirmed", "count", count) } else { String::new() };
    let page = render(&state, &who, &headers, View::Open, notice, errors).await?;
    Ok((StatusCode::CONFLICT, HtmlTemplate(page)).into_response())
}

async fn set_aside(State(state): State<AppState>, who: Person, Form(pairs): Form<Vec<(String, String)>>) -> AppResult<Redirect> {
    let ids: Vec<i64> = pairs.iter().filter(|(k, _)| k == "id").filter_map(|(_, v)| v.parse().ok()).collect();
    let count = bank::set_aside(&state, &who, &ids).await?;
    Ok(Redirect::to(&format!("/bank?done=set-aside&count={count}")))
}

async fn undo(State(state): State<AppState>, who: Person, Path(id): Path<i64>) -> AppResult<Redirect> {
    match bank::undo(&state, &who, id).await {
        Ok(()) => {}
        // Undone already, from an old page or by someone else.
        Err(e) if e.code() == Some("bank-not-matched") => {}
        Err(e) => return Err(e),
    }
    Ok(Redirect::to("/bank?done=undone"))
}

async fn take_back(State(state): State<AppState>, who: Person, Path(id): Path<i64>) -> AppResult<Redirect> {
    bank::take_back(&state, &who, id).await?;
    Ok(Redirect::to("/bank?done=taken-back"))
}

// ---- Choosing receipts for one payment ----

struct ReceiptChoice {
    target: Target,
    /// What is left to pay, when a part is paid.
    open: String,
    /// It has exactly this amount to pay.
    fits: bool,
    ticked: bool,
    amount: String,
}

#[derive(Template)]
#[template(path = "bank_match.html")]
struct MatchTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    row: Row,
    /// Something of it is without a receipt.
    open: bool,
    set_aside: bool,
    q: String,
    choices: Vec<ReceiptChoice>,
    error: String,
}

#[derive(Debug, Default, Deserialize)]
struct ChooseQuery {
    #[serde(default)]
    q: String,
}

/// The ticked receipts, and what was typed next to each.
type Typed = HashMap<i64, String>;

async fn render_choose(
    state: &AppState,
    who: &Person,
    headers: &HeaderMap,
    id: i64,
    q: String,
    typed: &Typed,
    error: String,
) -> AppResult<MatchTemplate> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let t = bank::transaction(state, who, id).await?;
    let mut row = row(&tr, &fmt, &t);
    row.targets = bank::matches(&state.pool, &[id]).await?.remove(&id).unwrap_or_default().iter().map(|m| matched(&fmt, &t, m)).collect();
    let open = t.open() > 0 && t.set_aside_at.is_none();
    let labels = if open { bank::choices(state, who, &t, &q, CHOICES).await? } else { Vec::new() };
    let choices = labels
        .iter()
        .map(|l| ReceiptChoice {
            target: target(&fmt, l),
            open: match l.open() {
                Some(0) => tr.t("bank-receipt-by-hand"),
                Some(c) if l.paid_cents != 0 => tr.t_var("bank-receipt-open", "amount", fmt.money(c, &l.currency)),
                _ => String::new(),
            },
            fits: l.currency == t.currency && l.open() == Some(t.open()),
            ticked: typed.contains_key(&l.id),
            amount: typed.get(&l.id).cloned().unwrap_or_default(),
        })
        .collect();
    Ok(MatchTemplate {
        current: "bank",
        manages: who.manages,
        adviser: who.adviser,
        row,
        open,
        set_aside: t.set_aside_at.is_some(),
        q,
        choices,
        error,
        tr,
    })
}

async fn choose(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<ChooseQuery>,
) -> AppResult<Response> {
    let page = render_choose(&state, &who, &headers, id, q.q, &Typed::new(), String::new()).await?;
    Ok(HtmlTemplate(page).into_response())
}

fn shares(typed: &[(i64, String)]) -> AppResult<Vec<ReceiptShare>> {
    typed
        .iter()
        .map(|(receipt_id, amount)| {
            let bank_cents = match amount.trim() {
                "" => None,
                text => Some(parse_decimal(text).map_err(|e| validation_err(ValidationError { code: e.code, args: e.args }))?),
            };
            Ok(ReceiptShare { receipt_id: *receipt_id, bank_cents })
        })
        .collect()
}

async fn assign(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    who.require_manage()?;
    let one = |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).unwrap_or_default();
    // In the order of the page: that is how the money is shared out.
    let ticked = pairs.iter().filter(|(k, _)| k == "receipt").filter_map(|(_, v)| v.parse::<i64>().ok());
    let typed: Vec<(i64, String)> = ticked.map(|receipt| (receipt, one(&format!("amount-{receipt}")))).collect();
    let done = match shares(&typed) {
        Ok(receipts) => bank::assign(&state, &who, id, &MatchTransaction { receipts, ..Default::default() }).await,
        Err(e) => Err(e),
    };
    match done {
        Ok(()) => Ok(Redirect::to("/bank?done=matched").into_response()),
        Err(e) => {
            let error = message(&headers, e)?;
            let page = render_choose(&state, &who, &headers, id, one("q"), &typed.into_iter().collect(), error).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
    }
}
