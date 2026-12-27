//! One event: read it, add it, change it, delete it.

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use jiff::tz::TimeZone;
use jiff::ToSpan;
use serde::Deserialize;
use tiny_calendar_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::display_tz;
use tiny_core::i18n::Tr;
use tiny_core::web::{session_token, urlencode};

use super::form::{EventForm, KEEP, REPEATS};
use super::{calendar_label, form_error, form_status, reader, text, view, view_name, HtmlTemplate};
use crate::access::Reader;
use crate::i18n::{tr, validation_err};
use crate::suite::{self, LinkView, OptionGroup};
use crate::{caller, service, AppState, CallerExt};

#[derive(Deserialize)]
pub struct EventQuery {
    #[serde(default)]
    occurrence: String,
    #[serde(default)]
    view: String,
}

fn given(text: &str) -> Option<&str> {
    Some(text).filter(|t| !t.is_empty())
}

// ---- Reading ----

#[derive(Template)]
#[template(path = "event.html")]
struct EventTemplate {
    tr: Tr,
    current: &'static str,
    view: &'static str,
    id: i64,
    occurrence: String,
    etag: String,
    title: String,
    calendar: String,
    color: String,
    when: String,
    /// The time on the event's own clock, where that is another one.
    elsewhere: String,
    repeat: String,
    location: String,
    location_is_link: bool,
    notes: String,
    private: bool,
    free: bool,
    can_edit: bool,
    reminders: Vec<ReminderChoice>,
    links: Vec<LinkView>,
    /// What else it could be linked with, for those who may change it.
    link_groups: Vec<OptionGroup>,
    date: String,
    error: String,
}

pub async fn show(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<EventQuery>,
) -> AppResult<Response> {
    page(&state, &c, &headers, id, &q, String::new()).await
}

async fn page(state: &AppState, c: &CallerExt, headers: &HeaderMap, id: i64, q: &EventQuery, error: String) -> AppResult<Response> {
    let (tr, zone) = (tr(headers), display_tz(headers));
    let r = reader(state, c).await?;
    let (_, series) = service::series(&r, id).await?;
    // A link to an occurrence that is gone still leads to the event.
    let known = given(&q.occurrence).filter(|at| series.is_repeating() && service::times(&series, Some(at), &zone).is_ok());
    let event = match known {
        Some(at) => service::occurrence(&r, id, at).await?,
        None => service::event(&r, id).await?,
    };
    let (start, end) = service::times(&series, known, &zone)?;
    let (start, end) = (zone.to_datetime(start), zone.to_datetime(end));
    let calendar = calendar(state, c, event.calendar_id).await?;
    let e = event.event;
    let when = text::when(&tr, e.time.all_day, start, end);
    let own_clock = || -> Option<String> {
        let name = e.time.zone.as_deref()?;
        let own = text::when(&tr, false, e.time.start.parse().ok()?, e.time.end.parse().ok()?);
        // A flight ends on another clock; its own times say more there.
        let same = own == when && e.time.end_zone.is_none();
        let zones = e.time.end_zone.as_ref().map_or(name.to_string(), |end| format!("{name}, {end}"));
        (!same).then(|| format!("{own} ({zones})"))
    };
    let status = form_status(&error);
    let token = session_token(headers);
    let records: Vec<Record> = event.links.iter().filter_map(|l| Record::parse(l).ok()).collect();
    let choose = async {
        match event.can_edit {
            true => suite::options(state, token.as_deref(), &tr).await,
            false => Vec::new(),
        }
    };
    let (links, mut link_groups) = tokio::join!(suite::links(state, token.as_deref(), &tr, records.clone()), choose);
    link_groups.iter_mut().for_each(|g| g.options.retain(|o| !records.contains(&o.record)));
    link_groups.retain(|g| !g.options.is_empty());
    Ok((
        status,
        HtmlTemplate(EventTemplate {
            links,
            link_groups,
            elsewhere: own_clock().unwrap_or_default(),
            current: "calendar",
            view: view_name(&q.view),
            id,
            occurrence: known.unwrap_or_default().to_string(),
            etag: event.etag,
            title: e.title,
            calendar: calendar_label(&tr, &calendar),
            color: calendar.color,
            when,
            repeat: match &e.repeat {
                Some(r) => text::repeat(&tr, r),
                None if event.repeating => tr.t("repeats-custom"),
                None => String::new(),
            },
            location_is_link: ["https://", "http://"].iter().any(|s| e.location.starts_with(s))
                && !e.location.contains(char::is_whitespace),
            location: e.location,
            notes: e.notes,
            private: e.private,
            free: e.free,
            can_edit: event.can_edit,
            reminders: reminder_choices(&tr, event.reminder_minutes, Some(e.time.all_day)),
            date: start.date().to_string(),
            error,
            tr,
        }),
    )
        .into_response())
}

