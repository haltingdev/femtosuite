//! REST API (JSON) mounted under /api/v1 (ADR 79). Who may do what is
//! decided in `access` and `service`.

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use tiny_calendar_api::*;
use tiny_core::error::AppResult;
use tiny_core::fmt::display_tz;
use tiny_core::health::HealthResponse;

use crate::access::Reader;
use crate::{caller, service, AppState, CallerExt};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/calendars", get(list_calendars).post(create_calendar))
        .route("/calendars/{id}", get(show_calendar).put(update_calendar).delete(delete_calendar))
        .route("/calendars/{id}/access", put(set_access))
        .route("/entries", get(entries))
        .route("/events", post(create_event))
        .route("/events/{id}", get(show_event).put(update_event).delete(delete_event))
        .route("/events/{id}/occurrences/{occurrence}", get(show_occurrence))
        .route("/events/{id}/ics", get(source))
        .route("/trash", get(trash))
        .route("/trash/calendars/{id}/restore", post(restore_calendar))
        .route("/trash/events/{id}/restore", post(restore_event))
}

async fn reader(state: &AppState, c: &CallerExt) -> AppResult<Reader> {
    Ok(Reader::new(&state.pool, caller(c)).await?)
}

async fn health(draining: tiny_core::serve::Draining) -> impl IntoResponse {
    HealthResponse::answer("tiny-calendar", draining)
}

// ---- Calendars ----

async fn list_calendars(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<Calendar>>> {
    Ok(Json(service::calendars(&state, caller(&c)).await?))
}

async fn show_calendar(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Calendar>> {
    Ok(Json(reader(&state, &c).await?.calendar(id)?))
}

async fn create_calendar(
    State(state): State<AppState>,
    c: CallerExt,
    Json(input): Json<NewCalendar>,
) -> AppResult<(StatusCode, Json<Calendar>)> {
    Ok((StatusCode::CREATED, Json(service::create_calendar(&state, caller(&c), &input).await?)))
}

async fn update_calendar(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<CalendarInput>,
) -> AppResult<Json<Calendar>> {
    Ok(Json(service::update_calendar(&state, caller(&c), id, &input).await?))
}

async fn set_access(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<CalendarAccess>,
) -> AppResult<Json<Calendar>> {
    Ok(Json(service::set_access(&state, caller(&c), id, &input).await?))
}

async fn delete_calendar(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    service::delete_calendar(&state, caller(&c), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Events ----

async fn entries(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(params): Query<EntriesParams>,
) -> AppResult<Json<Vec<Entry>>> {
    Ok(Json(service::entries(&reader(&state, &c).await?, &params, display_tz(&headers)).await?))
}

async fn create_event(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Json(input): Json<NewEvent>,
) -> AppResult<(StatusCode, Json<Event>)> {
    let r = reader(&state, &c).await?;
    Ok((StatusCode::CREATED, Json(service::create_event(&state, &r, &input, &display_tz(&headers)).await?)))
}

async fn show_event(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Event>> {
    Ok(Json(service::event(&reader(&state, &c).await?, id).await?))
}

async fn show_occurrence(
    State(state): State<AppState>,
    c: CallerExt,
    Path((id, occurrence)): Path<(i64, String)>,
) -> AppResult<Json<Event>> {
    Ok(Json(service::occurrence(&reader(&state, &c).await?, id, &occurrence).await?))
}

async fn update_event(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(change): Json<EventChange>,
) -> AppResult<Json<Event>> {
    let r = reader(&state, &c).await?;
    Ok(Json(service::update_event(&state, &r, id, &change, &display_tz(&headers)).await?))
}

async fn delete_event(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Query(target): Query<Target>,
) -> AppResult<StatusCode> {
    service::delete_event(&state, &reader(&state, &c).await?, id, &target).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn source(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<impl IntoResponse> {
    let ics = service::source(&reader(&state, &c).await?, id).await?;
    let headers = [
        (header::CONTENT_TYPE, "text/calendar; charset=utf-8".to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"event-{id}.ics\"")),
    ];
    Ok((headers, ics))
}

// ---- Trash ----

async fn trash(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Trash>> {
    Ok(Json(reader(&state, &c).await?.trash().await?))
}

async fn restore_calendar(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Calendar>> {
    Ok(Json(service::restore_calendar(&state, caller(&c), id).await?))
}

async fn restore_event(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Event>> {
    Ok(Json(service::restore_event(&state, &reader(&state, &c).await?, id).await?))
}
