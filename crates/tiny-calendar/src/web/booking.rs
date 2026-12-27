//! Booking pages (ADR 96): the settings of one's own, and the page someone
//! outside chooses a time on.

use std::collections::HashMap;
use std::time::Instant;

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderName, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use serde::Deserialize;
use tiny_calendar_api::*;
use tiny_core::client_addr::ClientAddr;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::parse_time_zone;
use tiny_core::i18n::Tr;
use tiny_core::web::urlencode;

use super::events::zones;
use super::text::WEEKDAYS;
use super::{form_error, form_status, reader, text, HtmlTemplate};
use crate::booking::{self, Act, Open};
use crate::i18n::tr;
use crate::{caller, db, invitations, AppState, CallerExt};

// ---- One's own page ----

struct Choice {
    value: i64,
    label: String,
    selected: bool,
}

/// A span of time in words, in the largest unit that fits.
fn span(tr: &Tr, minutes: i64) -> String {
    match minutes {
        0 => tr.t("booking-none"),
        m if m % (24 * 60) == 0 => tr.t_var("booking-days", "count", m / (24 * 60)),
        m if m % 60 == 0 => tr.t_var("booking-hours", "count", m / 60),
        m => tr.t_var("booking-minutes", "count", m),
    }
}

fn choices(tr: &Tr, all: &[i64], unit: i64, chosen: i64) -> Vec<Choice> {
    all.iter().map(|v| Choice { value: *v, label: span(tr, v * unit), selected: *v == chosen }).collect()
}

struct DayRow {
    number: i64,
    name: String,
    starts: String,
    ends: String,
}

#[derive(Template)]
#[template(path = "booking_settings.html")]
struct SettingsTemplate {
    tr: Tr,
    current: &'static str,
    page: BookingPage,
    /// What comes before the part of the address one can choose.
    base: String,
    url: String,
    lengths: Vec<Choice>,
    buffers: Vec<Choice>,
    notices: Vec<Choice>,
    ahead: Vec<Choice>,
    days: Vec<DayRow>,
    zone: String,
    has_crm: bool,
    no_mailbox: bool,
    saved: bool,
    error: String,
}

async fn settings_page(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    page: BookingPage,
    saved: bool,
    error: String,
) -> AppResult<Response> {
    let tr = tr(headers);
    let mut conn = state.pool.acquire().await?;
    let no_mailbox = db::send_mailbox(&mut conn).await?.is_none();
    drop(conn);
    // The clock the hours are read by, which is the person's own and not
    // that of this browser.
    let zone = match caller(c) {
        Some(tiny_auth_client::Caller::User(u)) => u.time_zone.as_deref().and_then(parse_time_zone),
        _ => None,
    };
    let zone = zone.unwrap_or_else(tiny_core::fmt::tz).iana_name().unwrap_or("UTC").to_string();
    let day = |(i, code): (usize, &&str)| {
        let number = i as i64 + 1;
        let hours = page.hours.iter().find(|h| h.weekday == number).cloned().unwrap_or_default();
        DayRow { number, name: tr.t(&format!("weekday-{code}")), starts: hours.starts, ends: hours.ends }
    };
    let template = SettingsTemplate {
        current: "calendars",
        base: format!("{}{}", crate::public_url(), booking::PREFIX),
        url: page.url.clone().filter(|_| page.enabled && error.is_empty()).unwrap_or_default(),
        lengths: choices(&tr, BOOKING_LENGTHS, 1, page.minutes),
        buffers: choices(&tr, BOOKING_BUFFERS, 1, page.buffer_minutes),
        notices: choices(&tr, BOOKING_NOTICES, 60, page.notice_hours),
        ahead: choices(&tr, BOOKING_DAYS_AHEAD, 24 * 60, page.days_ahead),
        days: WEEKDAYS.iter().enumerate().map(day).collect(),
        zone,
        has_crm: tiny_core::features::on("crm") && state.apps.iter().any(|a| a.id == "crm"),
        no_mailbox,
        saved,
        page,
        tr,
        error,
    };
    Ok((form_status(&template.error), HtmlTemplate(template)).into_response())
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SavedQuery {
    done: String,
}

pub async fn settings(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<SavedQuery>) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    let page = booking::page_of(&state, &r, caller(&c)).await?;
    settings_page(&state, &c, &headers, page, !q.done.is_empty(), String::new()).await
}

