//! Server-rendered web UI (ADR 79): week, month, events, calendars, an
//! import and the trash. Every form works without JavaScript.

mod booking;
mod calendars;
mod devices;
mod events;
mod feeds;
mod form;
mod import;
mod invitations;
mod outside;
pub(crate) mod text;
mod view;

use askama::Template;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use tiny_calendar_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::i18n::Tr;

use crate::access::Reader;
use crate::i18n::tr;
use crate::{caller, AppState, CallerExt};

pub fn router() -> Router<AppState> {
    // The file, and once more as a form field, where a character can
    // take three.
    let import_limit = DefaultBodyLimit::max(tiny_ical::MAX_FILE_BYTES * 4);
    Router::new()
        .route("/", get(|| async { Redirect::to("/week") }))
        .route("/week", get(view::week))
        .route("/month", get(view::month))
        .route("/shown", post(view::set_shown))
        .route("/events/new", get(events::new_event))
        .route("/events", post(events::create))
        .route("/events/{id}", get(events::show))
        .route("/events/{id}/edit", get(events::edit).post(events::save))
        .route("/events/{id}/reminder", post(events::remind))
        .route("/events/{id}/guests", post(events::invite))
        .route("/events/{id}/link", post(events::link))
        .route("/records", get(events::records))
        .route("/events/{id}/delete", post(events::delete))
        .route("/free", get(view::free))
        .route("/invitations", get(invitations::list))
        .route("/invitations/{id}", get(invitations::show).post(invitations::answer))
        // `crate::invitations::PREFIX`, open to whoever has the address.
        .route("/invitation/{token}", get(invitations::public).post(invitations::answer_public))
        .route("/invitation/{token}/event.ics", get(invitations::file))
        .route("/booking", get(booking::settings).post(booking::save_settings))
        // `crate::booking::PREFIX`, open to everyone.
        .route("/book/{slug}", get(booking::public).post(booking::book))
        .route("/settings", get(invitations::settings).post(invitations::save_settings))
        .route("/settings/privacy", post(invitations::save_privacy))
        .route("/settings/{provider}", get(outside::setup).post(outside::save_setup))
        .route("/outside", get(outside::page).post(outside::add))
        .route("/outside/connect/{provider}", post(outside::connect))
        .route("/outside/callback", get(outside::callback))
        .route("/outside/{id}/refresh", post(outside::refresh))
        .route("/outside/{id}/delete", post(outside::remove))
        .route("/calendars", get(calendars::list).post(calendars::create))
        .route("/calendars/new", get(calendars::new_calendar))
        .route("/calendars/{id}", get(calendars::edit).post(calendars::save))
        .route("/calendars/{id}/delete", post(calendars::delete))
        .route("/calendars/{id}/feed", get(feeds::page).post(feeds::create))
        .route("/calendars/{id}/feed/delete", post(feeds::remove))
        .route("/devices", get(devices::page).post(devices::create))
        .route("/devices/{id}/delete", post(devices::remove))
        // `crate::feeds::PREFIX`, open to whoever has the address.
        .route("/feed/{file}", get(feeds::fetch))
        .route("/import", get(import::page).post(import::preview).layer(import_limit))
        .route("/import/run", post(import::run).layer(import_limit))
        .route("/trash", get(calendars::trash))
        .route("/trash/events/{id}/restore", post(calendars::restore_event))
        .route("/trash/calendars/{id}/restore", post(calendars::restore_calendar))
        .route("/search", get(search_page))
        .route("/static/calendar.js", get(calendar_js))
}

struct HtmlTemplate<T>(T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

const WEEK: &str = "week";
const MONTH: &str = "month";

/// The view a page was opened from, to go back to.
fn view_name(text: &str) -> &'static str {
    if text == MONTH {
        MONTH
    } else {
        WEEK
    }
}

/// People and development without sign-in; other apps use the API.
async fn reader(state: &AppState, c: &CallerExt) -> AppResult<Reader> {
    let r = Reader::new(&state.pool, caller(c)).await?;
    match r.person() {
        Some(_) => Ok(r),
        None => Err(AppError::Unauthorized("authentication required".into())),
    }
}

/// Members make team calendars; guests use what is shared with them.
fn is_member(c: &CallerExt) -> bool {
    caller(c).is_some_and(|c| !c.is_guest())
}

/// What a calendar goes by for the person looking.
pub(crate) fn calendar_label(tr: &Tr, c: &Calendar) -> String {
    match (&c.owner_name, c.own) {
        (_, true) => tr.t("calendar-own"),
        (Some(name), _) => name.clone(),
        _ if c.kind == KIND_TEAM => c.name.clone(),
        _ => tr.t("calendar-colleague"),
    }
}

/// An error that belongs on the form it came from, in words.
fn form_error(e: AppError, tr: &Tr) -> AppResult<String> {
    match e {
        AppError::BadRequestCode { .. } => Ok(e.localized(tr)),
        AppError::Conflict(_) => Ok(tr.t("event-changed-meanwhile")),
        other => Err(other),
    }
}

/// OK, or 422 when there is something to correct.
fn form_status(error: &str) -> StatusCode {
    if error.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    }
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
struct SearchTemplate {
    tr: Tr,
    current: &'static str,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<tiny_ui::search::SearchQuery>,
) -> AppResult<Response> {
    reader(&state, &c).await?;
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    Ok(HtmlTemplate(SearchTemplate { tr: tr(&headers), current: "", q: q.q, results }).into_response())
}

const CALENDAR_JS: &str = include_str!("../../assets/calendar.js");

async fn calendar_js() -> Response {
    ([(axum::http::header::CONTENT_TYPE, "text/javascript; charset=utf-8")], CALENDAR_JS).into_response()
}
