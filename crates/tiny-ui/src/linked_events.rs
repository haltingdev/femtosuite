//! "Events": what is in tiny-calendar about a record (plan calendar.md,
//! step 2, ADR 94). The pages of contacts, deals and projects load it
//! lazily, like "In the wiki":
//!
//! ```html
//! <div hx-get="/web/linked-events?target=crm:contact:12" hx-trigger="load" hx-swap="outerHTML"></div>
//! ```
//!
//! tiny-calendar is asked as the signed-in user, so only events they may
//! read there show here. Nothing is shown when it is down, or when there
//! is no event and the user has no calendar to add one to.

use askama::Template;
use axum::extract::Query;
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Response};
use tiny_calendar_api::{LinkTarget, LinkedEvents, Record};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::{resolve_locale, Tr};
use tiny_core::web::{session_token, urlencode};

struct Row {
    url: String,
    title: String,
    when: String,
    place: String,
    repeating: bool,
    over: bool,
}

#[derive(Template)]
#[template(path = "linked_events.html")]
struct LinkedEventsTemplate {
    tr: Tr,
    rows: Vec<Row>,
    /// Empty: the user can't add one.
    add_url: String,
}

/// Mounted by [`crate::suite_signed_in_routes`] at `/web/linked-events`.
pub async fn linked_events(headers: HeaderMap, Query(query): Query<LinkTarget>) -> Response {
    let nothing = || Html(String::new()).into_response();
    let Ok(record) = Record::parse(&query.target) else { return nothing() };
    let Some(app) = tiny_core::config::visible_apps().into_iter().find(|a| a.id == "calendar") else { return nothing() };
    let target = urlencode(&record.to_string());
    let path = format!("/api/v1/linked?target={target}");
    let Ok(Some(linked)) = crate::search::ask::<LinkedEvents>(&app.url, &path, session_token(&headers).as_deref()).await else {
        return nothing();
    };
    if linked.events.is_empty() && !linked.can_add {
        return nothing();
    }
    let fmt = Fmt::from_headers(&headers);
    let rows = linked.events.into_iter().map(|e| Row {
        url: format!("{}{}", app.public_url, e.path),
        when: if e.time.all_day { fmt.date(&e.time.start) } else { fmt.datetime(&e.starts_at) },
        title: e.title,
        place: e.location,
        repeating: e.repeating,
        over: e.over,
    });
    let page = LinkedEventsTemplate {
        rows: rows.collect(),
        add_url: if linked.can_add { format!("{}/events/new?link={target}", app.public_url) } else { String::new() },
        tr: crate::suite_tr(resolve_locale(&headers)),
    };
    crate::search::render(page)
}
