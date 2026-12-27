//! Subscribing to a calendar: the page with the address, and what
//! programs fetch there (ADR 83).

use askama::Template;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use jiff::Timestamp;
use tiny_calendar_api::*;
use tiny_core::error::AppResult;
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;

use super::{calendar_label, reader, HtmlTemplate};
use crate::access::Level;
use crate::i18n::tr;
use crate::{caller, feeds, service, AppState, CallerExt};

#[derive(Template)]
#[template(path = "feed.html")]
struct FeedTemplate {
    tr: Tr,
    current: &'static str,
    id: i64,
    label: String,
    /// What the address gives away, in words.
    contents: String,
    exists: bool,
    created: String,
    /// Empty when no program has fetched it.
    used: String,
    /// Only right after it was made.
    url: String,
    /// The same for a link that opens the calendar program.
    app_url: String,
}

async fn feed_page(state: &AppState, c: &CallerExt, headers: &HeaderMap, id: i64, made: Option<Feed>) -> AppResult<Response> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let r = reader(state, c).await?;
    r.require(id, Level::Busy)?;
    let all = service::calendars(state, caller(c)).await?;
    let calendar = all.into_iter().find(|c| c.id == id).ok_or_else(crate::access::calendar_not_found)?;
    let contents = match calendar.access.as_str() {
        _ if calendar.own => tr.t("feed-contents-own"),
        SHARE_BUSY => tr.t("feed-contents-busy"),
        _ => tr.t("feed-contents-read"),
    };
    let feed = match made {
        Some(feed) => Some(feed),
        None => r.feed_info(id).await?,
    };
    let url = feed.as_ref().and_then(|f| f.url.clone()).unwrap_or_default();
    let page = FeedTemplate {
        current: "calendars",
        id,
        label: calendar_label(&tr, &calendar),
        contents,
        exists: feed.is_some(),
        created: feed.as_ref().map(|f| fmt.datetime(&f.created_at)).unwrap_or_default(),
        used: feed.as_ref().and_then(|f| f.used_at.as_deref()).map(|at| fmt.datetime(at)).unwrap_or_default(),
        app_url: url.split_once("://").map(|(_, rest)| format!("webcal://{rest}")).unwrap_or_default(),
        url,
        tr,
    };
    // The address must not come back from a cache.
    Ok(([(header::CACHE_CONTROL, "no-store")], HtmlTemplate(page)).into_response())
}

pub async fn page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    feed_page(&state, &c, &headers, id, None).await
}

pub async fn create(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    reader(&state, &c).await?;
    let made = feeds::create(&state, caller(&c), id).await?;
    feed_page(&state, &c, &headers, id, Some(made)).await
}

pub async fn remove(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    reader(&state, &c).await?;
    feeds::remove(&state, caller(&c), id).await?;
    Ok(Redirect::to(&format!("/calendars/{id}/feed")))
}

/// What a calendar program gets. Nobody is signed in here.
pub async fn fetch(State(state): State<AppState>, headers: HeaderMap, Path(file): Path<String>) -> AppResult<Response> {
    let token = file.strip_suffix(".ics").unwrap_or(&file);
    let text = feeds::fetch(&state, token, Timestamp::now()).await?;
    let etag = format!("\"{}\"", fundament_auth::token::hash(&text));
    let known = headers.get_all(header::IF_NONE_MATCH).iter().filter_map(|v| v.to_str().ok()).any(|v| v.contains(&etag));
    let head = [
        (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
        (header::CACHE_CONTROL, "private, no-cache"),
        (header::HeaderName::from_static("x-robots-tag"), "noindex"),
        (header::ETAG, etag.as_str()),
    ];
    Ok(if known { (StatusCode::NOT_MODIFIED, head).into_response() } else { (head, text).into_response() })
}