async fn calendar(state: &AppState, c: &CallerExt, id: i64) -> AppResult<Calendar> {
    let all = service::calendars(state, caller(c)).await?;
    all.into_iter().find(|c| c.id == id).ok_or_else(crate::access::calendar_not_found)
}

// ---- The person's own reminder ----

struct ReminderChoice {
    /// Minutes; empty for none.
    value: String,
    label: String,
    selected: bool,
}

/// `all_day`: only what makes sense for the event, `None` while that is
/// still open.
fn reminder_choices(tr: &Tr, now: Option<i64>, all_day: Option<bool>) -> Vec<ReminderChoice> {
    const TIMED: [i64; 8] = [0, 5, 10, 15, 30, 60, 120, 1440];
    const DAYS: [i64; 4] = [0, 1440, 2880, 10080];
    let mut minutes: Vec<i64> = match all_day {
        Some(true) => DAYS.to_vec(),
        _ => TIMED.into_iter().chain([2880, 10080]).collect(),
    };
    // Something else was set over the API.
    if let Some(m) = now.filter(|m| !minutes.contains(m)) {
        minutes.push(m);
        minutes.sort_unstable();
    }
    let prefix = if all_day == Some(true) { "remind-day" } else { "remind" };
    let label = |m: i64| match m {
        0 | 1440 | 2880 | 10080 => tr.t(&format!("{prefix}-{m}")),
        m if m % 60 == 0 => tr.t_var("remind-hours", "count", m / 60),
        m => tr.t_var("remind-minutes", "count", m),
    };
    let none = ReminderChoice { value: String::new(), label: tr.t("remind-none"), selected: now.is_none() };
    let rest = minutes.into_iter().map(|m| ReminderChoice { value: m.to_string(), label: label(m), selected: now == Some(m) });
    std::iter::once(none).chain(rest).collect()
}

/// What a select sent; anything else than a number is no reminder.
fn reminder_minutes(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct ReminderForm {
    reminder: String,
    occurrence: String,
    view: String,
}

pub async fn remind(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Form(form): Form<ReminderForm>,
) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    service::set_reminder(&state, &r, id, &Reminder { minutes: reminder_minutes(&form.reminder) }).await?;
    let at = given(&form.occurrence).map(|o| format!("&occurrence={}", urlencode(o))).unwrap_or_default();
    Ok(Redirect::to(&format!("/events/{id}?view={}{at}", view_name(&form.view))).into_response())
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct LinkForm {
    /// `crm:contact:12`
    target: String,
    remove: String,
    occurrence: String,
    view: String,
}

/// Links the event with a record, or no longer.
pub async fn link(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<LinkForm>,
) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    match service::set_link(&state, &r, id, &form.target, form.remove.is_empty()).await {
        Ok(()) => {
            let at = given(&form.occurrence).map(|o| format!("&occurrence={}", urlencode(o))).unwrap_or_default();
            Ok(Redirect::to(&format!("/events/{id}?view={}{at}", view_name(&form.view))).into_response())
        }
        Err(e) => {
            let error = form_error(e, &tr(&headers))?;
            page(&state, &c, &headers, id, &EventQuery { occurrence: form.occurrence, view: form.view }, error).await
        }
    }
}

// ---- The form ----

pub struct CalendarOption {
    pub id: i64,
    pub label: String,
    pub selected: bool,
}

/// The calendars someone may put events in.
pub async fn calendar_options(state: &AppState, c: &CallerExt, tr: &Tr, selected: Option<i64>) -> AppResult<Vec<CalendarOption>> {
    let all = service::calendars(state, caller(c)).await?;
    let edits = all.iter().filter(|c| c.access == SHARE_EDIT || c.access == ACCESS_MANAGE);
    Ok(edits.map(|c| CalendarOption { id: c.id, label: calendar_label(tr, c), selected: selected == Some(c.id) }).collect())
}

struct Choice {
    value: &'static str,
    label: String,
    selected: bool,
}

struct DayChoice {
    name: &'static str,
    label: String,
    checked: bool,
}

#[derive(Template)]
#[template(path = "event_form.html")]
struct FormTemplate {
    tr: Tr,
    current: &'static str,
    /// `None` when adding.
    id: Option<i64>,
    form: EventForm,
    calendars: Vec<CalendarOption>,
    repeats: Vec<Choice>,
    days: Vec<DayChoice>,
    scopes: Vec<Choice>,
    zones: &'static [String],
    /// Only on a new event; later it is on the event's page, for
    /// everyone who reads it.
    reminders: Vec<ReminderChoice>,
    /// The same goes for the record it is about.
    link_groups: Vec<OptionGroup>,
    /// The record it was opened from, if that isn't among them.
    link_given: Option<LinkView>,
    view: &'static str,
    error: String,
}

