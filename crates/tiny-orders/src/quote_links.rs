//! What a quote does in other apps (plan quotes.md, step 3, ADR 64):
//! its deal in tiny-crm moves on, an accepted one becomes a project in
//! tiny-projects, and tiny-time says whether that project's hours are
//! billed already. Changes happen as the signed-in user, so their
//! rights there apply (ADR 37).

use std::time::Duration;

use sqlx::SqlitePool;
use tiny_core::http::ApiError;
use tiny_crm_client::api::SetDealStage;
use tiny_orders_api::*;
use tiny_projects_client::api::CreateProject;
use tiny_projects_client::TinyProjectsClient;

use crate::invoices::Outcome;
use crate::{quotes, AppState};

/// Move the quote's deal on (Q10): to `proposal` for an open quote that
/// was sent, to `won` for an accepted one. `Some(false)` if tiny-crm
/// didn't take it; `None` if there was nothing to change, also because
/// the deal is further along already or the org doesn't use deals.
pub async fn follow_deal(state: &AppState, token: Option<String>, quote: &Quote, by: &str) -> Option<bool> {
    let deal = quote.crm_deal_id.filter(|_| tiny_core::features::on("crm.deals"))?;
    let input = match quote.status.as_str() {
        "open" => SetDealStage { stage: "proposal".into(), only_from: vec!["lead".into(), "qualified".into(), "proposal".into()] },
        "accepted" => SetDealStage { stage: "won".into(), only_from: vec![] },
        _ => return None,
    };
    match state.crm.as_user(token).set_deal_stage(deal, &input).await {
        Ok(d) if d.stage == input.stage => {
            tracing::info!(target: "audit", log = "audit", event = "quote.deal_updated", quote = quote.id, number = %quote.display_number(),
                deal, stage = %input.stage, by = %by);
            Some(true)
        }
        Ok(_) => None,
        Err(e) => {
            tracing::warn!("deal {deal} of quote {} was not changed: {e}", quote.id);
            Some(false)
        }
    }
}

// ---- The project ----

/// tiny-projects as this user, or as the stack without one.
fn projects(token: Option<String>, timeout: Duration) -> TinyProjectsClient {
    let url = tiny_core::config::service_url("TINY_PROJECTS_URL", "http://127.0.0.1:3001");
    let client = TinyProjectsClient::with_timeout(url, timeout);
    match (token, tiny_core::config::stack_secret_from_env()) {
        (Some(t), _) => client.with_user_token(t),
        (None, Some(secret)) => client.with_stack_secret(secret),
        (None, None) => client,
    }
}

/// The project made from this quote, whichever version has it.
pub async fn project_of(pool: &SqlitePool, quote: &Quote) -> Result<Option<i64>, sqlx::Error> {
    if quote.project_id.is_some() {
        return Ok(quote.project_id);
    }
    sqlx::query_scalar("SELECT project_id FROM quotes WHERE number = ?1 AND project_id IS NOT NULL LIMIT 1")
        .bind(&quote.number)
        .fetch_optional(pool)
        .await
}

/// Create a project from an accepted quote (Q9): its name, customer,
/// and its hours as the budget. One per quote. `description` is in the
/// person's language.
pub async fn create_project(state: &AppState, token: Option<String>, id: i64, description: &str, by: &str) -> Outcome<Quote> {
    // The project is created in another app before it can be noted here.
    // One at a time, so two clicks don't create two.
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = ONE_AT_A_TIME.lock().await;
    let quote = quotes::get(&state.pool, id).await?;
    quote.validate_project()?;
    if project_of(&state.pool, &quote).await?.is_some() {
        return Err(ValidationError::new("quote-has-project").into());
    }
    let input = CreateProject {
        name: if quote.title.trim().is_empty() { quote.display_number() } else { quote.title.trim().to_string() },
        description: description.to_string(),
        crm_company_id: quote.crm_company_id,
        budget_minutes: hour_budget(&quotes::lines(&state.pool, id).await?),
    };
    // Patient: giving up on a slow answer could leave a project behind
    // that nobody knows about here.
    let project = projects(token, Duration::from_secs(20)).create_project(&input).await.map_err(|e| {
        tracing::warn!("no project for quote {id}: {e}");
        ValidationError::new(match e {
            ApiError::Status { status: 401 | 403, .. } => "quote-project-forbidden",
            _ => "quote-project-failed",
        })
    })?;
    sqlx::query("UPDATE quotes SET project_id = ?1 WHERE id = ?2").bind(project.id).bind(id).execute(&state.pool).await?;
    tracing::info!(target: "audit", log = "audit", event = "quote.project_created", quote = id, number = %quote.display_number(), project = project.id, by = %by);
    Ok(quotes::get(&state.pool, id).await?)
}

/// A project's name, if this user may see it and tiny-projects answers.
pub async fn project_name(token: Option<String>, project: i64) -> Option<String> {
    projects(token, Duration::from_secs(2)).get_project(project).await.ok().map(|p| p.name)
}

/// Billable minutes booked on a project, billed or not: they go or went
/// out through a billing run. `None` when tiny-time can't say.
pub async fn billable_minutes(project: i64) -> Option<i64> {
    let params = tiny_time_api::HoursParams { project_id: Some(project), crm_company_id: None };
    match tokio::time::timeout(Duration::from_secs(2), crate::billing::time().hours(&params)).await {
        Ok(Ok(h)) => Some(h.billable_minutes),
        Ok(Err(e)) => {
            tracing::warn!("tiny-time didn't tell the hours of project {project}: {e}");
            None
        }
        Err(_) => {
            tracing::warn!("tiny-time didn't tell the hours of project {project} in time");
            None
        }
    }
}
