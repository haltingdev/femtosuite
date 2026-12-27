//! REST API (JSON) mounted under /api/v1 (ADR 79). Who may do what is
//! decided in `access` and `service`.

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use tiny_calendar_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::{display_tz, Fmt};
use tiny_core::health::HealthResponse;
use tiny_core::search::{SearchParams, SearchResponse};

use crate::access::Reader;
use crate::{caller, invitations, service, AppState, CallerExt};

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
        .route("/events/{id}/guests", post(invite))
        .route("/events/{id}/guests/{guest}", delete(uninvite))
        .route("/invitations", get(list_invitations))
        .route("/invitations/reply", post(reply_by_mail))
        .route("/invitations/{id}", get(show_invitation).put(answer_invitation))
        .route("/outside", get(list_outside).post(add_outside))
        .route("/outside/{id}", delete(remove_outside))
        .route("/outside/{id}/refresh", post(refresh_outside))
        .route("/integrations/{id}", get(integration_state))
        .route("/booking-page", get(booking_page).put(save_booking_page))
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

// ---- Calendars people keep elsewhere ----

async fn list_outside(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<OutsideCalendar>>> {
    Ok(Json(crate::outside::list(&reader(&state, &c).await?).await?))
}

async fn add_outside(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Json(input): Json<NewOutsideCalendar>,
) -> AppResult<(StatusCode, Json<OutsideCalendar>)> {
    let r = reader(&state, &c).await?;
    Ok((StatusCode::CREATED, Json(crate::outside::add_address(&state, &r, caller(&c), &input, &display_tz(&headers)).await?)))
}

async fn refresh_outside(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Json<OutsideCalendar>> {
    Ok(Json(crate::outside::refresh(&state, &reader(&state, &c).await?, id, &display_tz(&headers)).await?))
}

async fn remove_outside(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    crate::outside::remove(&state, &reader(&state, &c).await?, caller(&c), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// How one of this app's integrations stands, for tiny-auth's overview.
/// Says nothing about people or their calendars.
async fn integration_state(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<tiny_core::integrations::SetupState>> {
    let answer = crate::outside::accounts::state_of(&state, &id).await?;
    answer.map(Json).ok_or_else(|| AppError::NotFound(format!("integration {id}")))
}

// ---- Booking page ----

async fn booking_page(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<BookingPage>> {
    Ok(Json(crate::booking::page_of(&state, &reader(&state, &c).await?, caller(&c)).await?))
}

async fn save_booking_page(State(state): State<AppState>, c: CallerExt, Json(input): Json<BookingPage>) -> AppResult<Json<BookingPage>> {
    let r = reader(&state, &c).await?;
    crate::booking::save_page(&state, &r, caller(&c), &input).await?;
    Ok(Json(crate::booking::page_of(&state, &r, caller(&c)).await?))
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
    Ok(Json(named(&state, service::event(&reader(&state, &c).await?, id).await?).await))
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

// ---- The rest of the suite (ADR 94) ----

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

// ---- Invitations (ADR 93) ----

async fn named(state: &AppState, mut event: Event) -> Event {
    invitations::name_guests(state, &mut event.guests).await;
    event
}

async fn invite(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>, Json(input): Json<Invite>) -> AppResult<Json<Event>> {
    let event = invitations::invite(&state, &reader(&state, &c).await?, caller(&c), id, &input).await?;
    Ok(Json(named(&state, event).await))
}

async fn uninvite(State(state): State<AppState>, c: CallerExt, Path((id, guest)): Path<(i64, i64)>) -> AppResult<StatusCode> {
    invitations::uninvite(&state, &reader(&state, &c).await?, caller(&c), id, guest).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_invitations(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Json<Vec<Invitation>>> {
    Ok(Json(invitations::list(&state, &reader(&state, &c).await?, &display_tz(&headers)).await?))
}

async fn show_invitation(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Json<Invitation>> {
    Ok(Json(invitations::show(&state, &reader(&state, &c).await?, id, &display_tz(&headers)).await?))
}

async fn answer_invitation(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<InvitationAnswer>,
) -> AppResult<Json<Invitation>> {
    let r = reader(&state, &c).await?;
    invitations::answer(&state, &r, id, &input.answer, input.occurrence.as_deref()).await?;
    Ok(Json(invitations::show(&state, &r, id, &display_tz(&headers)).await?))
}

/// An answer that came by mail; the stack's apps only.
async fn reply_by_mail(State(state): State<AppState>, c: CallerExt, Json(input): Json<InvitationReply>) -> AppResult<Json<ReplyTaken>> {
    Ok(Json(invitations::reply(&state, caller(&c), &input).await?))
}