/// Names for the time zone field, as this system has them.
fn zones() -> &'static [String] {
    static ZONES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    ZONES.get_or_init(|| {
        let mut all: Vec<String> = jiff::tz::db().available().map(|z| z.to_string()).collect();
        all.retain(|z| z == "UTC" || (z.contains('/') && !["Etc/", "posix/", "right/", "SystemV/"].iter().any(|p| z.starts_with(p))));
        all.sort();
        all
    })
}

async fn form_page(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    id: Option<i64>,
    form: EventForm,
    error: String,
) -> AppResult<Response> {
    let tr = tr(headers);
    let calendars = calendar_options(state, c, &tr, form.calendar.parse().ok()).await?;
    if calendars.is_empty() {
        return Err(AppError::Forbidden("this needs edit access to a calendar".into()));
    }
    let choice = |prefix: &str, value: &'static str, now: &str| Choice {
        value,
        label: tr.t(&format!("{prefix}-{}", if value.is_empty() { "never" } else { value })),
        selected: now == value,
    };
    let mut repeats = vec![choice("repeat", "", &form.repeat)];
    if form.repeat == KEEP {
        repeats.push(choice("repeat", KEEP, &form.repeat));
    }
    repeats.extend(REPEATS.iter().map(|r| choice("repeat", r, &form.repeat)));
    let days = text::WEEKDAYS.iter().zip(form.days());
    let days = days.map(|(d, on)| DayChoice { name: d, label: tr.t(&format!("weekday-{d}")), checked: !on.is_empty() }).collect();
    let scopes = [SCOPE_ONE, SCOPE_FOLLOWING, SCOPE_ALL];
    let scopes = if form.occurrence.is_empty() { Vec::new() } else { scopes.map(|s| choice("scope", s, &form.scope)).into() };
    let reminders = if id.is_none() { reminder_choices(&tr, reminder_minutes(&form.reminder), None) } else { Vec::new() };
    let (mut link_groups, mut link_given) = (Vec::new(), None);
    if id.is_none() {
        let token = session_token(headers);
        link_groups = suite::options(state, token.as_deref(), &tr).await;
        let given = Record::parse(&form.link).ok();
        if let Some(record) = given.filter(|r| !link_groups.iter().flat_map(|g| &g.options).any(|o| o.record == *r)) {
            link_given = suite::links(state, token.as_deref(), &tr, vec![record]).await.pop();
        }
    }
    let view = view_name(&form.view);
    let status = form_status(&error);
    let page = FormTemplate {
        current: "calendar",
        id,
        form,
        calendars,
        repeats,
        days,
        scopes,
        zones: zones(),
        reminders,
        link_groups,
        link_given,
        view,
        error,
        tr,
    };
    Ok((status, HtmlTemplate(page)).into_response())
}

/// Back to the day the event is on.
fn to_day(form: &EventForm) -> Response {
    Redirect::to(&format!("/{}?date={}", view_name(&form.view), urlencode(form.start_date.trim()))).into_response()
}

#[derive(Deserialize)]
pub struct NewQuery {
    #[serde(default)]
    date: String,
    #[serde(default)]
    time: String,
    /// From the search bar's `/new event …`.
    #[serde(default)]
    title: String,
    /// The record it is about, from that record's page.
    #[serde(default)]
    link: String,
    #[serde(default)]
    view: String,
}

pub async fn new_event(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<NewQuery>) -> AppResult<Response> {
    let zone = display_tz(&headers);
    let r = reader(&state, &c).await?;
    let now = zone.to_datetime(jiff::Timestamp::now());
    let date = q.date.parse().unwrap_or(view::today(&zone));
    // The next full hour, unless a place in the week was clicked.
    let start = match q.time.parse::<jiff::civil::Time>() {
        Ok(time) => date.to_datetime(time),
        Err(_) => date.at(now.hour(), 0, 0, 0).saturating_add(1.hour()),
    };
    let end = start.saturating_add(1.hour());
    let clock = |t: jiff::civil::DateTime| format!("{:02}:{:02}", t.hour(), t.minute());
    let form = EventForm {
        calendar: r.own_calendar().map(|c| c.to_string()).unwrap_or_default(),
        title: q.title,
        start_date: start.date().to_string(),
        start_time: clock(start),
        end_date: end.date().to_string(),
        end_time: clock(end),
        zone: zone.iana_name().unwrap_or("UTC").to_string(),
        every: "1".into(),
        link: q.link,
        view: q.view,
        ..Default::default()
    };
    form_page(&state, &c, &headers, None, form, String::new()).await
}

