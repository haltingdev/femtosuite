//! Billing a receipt on to a customer (ADR 102).
//!
//! tiny-orders alone knows which invoice a receipt is on, by the line that
//! came from it. This app keeps no mark of its own and asks, as the person
//! looking: so a line that is removed or a draft that is deleted frees the
//! receipt, whichever app happens to be down.

use std::time::Duration;

use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::http::ApiError;
use tiny_core::i18n::Locale;
use tiny_crm_client::TinyCrmClient;
use tiny_orders_client::api::{BillReceipt, BilledReceipt};
use tiny_orders_client::TinyOrdersClient;

use crate::access::Person;
use crate::i18n::{tr_en, tr_for, validation_err};
use crate::{service, AppState};

const TIMEOUT: Duration = Duration::from_secs(5);

/// Whether the org bills receipts on at all.
pub fn in_use() -> bool {
    tiny_core::features::on("books.billing") && tiny_core::features::on("orders")
}

fn unavailable() -> AppError {
    AppError::Unavailable(tr_en().t("billing-unavailable"))
}

/// tiny-orders as this person: their rights apply there.
async fn orders(state: &AppState, who: &Person) -> AppResult<TinyOrdersClient> {
    if !tiny_core::availability::is_available(&state.orders_url).await {
        return Err(unavailable());
    }
    let client = TinyOrdersClient::with_timeout(state.orders_url.clone(), TIMEOUT);
    Ok(match &who.token {
        Some(t) => client.with_user_token(t),
        None => client,
    })
}

/// A refusal of tiny-orders in our words. Without an answer nobody knows
/// whether the line was added; asking again tells, and can't bill twice.
fn orders_err(e: ApiError) -> AppError {
    let code = match &e {
        ApiError::Status { body, .. } => {
            let body: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
            body["code"].as_str().unwrap_or_default().to_string()
        }
        _ => String::new(),
    };
    match (code.as_str(), e.status()) {
        ("receipt-already-billed", _) => conflict("billing-already"),
        ("receipt-other-currency", _) => conflict("billing-other-currency"),
        ("lines-too-many", _) => conflict("billing-draft-full"),
        ("invoice-issued-locked", _) | (_, Some(404)) => conflict("billing-draft-gone"),
        (_, Some(403)) => AppError::Forbidden("this needs the capability orders.invoices.issue".into()),
        _ => {
            tracing::warn!("tiny-orders: {e}");
            unavailable()
        }
    }
}

fn conflict(code: &str) -> AppError {
    AppError::conflict_coded(code, Vec::new(), tr_en().t(code))
}

fn billed_on(b: BilledReceipt) -> BilledOn {
    BilledOn { invoice_id: b.invoice_id, number: b.number, status: b.status, net_cents: b.net_cents, currency: b.currency }
}

/// The invoice a receipt is on, if any.
pub async fn billed(state: &AppState, who: &Person, receipt_id: i64) -> AppResult<Option<BilledOn>> {
    Ok(orders(state, who).await?.billed_receipt(receipt_id).await.map_err(orders_err)?.map(billed_on))
}

/// What a customer is charged for a receipt, before the invoice's tax.
#[derive(Debug, PartialEq)]
pub struct Amount {
    pub cents: i64,
    pub currency: String,
    /// Why it is this amount: `net`, `gross` (the receipt's tax can't be
    /// deducted) or `small` (a small business deducts none).
    pub basis: &'static str,
}

/// Whoever deducts the tax on a receipt passes on what is left; whoever
/// can't has paid all of it. In the org's currency when the receipt says
/// what left the account.
fn amount(r: &Receipt, small_business: bool, home: &str) -> Amount {
    let basis = match r.tax_case.as_str() {
        _ if small_business => "small",
        "no_deduction" => "gross",
        _ => "net",
    };
    let cents: i64 = r.taxes.iter().map(|t| if basis == "net" { t.net_cents } else { t.gross_cents }).sum();
    match (r.booked_cents, r.total_cents) {
        (Some(booked), Some(total)) if r.currency != home && total != 0 => {
            let (n, d) = (i128::from(cents) * i128::from(booked), i128::from(total));
            // Rounded to the nearest cent, halves away from zero.
            let rounded = (2 * n.abs() + d.abs()) / (2 * d.abs()) * n.signum() * d.signum();
            Amount { cents: rounded as i64, currency: home.to_string(), basis }
        }
        _ => Amount { cents, currency: r.currency.clone(), basis },
    }
}

