//! The page that bills a receipt on (ADR 102).

use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;

use crate::access::Person;
use crate::billing::{self, Target};
use crate::i18n::tr;
use crate::web::HtmlTemplate;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/billing/{receipt_id}", get(page).post(bill))
}

/// Where a receipt is billed, on its page.
pub(crate) struct BilledView {
    /// Whole sentence.
    pub text: String,
    pub link: String,
}

pub(crate) fn billed_view(tr: &Tr, fmt: &Fmt, b: &BilledOn) -> BilledView {
    let text = match &b.number {
        Some(number) => {
            let args = [("number".to_string(), number.clone()), ("amount".to_string(), fmt.money(b.net_cents, &b.currency))];
            tr.t_code("billing-on-invoice", &args)
        }
        None => tr.t_var("billing-on-draft", "amount", fmt.money(b.net_cents, &b.currency)),
    };
    let orders = tiny_core::config::visible_apps().into_iter().find(|a| a.id == "orders");
    BilledView { text, link: orders.map(|a| format!("{}/invoices/{}", a.public_url, b.invoice_id)).unwrap_or_default() }
}

struct Choice {
    value: String,
    label: String,
    selected: bool,
}

#[derive(Template)]
#[template(path = "billing.html")]
struct BillingTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    id: i64,
    supplier: String,
    error: String,
    billed: Option<BilledView>,
    /// Why it can't be billed; empty when it can.
    blocked: String,
    amount: String,
    basis: String,
    text: String,
    max_text: usize,
    drafts: Vec<Choice>,
    companies: Vec<Choice>,
    contacts: Vec<Choice>,
    crm_down: bool,
}

/// What was typed, when it has to be shown again.
#[derive(Debug, Default, Deserialize)]
struct BillForm {
    #[serde(default)]
    text: String,
    #[serde(default)]
    target: String,
}

impl BillForm {
    fn input(&self) -> BillOn {
        let mut input = BillOn { text: self.text.clone(), ..Default::default() };
        let id = |v: &str| v.parse().ok();
        match self.target.split_once(':') {
            Some(("invoice", v)) => input.invoice_id = id(v),
            Some(("company", v)) => input.crm_company_id = id(v),
            Some(("contact", v)) => input.crm_contact_id = id(v),
            _ => {}
        }
        input
    }
}

async fn render(
    state: &AppState,
    who: &Person,
    headers: &HeaderMap,
    id: i64,
    typed: Option<BillForm>,
    error: String,
) -> AppResult<BillingTemplate> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let offer = billing::offer(state, who, id).await?;
    let typed = typed.unwrap_or_else(|| BillForm { text: offer.text.clone(), target: offer.proposed.clone() });
    let choices = |list: Vec<Target>| -> Vec<Choice> {
        list.into_iter()
            .map(|t| Choice {
                label: match (t.draft, t.name.is_empty()) {
                    (0, _) => tr.t_var("billing-new-draft", "name", t.name),
                    (id, true) => tr.t_var("billing-draft-unnamed", "id", id.to_string()),
                    (id, false) => tr.t_code("billing-draft", &[("id".to_string(), id.to_string()), ("name".to_string(), t.name)]),
                },
                selected: t.value == typed.target,
                value: t.value,
            })
            .collect()
    };
    Ok(BillingTemplate {
        current: "receipts",
        manages: who.manages,
        adviser: who.adviser,
        id,
        error,
        billed: offer.billed.as_ref().map(|b| billed_view(&tr, &fmt, b)),
        blocked: match (offer.receipt.state.as_str(), offer.amount.cents) {
            (STATE_CHECKED, 0) => tr.t("billing-nothing"),
            (STATE_CHECKED, _) => String::new(),
            _ => tr.t("billing-not-checked"),
        },
        amount: fmt.money(offer.amount.cents, &offer.amount.currency),
        basis: tr.t_enum("billing-basis", offer.amount.basis),
        max_text: MAX_BILL_TEXT,
        drafts: choices(offer.drafts),
        companies: choices(offer.companies),
        contacts: choices(offer.contacts),
        crm_down: offer.crm_down,
        supplier: offer.receipt.supplier,
        text: typed.text,
        tr,
    })
}

async fn page(State(state): State<AppState>, who: Person, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    match render(&state, &who, &headers, id, None, String::new()).await {
        Ok(page) => Ok(HtmlTemplate(page).into_response()),
        // The receipt's page says that tiny-orders doesn't answer.
        Err(AppError::Unavailable(_)) => Ok(Redirect::to(&format!("/receipts/{id}")).into_response()),
        Err(e) => Err(e),
    }
}

async fn bill(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<BillForm>,
) -> AppResult<Response> {
    let e = match billing::bill(&state, &who, id, &form.input()).await {
        Ok(_) => return Ok(Redirect::to(&format!("/receipts/{id}?done=billed")).into_response()),
        Err(e) => e,
    };
    let status = match &e {
        AppError::BadRequestCode { .. } => StatusCode::UNPROCESSABLE_ENTITY,
        AppError::ConflictCode { .. } => StatusCode::CONFLICT,
        // Maybe the line was added and only the answer got lost.
        AppError::Unavailable(_) => return Ok(Redirect::to(&format!("/receipts/{id}?done=billing-unknown")).into_response()),
        _ => return Err(e),
    };
    let error = e.localized(&tr(&headers));
    match render(&state, &who, &headers, id, Some(form), error).await {
        Ok(page) => Ok((status, HtmlTemplate(page)).into_response()),
        Err(AppError::Unavailable(_)) => Ok(Redirect::to(&format!("/receipts/{id}")).into_response()),
        Err(e) => Err(e),
    }
}
