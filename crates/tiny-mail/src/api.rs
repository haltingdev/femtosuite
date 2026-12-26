//! REST API (JSON) mounted under /api/v1 (ADR 77). Everything about
//! domains needs `mail.domains.manage`, and about addresses
//! `mail.addresses.manage`, except one's own (ADR 82).

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use tiny_auth_client::require_capability;
use tiny_core::error::AppResult;
use tiny_core::health::HealthResponse;
use tiny_mail_api::*;

use crate::{addresses, caller, presets, service, AppState, CallerExt};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/commands", get(commands))
        .route("/providers", get(providers))
        .route("/domains", get(list).post(create))
        .route("/domains/{id}", get(show).put(update).delete(remove))
        .route("/domains/{id}/check", post(check))
        .route("/addresses", get(list_addresses).post(create_address))
        .route("/addresses/{address}", get(show_address))
        .route("/addresses/{address}/holder", put(give_address))
        .route("/addresses/{address}/reset", post(reset_address))
        .route("/addresses/{address}/password", post(set_password))
        .route("/addresses/{address}/connect", post(connect_address))
        .route("/addresses/{address}/delete", post(delete_address))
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

/// The caller's name for the audit log, if they may manage addresses.
pub(crate) fn address_manager(c: &CallerExt) -> AppResult<String> {
    let caller = caller(c);
    require_capability(caller, "mail.addresses.manage")?;
    Ok(caller.map(|c| c.label()).unwrap_or_default())
}

/// The signed-in person's id; `None` for the stack and without auth.
pub(crate) fn person(c: &CallerExt) -> Option<i64> {
    match caller(c) {
        Some(tiny_auth_client::Caller::User(u)) => Some(u.id),
        _ => None,
    }
}

/// tiny-mail's slash commands for the search bar (ADR 48).
async fn commands(
    State(state): State<AppState>,
    c: CallerExt,
    Query(params): Query<tiny_core::commands::CommandsParams>,
) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = Vec::new();
    if manager(&c).is_ok() {
        specs.push(C::go("go.domains", "/domains", "nav-domains"));
        specs.push(C::new("domain.new", "/domains/new"));
    }
    if state.provisioner.is_some() && address_manager(&c).is_ok() {
        specs.push(C::go("go.addresses", "/addresses", "nav-addresses"));
        specs.push(C::new("address.new", "/addresses/new"));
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

// ---- Addresses ----

async fn list_addresses(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<AddressList>> {
    address_manager(&c)?;
    Ok(Json(addresses::list(&state).await?))
}

async fn create_address(
    State(state): State<AppState>,
    c: CallerExt,
    Json(input): Json<NewAddress>,
) -> AppResult<(StatusCode, Json<ChangedAddress>)> {
    let by = address_manager(&c)?;
    Ok((StatusCode::CREATED, Json(addresses::create(&state, &input, &by).await?)))
}

/// One's own address, or any for who manages them.
async fn show_address(State(state): State<AppState>, c: CallerExt, Path(address): Path<String>) -> AppResult<Json<Address>> {
    if !addresses::is_mine(&state, &address, person(&c)).await? {
        address_manager(&c)?;
    }
    Ok(Json(addresses::get(&state, &address).await?.0))
}

async fn give_address(
    State(state): State<AppState>,
    c: CallerExt,
    Path(address): Path<String>,
    Json(to): Json<GiveTo>,
) -> AppResult<Json<ChangedAddress>> {
    let by = address_manager(&c)?;
    Ok(Json(addresses::give(&state, &address, &to, &by).await?))
}

async fn reset_address(State(state): State<AppState>, c: CallerExt, Path(address): Path<String>) -> AppResult<Json<ChangedAddress>> {
    let by = address_manager(&c)?;
    Ok(Json(addresses::reset(&state, &address, &by).await?))
}

/// Only for one's own address, admins included.
async fn set_password(
    State(state): State<AppState>,
    c: CallerExt,
    Path(address): Path<String>,
) -> AppResult<impl axum::response::IntoResponse> {
    let new = addresses::set_password(&state, &address, person(&c)).await?;
    Ok(([(axum::http::header::CACHE_CONTROL, "no-store")], Json(new)))
}

async fn connect_address(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(address): Path<String>,
) -> AppResult<Json<Address>> {
    let by = address_manager(&c)?;
    let token = tiny_core::web::session_token(&headers);
    Ok(Json(addresses::connect(&state, &address, token.as_deref(), &by).await?))
}

async fn delete_address(
    State(state): State<AppState>,
    c: CallerExt,
    Path(address): Path<String>,
    Json(input): Json<DeleteAddress>,
) -> AppResult<StatusCode> {
    let by = address_manager(&c)?;
    addresses::delete(&state, &address, &input.confirm, &by).await?;
    Ok(StatusCode::NO_CONTENT)
}