pub async fn save_settings(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    let get = |name: &str| form.get(name).map(|v| v.trim().to_string()).unwrap_or_default();
    let number = |name: &str| get(name).parse().unwrap_or(-1);
    let hours = (1..=7).map(|n| BookingHours { weekday: n, starts: get(&format!("starts_{n}")), ends: get(&format!("ends_{n}")) });
    let page = BookingPage {
        enabled: form.contains_key("enabled"),
        slug: get("slug"),
        title: get("title"),
        intro: get("intro").replace("\r\n", "\n"),
        location: get("location"),
        minutes: number("minutes"),
        buffer_minutes: number("buffer_minutes"),
        notice_hours: number("notice_hours"),
        days_ahead: number("days_ahead"),
        make_contact: form.contains_key("make_contact"),
        hours: hours.filter(|h| !h.starts.is_empty() || !h.ends.is_empty()).collect(),
        url: None,
    };
    match booking::save_page(&state, &r, caller(&c), &page).await {
        Ok(()) => Ok(Redirect::to("/booking?done=1").into_response()),
        Err(e) => {
            let error = form_error(e, &tr(&headers))?;
            settings_page(&state, &c, &headers, page, false, error).await
        }
    }
}

// ---- Without signing in ----

/// Days shown at a time.
const DAYS: usize = 5;