/// What the line says unless someone writes something else. In German like
/// the invoices themselves (tiny-orders' `tr_de`).
fn default_text(r: &Receipt) -> String {
    let date = r.receipt_date.as_deref().map(|d| Fmt::new(Locale::De).date(d)).unwrap_or_default();
    let args = [("supplier".to_string(), r.supplier.clone()), ("number".to_string(), r.number.clone()), ("date".to_string(), date)];
    tr_for(Locale::De).t_code(if r.number.is_empty() { "billing-line" } else { "billing-line-number" }, &args)
}

/// A draft or customer to choose.
pub struct Target {
    /// `invoice:3`, `company:3` or `contact:3`.
    pub value: String,
    /// A draft's id; 0 for a customer.
    pub draft: i64,
    pub name: String,
}

pub struct Offer {
    pub receipt: Receipt,
    pub billed: Option<BilledOn>,
    pub amount: Amount,
    pub text: String,
    /// Open drafts in the amount's currency.
    pub drafts: Vec<Target>,
    pub companies: Vec<Target>,
    pub contacts: Vec<Target>,
    /// The project's customer, or their open draft.
    pub proposed: String,
    /// The customers couldn't be read.
    pub crm_down: bool,
}

/// The receipt, for someone who may bill it on.
async fn receipt(state: &AppState, who: &Person, id: i64) -> AppResult<Receipt> {
    if !who.bills {
        return Err(AppError::Forbidden("this needs the capability orders.invoices.issue".into()));
    }
    service::get(state, who, id).await
}

async fn amount_of(client: &TinyOrdersClient, r: &Receipt) -> AppResult<Amount> {
    let seller = client.seller().await.map_err(orders_err)?;
    Ok(amount(r, seller.small_business, &tiny_core::org::default_currency()))
}

/// The company the receipt's project is for.
async fn project_company(state: &AppState, who: &Person, project: Option<i64>) -> Option<i64> {
    let project = project?;
    if !tiny_core::availability::is_available(&state.projects_url).await {
        return None;
    }
    let mut client = tiny_projects_client::TinyProjectsClient::with_timeout(state.projects_url.clone(), Duration::from_secs(2));
    if let Some(t) = &who.token {
        client = client.with_user_token(t);
    }
    client.get_project(project).await.inspect_err(|e| tracing::warn!("the project of a receipt: {e}")).ok()?.crm_company_id
}

/// Companies and contacts of tiny-crm, as this person.
async fn customers(state: &AppState, who: &Person) -> Option<(Vec<Target>, Vec<Target>)> {
    if !tiny_core::availability::is_available(&state.crm_url).await {
        return None;
    }
    let mut client = TinyCrmClient::with_timeout(state.crm_url.clone(), TIMEOUT);
    if let Some(t) = &who.token {
        client = client.with_user_token(t);
    }
    let (companies, contacts) = tokio::join!(client.list_companies(), client.list_contacts());
    let warn = |e: &ApiError| tracing::warn!("customers to bill a receipt to: {e}");
    let sorted = |mut list: Vec<Target>| {
        list.sort_by_key(|t| t.name.to_lowercase());
        list
    };
    let companies = companies.inspect_err(warn).ok()?.into_iter();
    let contacts = contacts.inspect_err(warn).ok()?.into_iter();
    Some((
        sorted(companies.map(|c| Target { value: format!("company:{}", c.id), draft: 0, name: c.name }).collect()),
        sorted(
            contacts
                .map(|c| Target {
                    value: format!("contact:{}", c.id),
                    draft: 0,
                    name: match c.company_name {
                        Some(company) => format!("{} ({company})", c.name),
                        None => c.name,
                    },
                })
                .collect(),
        ),
    ))
}

