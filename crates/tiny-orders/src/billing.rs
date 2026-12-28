//! Billing runs (plan customer-billing.md step 6, B9, B26–B29): approved
//! hours from tiny-time, priced by the rates (B7) and rounded (B25),
//! become one draft invoice. tiny-time marks the entries billed on the
//! draft; removing lines or deleting the draft gives them back (B27).
//!
//! tiny-orders checks the caller's capability itself
//! (`orders.invoices.issue`). The hours of a preview are read from
//! tiny-time as the person who asks ([`Reader`]), so projects that are
//! restricted for them stay out. Marking entries billed and giving them
//! back is tiny-orders' own call, with the stack secret (ADR 17):
//! tiny-time takes that from no person.

use std::collections::HashSet;

use axum::http::HeaderMap;
use tiny_auth_client::Caller;
use tiny_core::fmt::Fmt;
use tiny_core::http::ApiError;
use tiny_core::i18n::{Locale, Tr};
use tiny_orders_api::*;
use tiny_time_client::TinyTimeClient;

use crate::invoices::{Fail, Outcome};
use crate::{db, AppState};

/// The `source_kind` of lines made from time entries.
pub const TIME_SOURCE: &str = "time_entries";

/// tiny-time at `TINY_TIME_URL`, as the stack: for marking entries
/// billed and giving them back, never for showing hours to a person.
pub(crate) fn time() -> TinyTimeClient {
    let client = TinyTimeClient::from_env();
    match tiny_core::config::stack_secret_from_env() {
        Some(secret) => client.with_token(secret),
        None => client,
    }
}

/// Who reads the billable hours from tiny-time.
#[derive(Clone)]
pub enum Reader {
    /// A signed-in person, by the session token their request carried:
    /// tiny-time answers with the hours of the projects they may see.
    User(String),
    /// Another app, or no sign-in at all (dev mode): the stack.
    Stack,
}

impl Reader {
    /// The reader of a request. The token is picked the way the auth
    /// middleware picks it (bearer before cookie), so tiny-time sees the
    /// same person tiny-orders checked. A person without a token can't
    /// be; they would read nothing, never as the stack.
    pub fn of(caller: Option<&Caller>, headers: &HeaderMap) -> Self {
        match caller {
            Some(Caller::User(_)) => Self::User(
                tiny_core::web::bearer_token(headers)
                    .or_else(|| tiny_core::web::cookie_value(headers, tiny_core::web::SESSION_COOKIE))
                    .unwrap_or_default(),
            ),
            _ => Self::Stack,
        }
    }

    fn time(&self) -> TinyTimeClient {
        match self {
            Self::User(token) => TinyTimeClient::from_env().with_token(token),
            Self::Stack => time(),
        }
    }

    /// The session token to pass on to another app, if a person asks.
    pub fn user_token(&self) -> Option<String> {
        match self {
            Self::User(token) => Some(token.clone()),
            Self::Stack => None,
        }
    }
}

/// tiny-time didn't answer as it should: a message for the person.
fn time_failed(e: ApiError) -> Fail {
    tracing::warn!("tiny-time billing call failed: {e:?}");
    match e {
        ApiError::Status { status: 409, .. } => ValidationError::new("billing-conflict").into(),
        _ if !tiny_core::features::on("time") => ValidationError::new("billing-time-off").into(),
        _ => ValidationError::new("billing-time-down").into(),
    }
}

/// Reading the hours failed. A project the reader can't see is "not
/// found" to tiny-time; say so instead of "can't be reached".
fn read_failed(e: ApiError) -> Fail {
    match e {
        ApiError::Status { status: 404, .. } => ValidationError::new("billing-project-hidden").into(),
        e => time_failed(e),
    }
}

/// A line's text (B26, B29), German like the invoice (ADR 41).
fn label(group: &str, e: &RunEntry, by_project: bool, tr: &Tr, fmt: &Fmt) -> String {
    let work = || if e.service_name.is_empty() { tr.t("billing-work") } else { e.service_name.clone() };
    let project = || if e.project_name.is_empty() { tr.t("billing-no-project") } else { e.project_name.clone() };
    let mut parts = match group {
        "task" if !e.task_title.is_empty() => vec![e.task_title.clone()],
        "task" | "project" => vec![project()],
        "employee" => {
            let mut p = vec![e.user_name.clone()];
            if !e.service_name.is_empty() {
                p.push(e.service_name.clone());
            }
            p
        }
        "entry" => {
            let text = if e.description.trim().is_empty() { work() } else { e.description.trim().to_string() };
            vec![fmt.date(&e.date), text]
        }
        _ => vec![work()],
    };
    let names_project = matches!(group, "project") || (group == "task" && e.task_title.is_empty());
    if by_project && !names_project {
        parts.push(project());
    }
    parts.join(" · ")
}

