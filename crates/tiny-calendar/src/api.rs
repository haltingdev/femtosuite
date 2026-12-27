//! REST API (JSON) mounted under /api/v1 (ADR 79). Who may do what is
//! decided in `access` and `service`.

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use tiny_calendar_api::*;
use tiny_core::error::AppResult;
use tiny_core::fmt::{display_tz, Fmt};
use tiny_core::health::HealthResponse;
use tiny_core::search::{SearchParams, SearchResponse};

use crate::access::Reader;
use crate::{caller, service, AppState, CallerExt};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/commands", get(commands))
        .route("/calendars", get(list_calendars).post(create_calendar))
        .route("/calendars/{id}", get(show_calendar).put(update_calendar).delete(delete_calendar))
        .route("/calendars/{id}/access", put(set_access))
        .route("/calendars/{id}/feed", get(show_feed).post(create_feed).delete(remove_feed))
        .route("/entries", get(entries))
        .route("/events", post(create_event))
        .route("/events/{id}", get(show_event).put(update_event).delete(delete_event))
        .route("/events/{id}/occurrences/{occurrence}", get(show_occurrence))
        .route("/events/{id}/ics", get(source))
        .route("/events/{id}/reminder", put(set_reminder))
        .route("/events/{id}/links", post(add_link).delete(remove_link))
        .route("/linked", get(linked))
        .route("/search", get(search))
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

/// tiny-calendar's slash commands for the search bar (ADR 48).
async fn commands(c: CallerExt, Query(params): Query<tiny_core::commands::CommandsParams>) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = Vec::new();
    if caller(&c).is_some_and(|c| !c.is_guest()) {
        specs.push(C::new("event.new", "/events/new").with_title());
        specs.push(C::go("go.import", "/import", "nav-import"));
    }
    if caller(&c).is_some() {
        specs.push(C::go("go.week", "/week", "nav-calendar"));
        specs.push(C::go("go.calendars", "/calendars", "nav-calendars"));
        specs.push(C::go("go.trash", "/trash", "nav-trash"));
    }
    Json(tiny_ui::command_list(
        "calendar",
        &[("en", crate::i18n::CALENDAR_FTL_EN), ("de", crate::i18n::CALENDAR_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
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

/// The person's own subscription, or `null`.
async fn show_feed(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Option<Feed>>> {
    Ok(Json(reader(&state, &c).await?.feed_info(id).await?))
}

async fn create_feed(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<(StatusCode, Json<Feed>)> {
    Ok((StatusCode::CREATED, Json(crate::feeds::create(&state, caller(&c), id).await?)))
}

async fn remove_feed(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    crate::feeds::remove(&state, caller(&c), id).await?;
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

async fn set_reminder(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<Reminder>,
) -> AppResult<Json<Reminder>> {
    Ok(Json(service::set_reminder(&state, &reader(&state, &c).await?, id, &input).await?))
}

async fn source(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<impl IntoResponse> {
    let ics = service::source(&reader(&state, &c).await?, id).await?;
    let headers = [
        (header::CONTENT_TYPE, "text/calendar; charset=utf-8".to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"event-{id}.ics\"")),
    ];
    Ok((headers, ics))
}

// ---- The rest of the suite (ADR 82) ----

async fn add_link(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<LinkTarget>,
) -> AppResult<StatusCode> {
    service::set_link(&state, &reader(&state, &c).await?, id, &input.target, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_link(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Query(input): Query<LinkTarget>,
) -> AppResult<StatusCode> {
    service::set_link(&state, &reader(&state, &c).await?, id, &input.target, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn linked(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(input): Query<LinkTarget>,
) -> AppResult<Json<LinkedEvents>> {
    let record = Record::parse(&input.target).map_err(crate::i18n::validation_err)?;
    Ok(Json(reader(&state, &c).await?.linked(&record, jiff::Timestamp::now(), &display_tz(&headers)).await?))
}

pub(crate) async fn search_events(r: &Reader, headers: &HeaderMap, params: &SearchParams) -> AppResult<SearchResponse> {
    let hits = r.search(params, &Fmt::from_headers(headers), &display_tz(headers)).await?;
    Ok(SearchResponse { app: "calendar".into(), hits })
}

async fn search(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(params): Query<SearchParams>,
) -> AppResult<Json<SearchResponse>> {
    Ok(Json(search_events(&reader(&state, &c).await?, &headers, &params).await?))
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
