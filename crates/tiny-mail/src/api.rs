//! REST API (JSON) mounted under /api/v1 (ADR 77). Everything about
//! domains needs `mail.domains.manage`.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use tiny_auth_client::require_capability;
use tiny_core::error::AppResult;
use tiny_core::health::HealthResponse;
use tiny_mail_api::*;

use crate::{caller, presets, service, AppState, CallerExt};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/commands", get(commands))
        .route("/providers", get(providers))
        .route("/domains", get(list).post(create))
        .route("/domains/{id}", get(show).put(update).delete(remove))
        .route("/domains/{id}/check", post(check))
}

async fn health(draining: tiny_core::serve::Draining) -> impl axum::response::IntoResponse {
    HealthResponse::answer("tiny-mail", draining)
}

/// The caller's name for the audit log, if they may set up domains.
pub(crate) fn manager(c: &CallerExt) -> AppResult<String> {
    let caller = caller(c);
    require_capability(caller, "mail.domains.manage")?;
    Ok(caller.map(|c| c.label()).unwrap_or_default())
}

/// tiny-mail's slash commands for the search bar (ADR 48).
async fn commands(c: CallerExt, Query(params): Query<tiny_core::commands::CommandsParams>) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = Vec::new();
    if manager(&c).is_ok() {
        specs.push(C::go("go.domains", "/domains", "nav-domains"));
        specs.push(C::new("domain.new", "/domains/new"));
    }
    Json(tiny_ui::command_list(
        "mail",
        &[("en", crate::i18n::MAIL_FTL_EN), ("de", crate::i18n::MAIL_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
}

async fn providers(c: CallerExt) -> AppResult<Json<Vec<Provider>>> {
    manager(&c)?;
    Ok(Json(presets::list()))
}

async fn list(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<Domain>>> {
    manager(&c)?;
    Ok(Json(service::list(&state).await?))
}

async fn show(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Domain>> {
    manager(&c)?;
    Ok(Json(service::get(&state, id).await?))
}

async fn create(State(state): State<AppState>, c: CallerExt, Json(input): Json<NewDomain>) -> AppResult<(StatusCode, Json<Domain>)> {
    let by = manager(&c)?;
    Ok((StatusCode::CREATED, Json(service::create(&state, &input, &by).await?)))
}

async fn update(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>, Json(setup): Json<Setup>) -> AppResult<Json<Domain>> {
    let by = manager(&c)?;
    Ok(Json(service::update(&state, id, &setup, &by).await?))
}

async fn remove(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    let by = manager(&c)?;
    service::delete(&state, id, &by).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn check(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Domain>> {
    manager(&c)?;
    Ok(Json(service::check(&state, id, jiff::Timestamp::now()).await?))
}