pub async fn create(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(form): Form<EventForm>) -> AppResult<Response> {
    let zone = display_tz(&headers);
    let r = reader(&state, &c).await?;
    let result = async {
        let mut event = form.fields().map_err(validation_err)?;
        event.repeat = form.repeats(&event.time.start, None, None).map_err(validation_err)?;
        let reminder_minutes = reminder_minutes(&form.reminder);
        let links = given(&form.link).map(|l| vec![l.to_string()]).unwrap_or_default();
        let new = NewEvent { calendar_id: form.calendar.parse().ok(), reminder_minutes, links, event };
        service::create_event(&state, &r, &new, &zone).await
    };
    match result.await {
        Ok(_) => Ok(to_day(&form)),
        Err(e) => {
            let tr = tr(&headers);
            let error = form_error(e, &tr)?;
            form_page(&state, &c, &headers, None, form, error).await
        }
    }
}

/// The form for an event as it is now, and how the event repeats.
async fn current(r: &Reader, id: i64, occurrence: &str) -> AppResult<(EventForm, Option<EventRepeat>)> {
    let (row, series) = service::series(r, id).await?;
    r.require(row.calendar_id, crate::access::Level::Edit)?;
    let event = match given(occurrence).filter(|_| series.is_repeating()) {
        Some(at) => service::occurrence(r, id, at).await?,
        None => service::event(r, id).await?,
    };
    let form = EventForm {
        calendar: event.calendar_id.to_string(),
        etag: event.etag,
        scope: if occurrence.is_empty() { SCOPE_ALL } else { SCOPE_ONE }.into(),
        occurrence: occurrence.into(),
        ..EventForm::of(&event.event)
    };
    Ok((form, event.event.repeat))
}

pub async fn edit(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<EventQuery>,
) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    let (form, _) = current(&r, id, &q.occurrence).await?;
    form_page(&state, &c, &headers, Some(id), EventForm { view: q.view, ..form }, String::new()).await
}

pub async fn save(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<EventForm>,
) -> AppResult<Response> {
    let zone = display_tz(&headers);
    let r = reader(&state, &c).await?;
    match change(&state, &r, id, &form, &zone).await {
        Ok(()) => Ok(to_day(&form)),
        Err(e) => {
            let tr = tr(&headers);
            let error = form_error(e, &tr)?;
            form_page(&state, &c, &headers, Some(id), form, error).await
        }
    }
}

async fn change(state: &AppState, r: &Reader, id: i64, form: &EventForm, zone: &TimeZone) -> AppResult<()> {
    let sent = form.fields().map_err(validation_err)?;
    sent.validate().map_err(validation_err)?;
    let (_, series) = service::series(r, id).await?;
    let scope = given(&form.scope).unwrap_or(SCOPE_ALL);
    let occurrence = given(&form.occurrence);
    let mut event = match occurrence {
        Some(at) if scope != SCOPE_ONE => service::for_series(&series, at, scope, &sent, zone)?,
        _ => sent,
    };
    if scope != SCOPE_ONE {
        let (shown, now) = current(r, id, &form.occurrence).await?;
        event.repeat = form.repeats(&event.time.start, now.as_ref(), Some(&shown)).map_err(validation_err)?;
    }
    let target = Target {
        scope: Some(scope.into()),
        occurrence: occurrence.filter(|_| scope != SCOPE_ALL).map(Into::into),
        etag: given(&form.etag).map(Into::into),
    };
    service::update_event(state, r, id, &EventChange { target, calendar_id: form.calendar.parse().ok(), event }, zone).await?;
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct DeleteForm {
    scope: String,
    occurrence: String,
    etag: String,
    view: String,
    date: String,
}

pub async fn delete(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    let all = form.scope.is_empty() || form.scope == SCOPE_ALL;
    let target = Target {
        scope: given(&form.scope).map(Into::into),
        occurrence: given(&form.occurrence).filter(|_| !all).map(Into::into),
        etag: given(&form.etag).map(Into::into),
    };
    match service::delete_event(&state, &r, id, &target).await {
        Ok(()) => Ok(Redirect::to(&format!("/{}?date={}", view_name(&form.view), urlencode(&form.date))).into_response()),
        Err(e) => {
            let error = form_error(e, &tr(&headers))?;
            page(&state, &c, &headers, id, &EventQuery { occurrence: form.occurrence, view: form.view }, error).await
        }
    }
}