/// All there is to decide on.
pub async fn offer(state: &AppState, who: &Person, id: i64) -> AppResult<Offer> {
    let receipt = receipt(state, who, id).await?;
    let client = orders(state, who).await?;
    let billed = client.billed_receipt(id).await.map_err(orders_err)?.map(billed_on);
    let amount = amount_of(&client, &receipt).await?;
    let mut offer = Offer {
        text: default_text(&receipt),
        billed,
        amount,
        drafts: Vec::new(),
        companies: Vec::new(),
        contacts: Vec::new(),
        proposed: String::new(),
        crm_down: false,
        receipt,
    };
    if offer.billed.is_some() || offer.receipt.state != STATE_CHECKED {
        return Ok(offer);
    }
    let (invoices, customers, company) =
        tokio::join!(client.list_invoices(), customers(state, who), project_company(state, who, offer.receipt.project_id));
    for i in invoices.map_err(orders_err)? {
        if i.status != "draft" || i.kind != "invoice" || i.currency != offer.amount.currency {
            continue;
        }
        let value = format!("invoice:{}", i.id);
        if company.is_some() && i.crm_company_id == company && offer.proposed.is_empty() {
            offer.proposed.clone_from(&value);
        }
        offer.drafts.push(Target { value, draft: i.id, name: i.company_name.or(i.customer_name).unwrap_or_default() });
    }
    match customers {
        Some((companies, contacts)) => (offer.companies, offer.contacts) = (companies, contacts),
        None => offer.crm_down = true,
    }
    if let (Some(id), true) = (company, offer.proposed.is_empty()) {
        offer.proposed = format!("company:{id}");
    }
    Ok(offer)
}

/// Puts a checked receipt on a draft. tiny-orders sees to it that this
/// happens once.
pub async fn bill(state: &AppState, who: &Person, id: i64, input: &BillOn) -> AppResult<BilledOn> {
    let r = receipt(state, who, id).await?;
    if r.state != STATE_CHECKED {
        return Err(conflict("billing-not-checked"));
    }
    input.validate().map_err(validation_err)?;
    let client = orders(state, who).await?;
    let amount = amount_of(&client, &r).await?;
    if amount.cents == 0 {
        return Err(conflict("billing-nothing"));
    }
    let text = Some(input.text.trim()).filter(|t| !t.is_empty()).map_or_else(|| default_text(&r), str::to_string);
    let line = BillReceipt {
        receipt_id: id,
        text,
        net_cents: amount.cents,
        currency: amount.currency,
        invoice_id: input.invoice_id,
        crm_company_id: input.crm_company_id,
        crm_contact_id: input.crm_contact_id,
    };
    let billed = billed_on(client.bill_receipt(&line).await.map_err(orders_err)?);
    tracing::info!(target: "audit", log = "audit", event = "receipt.billed_on", receipt_id = id, invoice = billed.invoice_id, by = %who.label);
    Ok(billed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(tax_case: &str, currency: &str, booked: Option<i64>, taxes: &[(i64, i64)]) -> Receipt {
        Receipt {
            tax_case: tax_case.into(),
            currency: currency.into(),
            booked_cents: booked,
            total_cents: Some(taxes.iter().map(|(net, tax)| net + tax).sum()),
            taxes: taxes
                .iter()
                .map(|&(net, tax)| TaxLine { rate_bp: 1900, net_cents: net, tax_cents: tax, gross_cents: net + tax })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn what_can_not_be_deducted_is_passed_on_too() {
        let of = |r: &Receipt, small| {
            let a = amount(r, small, "EUR");
            (a.cents, a.currency, a.basis)
        };
        let two_rates = receipt("standard", "EUR", None, &[(10_000, 1_900), (1_000, 70)]);
        assert_eq!(of(&two_rates, false), (11_000, "EUR".into(), "net"));
        assert_eq!(of(&two_rates, true), (12_970, "EUR".into(), "small"));
        assert_eq!(of(&receipt("no_deduction", "EUR", None, &[(10_000, 1_900)]), false), (11_900, "EUR".into(), "gross"));
        assert_eq!(of(&receipt("standard", "EUR", None, &[(-500, -95)]), false), (-500, "EUR".into(), "net"));
    }

    #[test]
    fn another_currency_becomes_what_left_the_account() {
        let of = |r: &Receipt| {
            let a = amount(r, false, "EUR");
            (a.cents, a.currency)
        };
        assert_eq!(of(&receipt("reverse_charge", "USD", Some(9_213), &[(10_000, 0)])), (9_213, "EUR".into()));
        // 100 of 119 paid with 105: 88.235…
        assert_eq!(of(&receipt("standard", "USD", Some(10_500), &[(10_000, 1_900)])), (8_824, "EUR".into()));
        assert_eq!(of(&receipt("standard", "USD", Some(-10_500), &[(-10_000, -1_900)])), (-8_824, "EUR".into()));
        assert_eq!(of(&receipt("standard", "USD", None, &[(10_000, 1_900)])), (10_000, "USD".into()));
    }
}