const HEAD: [(HeaderName, &str); 3] =
    [(header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer"), (HeaderName::from_static("x-robots-tag"), "noindex")];

struct Day {
    name: String,
    times: Vec<Time>,
}

struct Time {
    /// The start as an instant.
    at: String,
    label: String,
}

/// The time that is chosen, and what was filled in.
struct Chosen {
    at: String,
    /// Its day, to go back to.
    day: String,
    when: String,
    name: String,
    email: String,
    message: String,
}

#[derive(Template)]
#[template(path = "booking_public.html")]
struct PublicTemplate {
    tr: Tr,
    slug: String,
    title: String,
    owner: String,
    intro: String,
    length: String,
    privacy_url: String,
    zone: String,
    /// As a part of an address.
    zone_param: String,
    zones: &'static [String],
    days: Vec<Day>,
    /// Shown from here on; empty from the start.
    from: String,
    /// Where the next days begin; empty if these are the last.
    later: String,
    chosen: Option<Chosen>,
    error: String,
}

/// Instead of the page, in a sentence.
#[derive(Template)]
#[template(path = "booking_closed.html")]
pub(super) struct ClosedTemplate {
    pub tr: Tr,
    pub title: String,
    pub text: String,
}

fn closed(tr: Tr, status: StatusCode, key: &str) -> Response {
    let text = tr.t(key);
    (status, HEAD, HtmlTemplate(ClosedTemplate { title: tr.t("booking-closed"), tr, text })).into_response()
}

fn too_often(tr: Tr) -> Response {
    let mut res = closed(tr, StatusCode::TOO_MANY_REQUESTS, "booking-too-often");
    res.headers_mut().insert(header::RETRY_AFTER, header::HeaderValue::from_static("600"));
    res
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PublicQuery {
    /// The first day to show.
    from: String,
    /// The clock the visitor wants the times on.
    zone: String,
    /// The time they chose.
    at: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct BookForm {
    at: String,
    zone: String,
    name: String,
    email: String,
    message: String,
    /// Hidden from people, so only programs fill it in.
    website: String,
}

/// The page with the free times, or with the form for a chosen one.
async fn page(state: &AppState, tr: Tr, slug: String, open: Open, q: PublicQuery, form: BookForm, error: String) -> AppResult<Response> {
    let now = Timestamp::now();
    let asked = Some(q.zone.as_str()).filter(|z| z.len() < 60).and_then(parse_time_zone);
    let zone: TimeZone = asked.unwrap_or_else(|| open.owner.zone.clone());
    let free = open.free(state, now).await?;
    // Someone took the chosen time: the other times of that day are next.
    let missed = q.at.parse::<Timestamp>().ok().filter(|at| !free.iter().any(|(start, _)| start == at));
    let missed = missed.map(|at| zone.to_datetime(at).date()).filter(|d| free.iter().any(|(s, _)| zone.to_datetime(*s).date() >= *d));
    let from = q.from.parse::<Date>().ok().or(missed);
    let mut error = error;
    let chosen = q.at.parse::<Timestamp>().ok().and_then(|at| {
        let found = free.iter().find(|(start, _)| *start == at);
        if found.is_none() && error.is_empty() {
            error = tr.t("booking-taken");
        }
        let (start, end) = found?;
        Some(Chosen {
            at: start.to_string(),
            day: zone.to_datetime(*start).date().to_string(),
            when: text::when(&tr, false, zone.to_datetime(*start), zone.to_datetime(*end)),
            name: form.name,
            email: form.email,
            message: form.message,
        })
    });
    let mut days: Vec<(Date, Vec<Time>)> = Vec::new();
    let mut later = String::new();
    for (start, _) in &free {
        let local = zone.to_datetime(*start);
        let date = local.date();
        if from.is_some_and(|from| date < from) {
            continue;
        }
        if days.last().is_none_or(|(d, _)| *d != date) {
            if days.len() == DAYS {
                later = date.to_string();
                break;
            }
            days.push((date, Vec::new()));
        }
        if let Some((_, times)) = days.last_mut() {
            times.push(Time { at: start.to_string(), label: local.strftime("%H:%M").to_string() });
        }
    }
    let zone = zone.iana_name().unwrap_or("UTC").to_string();
    let status = form_status(&error);
    let template = PublicTemplate {
        slug,
        owner: if open.owner.name.is_empty() { tr.t("mail-someone") } else { open.owner.name },
        length: span(&tr, open.page.minutes),
        title: open.page.title,
        intro: open.page.intro,
        privacy_url: open.privacy_url,
        zone_param: urlencode(&zone),
        zone,
        zones: zones(),
        days: days.into_iter().map(|(date, times)| Day { name: text::day_long(&tr, date), times }).collect(),
        from: from.map(|d| d.to_string()).unwrap_or_default(),
        later,
        chosen,
        error,
        tr,
    };
    Ok((status, HEAD, HtmlTemplate(template)).into_response())
}

/// What a visitor reads instead of the page.
fn refusal(tr: Tr, e: AppError) -> AppResult<Response> {
    match e {
        AppError::NotFound(_) => Ok(closed(tr, StatusCode::NOT_FOUND, "booking-not-there")),
        AppError::Unavailable(m) => {
            tracing::warn!("a booking page can't be shown: {m}");
            Ok(closed(tr, StatusCode::SERVICE_UNAVAILABLE, "booking-unavailable"))
        }
        other => Err(other),
    }
}

pub async fn public(
    State(state): State<AppState>,
    ClientAddr(client): ClientAddr,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Query(q): Query<PublicQuery>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    if !state.visits.count(Act::Look, &client, Instant::now()) {
        return Ok(too_often(tr));
    }
    match booking::open(&state, &slug, Timestamp::now()).await {
        Ok(open) => page(&state, tr, slug, open, q, BookForm::default(), String::new()).await,
        Err(e) => refusal(tr, e),
    }
}

pub async fn book(
    State(state): State<AppState>,
    ClientAddr(client): ClientAddr,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Form(form): Form<BookForm>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    if !state.visits.count(Act::Look, &client, Instant::now()) {
        return Ok(too_often(tr));
    }
    let input = NewBooking { name: form.name.clone(), email: form.email.clone(), message: form.message.replace("\r\n", "\n") };
    let result = match (form.at.parse::<Timestamp>(), form.website.is_empty(), input.validate()) {
        (_, false, _) | (Err(_), _, _) => return Ok(closed(tr, StatusCode::BAD_REQUEST, "booking-refused")),
        // Only what is complete counts, so that a slip costs nothing.
        (Ok(_), _, Err(e)) => Err(crate::i18n::validation_err(e)),
        (Ok(_), _, Ok(())) if !state.visits.count(Act::Book, &client, Instant::now()) => return Ok(too_often(tr)),
        (Ok(at), _, Ok(())) => booking::book(&state, &slug, at, &input, Timestamp::now()).await,
    };
    match result {
        Ok(token) => Ok((HEAD, Redirect::to(&format!("{}{token}?done=1", invitations::PREFIX))).into_response()),
        Err(e @ AppError::BadRequestCode { .. }) => {
            let error = e.localized(&tr);
            let q = PublicQuery { zone: form.zone.clone(), at: form.at.clone(), from: String::new() };
            match booking::open(&state, &slug, Timestamp::now()).await {
                Ok(open) => page(&state, tr, slug, open, q, form, error).await,
                Err(e) => refusal(tr, e),
            }
        }
        Err(e) => refusal(tr, e),
    }
}