/// What a run would bill (B9 steps 1–4), of the hours `reader` may see.
pub async fn preview(state: &AppState, p: &BillingParams, reader: &Reader) -> Outcome<BillingPreview> {
    p.validate()?;
    let currency = p.currency.clone().unwrap_or_else(tiny_core::org::default_currency).to_uppercase();
    let params = tiny_time_api::BillableParams {
        crm_company_id: Some(p.crm_company_id),
        project_id: p.project_id,
        from: Some(p.from.clone()),
        to: Some(p.to.clone()),
    };
    let billable = reader.time().billable(&params).await.map_err(read_failed)?;
    let services = crate::rates::service_types(&state.pool).await?;
    let candidates: Vec<BillRate> =
        sqlx::query_as("SELECT * FROM bill_rates WHERE currency = ?1").bind(&currency).fetch_all(&state.pool).await?;
    let rounding = crate::rates::rounding(&state.pool).await?.for_company(Some(p.crm_company_id));
    let mut priced = Vec::new();
    let mut unpriced = Vec::new();
    let mut all = Vec::new();
    for b in billable.entries {
        let e = b.entry.entry;
        let service_name = e.service_id.and_then(|s| services.iter().find(|t| t.id == s)).map(|t| t.name.clone()).unwrap_or_default();
        let run = RunEntry {
            id: e.id,
            date: e.date.clone(),
            minutes: e.minutes,
            user_id: e.user_id,
            user_name: b.entry.user_name.unwrap_or_else(|| format!("#{}", e.user_id)),
            project_id: e.project_id,
            project_name: b.entry.project_name.unwrap_or_default(),
            task_id: e.task_id,
            task_title: b.entry.task_title.unwrap_or_default(),
            service_type_id: e.service_id,
            service_name,
            description: e.description.clone(),
        };
        let q = RateQuery {
            crm_company_id: Some(p.crm_company_id),
            project_id: run.project_id,
            service_type_id: run.service_type_id,
            currency: currency.clone(),
            on: run.date.clone(),
        };
        all.push(run.clone());
        match resolve_rate(&candidates, &q) {
            Some(rate) => priced.push((run, rate.clone())),
            None => unpriced.push(UnpricedEntry {
                id: run.id,
                date: run.date,
                minutes: run.minutes,
                user_name: run.user_name,
                project_name: run.project_name,
                service_name: run.service_name,
                description: run.description,
            }),
        }
    }
    unpriced.sort_by(|a, b| (a.date.as_str(), a.id).cmp(&(b.date.as_str(), b.id)));
    let (tr, fmt) = (crate::i18n::tr_de(), Fmt::new(Locale::De));
    let lines = group_lines(&priced, &p.group, &rounding, spans_projects(&all), |e, by_project| label(&p.group, e, by_project, &tr, &fmt));
    Ok(BillingPreview {
        params: p.clone(),
        currency,
        rounding,
        minutes: lines.iter().map(|l| l.minutes).sum(),
        billed_minutes: lines.iter().map(|l| l.billed_minutes).sum(),
        net_cents: lines.iter().map(|l| l.net_cents).sum(),
        lines,
        unpriced,
    })
}

/// Run it: a draft with the lines, its entries marked billed on it
/// (B9 steps 5–6). All or nothing: if tiny-time refuses, the draft goes
/// again. Only hours `reader` may see are billed; marking them is the
/// stack's call.
pub async fn run(state: &AppState, p: &BillingParams, by: &str, reader: &Reader) -> Outcome<Invoice> {
    let preview = preview(state, p, reader).await?;
    preview.check_create()?;
    let create = CreateInvoice {
        crm_company_id: Some(p.crm_company_id),
        currency: Some(preview.currency.clone()),
        status: "draft".into(),
        ..Default::default()
    };
    let invoice = crate::invoices::create(state, &create).await?;
    let mut draft = crate::invoices::draft_of(&invoice, &[]);
    draft.service_from = Some(p.from.clone());
    draft.service_to = Some(p.to.clone());
    draft.lines = preview
        .lines
        .iter()
        .map(|l| LineInput {
            text: l.text.clone(),
            quantity_milli: l.quantity_milli,
            unit: "h".into(),
            unit_price_cents: l.unit_price_cents,
            tax: "19".into(),
            exemption_reason: String::new(),
            source_kind: TIME_SOURCE.into(),
            source_ids: l.entry_ids.clone(),
            service_type_id: l.service_type_id,
            rate_id: Some(l.rate_id),
        })
        .collect();
    let saved = async {
        draft.validate()?;
        db::save_draft(&state.pool, invoice.id, &draft).await
    }
    .await;
    if let Err(e) = saved {
        crate::invoices::discard(state, invoice.id).await?;
        return Err(e);
    }
    let marked = time().mark_billed(&tiny_time_api::MarkBilled { invoice_id: invoice.id, entry_ids: preview.entry_ids() }).await;
    if let Err(e) = marked {
        crate::invoices::discard(state, invoice.id).await?;
        return Err(time_failed(e));
    }
    tracing::info!(target: "audit", log = "audit", event = "invoice.billing_run", invoice = invoice.id, company = p.crm_company_id,
        project = ?p.project_id, from = %p.from, to = %p.to, entries = preview.entry_ids().len(),
        minutes = preview.billed_minutes, net_cents = preview.net_cents, by = %by);
    Ok(db::get_invoice(&state.pool, invoice.id).await?)
}

/// The time entries a draft's lines bill.
pub fn time_entries(lines: impl IntoIterator<Item = (String, Vec<i64>)>) -> HashSet<i64> {
    lines.into_iter().filter(|(kind, _)| kind == TIME_SOURCE).flat_map(|(_, ids)| ids).collect()
}

/// Before a draft is saved (B27): its lines may drop time entries, which
/// go back to tiny-time, but not take new ones (only a run marks them).
/// The same goes for receipts, which are free once their line is gone.
pub async fn before_save(state: &AppState, invoice: &Invoice, draft: &InvoiceDraft) -> Outcome<()> {
    if invoice.is_credit_note() {
        return Ok(());
    }
    let stored = db::invoice_lines(&state.pool, invoice.id).await?;
    crate::receipt_lines::before_save(&stored, draft)?;
    let old = time_entries(stored.iter().map(|l| (l.source_kind.clone(), parse_ids(&l.source_ids))));
    let new = time_entries(draft.lines.iter().map(|l| (l.source_kind.clone(), l.source_ids.clone())));
    if !new.is_subset(&old) {
        return Err(ValidationError::new("billing-entries-fixed").into());
    }
    let mut gone: Vec<i64> = old.difference(&new).copied().collect();
    if gone.is_empty() {
        return Ok(());
    }
    gone.sort_unstable();
    time().unbill(&tiny_time_api::Unbill { invoice_id: invoice.id, entry_ids: Some(gone) }).await.map_err(time_failed)?;
    Ok(())
}

/// Before a draft is deleted (B9): its hours go back first. If tiny-time
/// can't be reached the draft stays, so no hour is lost.
pub async fn before_delete(state: &AppState, invoice: &Invoice) -> Outcome<()> {
    if invoice.is_credit_note() {
        return Ok(());
    }
    let stored = db::invoice_lines(&state.pool, invoice.id).await?;
    if time_entries(stored.iter().map(|l| (l.source_kind.clone(), parse_ids(&l.source_ids)))).is_empty() {
        return Ok(());
    }
    time().unbill(&tiny_time_api::Unbill { invoice_id: invoice.id, entry_ids: None }).await.map_err(time_failed)?;
    Ok(())
}

fn parse_ids(s: &str) -> Vec<i64> {
    s.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}

/// Delete a draft, its hours given back first. Only a draft goes: one
/// that was issued since `invoice` was read stays (ADR 15).
pub async fn delete_draft(state: &AppState, invoice: &Invoice) -> Outcome<()> {
    invoice.validate_delete()?;
    before_delete(state, invoice).await?;
    if !db::delete_invoice(&state.pool, invoice.id).await? {
        return Err(no_longer_a_draft(state, invoice.id).await);
    }
    Ok(())
}

/// Cancel a draft: like deleting one, its hours go back first and its
/// order is free again, but the row stays as `cancelled`.
pub async fn cancel_draft(state: &AppState, invoice: &Invoice) -> Outcome<()> {
    invoice.validate_delete()?;
    before_delete(state, invoice).await?;
    if !db::cancel_draft(&state.pool, invoice.id).await? {
        return Err(no_longer_a_draft(state, invoice.id).await);
    }
    Ok(())
}

/// A draft left `draft` between being read and being deleted or
/// cancelled: someone issued it at that moment. It stays as it is. Its
/// hours were just given back, so they are marked billed on it again;
/// if tiny-time refuses, that is logged for a person to repair.
async fn no_longer_a_draft(state: &AppState, id: i64) -> Fail {
    let current = match db::get_invoice(&state.pool, id).await {
        Ok(current) => current,
        Err(e) => return e.into(),
    };
    if !current.is_credit_note() && matches!(current.status.as_str(), "sent" | "paid") {
        match db::invoice_lines(&state.pool, id).await {
            Ok(lines) => {
                let mut ids: Vec<i64> =
                    time_entries(lines.iter().map(|l| (l.source_kind.clone(), parse_ids(&l.source_ids)))).into_iter().collect();
                ids.sort_unstable();
                if !ids.is_empty() {
                    if let Err(e) = time().mark_billed(&tiny_time_api::MarkBilled { invoice_id: id, entry_ids: ids.clone() }).await {
                        tracing::error!(target: "audit", log = "audit", event = "invoice.hours_not_rebilled", invoice = id, entries = ?ids,
                            "an invoice was issued while it was being deleted; its hours are unbilled in tiny-time: {e:?}");
                    }
                }
            }
            Err(e) => return e.into(),
        }
    }
    match current.validate_delete() {
        Err(e) => e.into(),
        Ok(()) => Fail::Other(tiny_core::error::AppError::Conflict("the invoice changed; try again".into())),
    }
}
