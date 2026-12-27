//! One event: read it, add it, change it, delete it.

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::Deserialize;
use tiny_calendar_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::display_tz;
use tiny_core::i18n::Tr;
use tiny_core::web::{session_token, urlencode};
use tiny_ical::Series;

use super::form::{invited, EventForm, KEEP, REPEATS};
use super::{calendar_label, form_error, form_status, is_member, reader, text, view, view_name, HtmlTemplate};
use crate::access::Reader;
use crate::db::BookingRow;
use crate::i18n::{tr, validation_err};
use crate::suite::{self, LinkView};
use crate::{caller, invitations, service, AppState, CallerExt};

#[derive(Default, Deserialize)]
pub struct EventQuery {
    #[serde(default)]
    occurrence: String,
    #[serde(default)]
    view: String,
    /// A record to link it with, where the page searches without a script.
    #[serde(default)]
    q: String,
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
    guests: Vec<GuestView>,
    /// Whom one could invite as well.
    people: Vec<PersonChoice>,
    may_invite: bool,
    /// A refused invitation, to correct it.
    invite_open: bool,
    invite_emails: String,
    /// The person's own invitation, if that is how the event came here.
    invitation: Option<OwnInvitation>,
    invited_by: String,
    /// What someone outside wrote when they booked it, for those who may
    /// change it.
    booking: Option<BookingRow>,
    links: Vec<LinkView>,
    /// The search for a record to link it with, for those who may change
    /// it: the words, and what they found.
    link_search: Option<(String, RecordsTemplate)>,
    date: String,
    error: String,
}

struct GuestView {
    id: i64,
    name: String,
    answer: String,
    answer_label: String,
    /// What they answered for single dates, where all of a series is shown.
    dates: String,
    /// Why whoever invites has to do something; empty if all is well.
    note: String,
    /// Where to answer, to pass on by hand.
    url: String,
}

/// Dates listed beside a guest; the rest shows on each date.
const SHOWN_DATES: usize = 5;

pub struct PersonChoice {
    pub id: i64,
    pub name: String,
    pub checked: bool,
}

/// Colleagues to choose from.
async fn people(state: &AppState, except: &[i64], chosen: &HashMap<String, String>) -> Vec<PersonChoice> {
    let users = invitations::users(state).await.into_iter().filter(|u| !except.contains(&u.id));
    let mut all: Vec<_> =
        users.map(|u| PersonChoice { id: u.id, checked: chosen.contains_key(&format!("with_{}", u.id)), name: u.name }).collect();
    all.sort_by_key(|p| p.name.to_lowercase());
    all
}

pub(super) fn answer_label(tr: &Tr, answer: &str) -> String {
    tr.t(&format!("answer-{answer}"))
}

/// The next dates a guest answered apart from the rest, in a sentence.
fn dates_text(tr: &Tr, g: &Guest, series: &Series, zone: &TimeZone) -> String {
    let now = Timestamp::now();
    let mut said = Vec::new();
    for d in &g.dates {
        let Some(date) = d.occurrence.parse().ok().and_then(|at| series.occurrence(at).ok()) else { continue };
        let Ok((start, end)) = date.when.instants(zone) else { continue };
        if end < now {
            continue;
        }
        if said.len() == SHOWN_DATES {
            said.push("…".to_string());
            break;
        }
        let day = text::day_long(tr, zone.to_datetime(start).date());
        said.push(format!("{day} ({})", answer_label(tr, &d.answer)));
    }
    if said.is_empty() {
        String::new()
    } else {
        tr.t_var("guest-dates", "dates", said.join(", "))
    }
}

fn guest_view(tr: &Tr, g: Guest, dates: String) -> GuestView {
    let by_hand = g.mail == MAIL_NOT_SENT || g.mail == MAIL_FAILED;
    let note = match (g.mail.as_str(), &g.answer_url) {
        (MAIL_FAILED, Some(_)) => tr.t("guest-mail-failed"),
        (MAIL_NOT_SENT, Some(_)) => tr.t("guest-mail-by-hand"),
        (MAIL_WAITING, _) => tr.t("guest-mail-waiting"),
        _ => String::new(),
    };
    let name = Some(g.name).filter(|n| !n.is_empty()).or(g.email).unwrap_or_else(|| tr.t("calendar-colleague"));
    let url = g.answer_url.filter(|_| by_hand).unwrap_or_default();
    GuestView { id: g.id, name, answer_label: answer_label(tr, &g.answer), answer: g.answer, dates, note, url }
}

pub async fn show(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<EventQuery>,
) -> AppResult<Response> {
    page(&state, &c, &headers, id, &q, String::new(), None).await
}

/// `invite`: the people ticked and the addresses typed into an invitation
/// that was refused.
async fn page(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    id: i64,
    q: &EventQuery,
    error: String,
    invite: Option<(&HashMap<String, String>, &str)>,
) -> AppResult<Response> {
    let (tr, zone) = (tr(headers), display_tz(headers));
    let r = reader(state, c).await?;
    let (_, series) = service::series(&r, id).await?;
    // A link to an occurrence that is gone still leads to the event.
    let known = given(&q.occurrence).filter(|at| series.is_repeating() && service::times(&series, Some(at), &zone).is_ok());
    let mut event = match known {
        Some(at) => service::occurrence(&r, id, at).await?,
        None => service::event(&r, id).await?,
    };
    invitations::name_guests(state, &mut event.guests).await;
    let may_invite = event.can_edit && is_member(c);
    let mut except: Vec<i64> = event.guests.iter().filter_map(|g| g.person_id).collect();
    except.extend(r.owner_of(event.calendar_id));
    let people = if may_invite { people(state, &except, invite.map_or(&HashMap::new(), |(people, _)| people)).await } else { Vec::new() };
    let invited_by = match &event.invitation {
        Some(i) => {
            let users = invitations::users(state).await;
            users.into_iter().find(|u| u.id == i.invited_by).map_or_else(|| tr.t("mail-someone"), |u| u.name)
        }
        None => String::new(),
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
    let view_of = |g: Guest| {
        let dates = if known.is_none() { dates_text(&tr, &g, &series, &zone) } else { String::new() };
        guest_view(&tr, g, dates)
    };
    let guests: Vec<_> = event.guests.into_iter().map(view_of).collect();
    let booking = if event.can_edit { r.booking(id).await? } else { None };
    let status = form_status(&error);
    let token = session_token(headers);
    let records: Vec<Record> = event.links.iter().filter_map(|l| Record::parse(l).ok()).collect();
    let choose = async {
        match event.can_edit && suite::can_choose(state).await {
            true => Some((q.q.clone(), found_records(state, headers, &q.q, &records, None).await)),
            false => None,
        }
    };
    let (links, link_search) = tokio::join!(suite::links(state, token.as_deref(), &tr, records.clone()), choose);
    Ok((
        status,
        HtmlTemplate(EventTemplate {
            guests,
            people,
            may_invite,
            invite_open: invite.is_some(),
            invite_emails: invite.map(|(_, emails)| emails.to_string()).unwrap_or_default(),
            invitation: event.invitation,
            invited_by,
            booking,
            links,
            link_search,
            elsewhere: own_clock().unwrap_or_default(),
            current: "calendar",
            view: view_name(&q.view),
            id,
            occurrence: known.unwrap_or_default().to_string(),
            etag: event.etag,
            title: if e.title.is_empty() { tr.t("event-untitled") } else { e.title },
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
pub struct InviteForm {
    guests: String,
    /// The guest to take the invitation back from.
    remove: String,
    occurrence: String,
    view: String,
    #[serde(flatten)]
    rest: HashMap<String, String>,
}

/// Invites people, or takes one invitation back.
pub async fn invite(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<InviteForm>,
) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    let done = match form.remove.parse() {
        Ok(guest) => invitations::uninvite(&state, &r, caller(&c), id, guest).await,
        Err(_) => {
            let input = invited(&form.rest, &form.guests);
            match input.person_ids.is_empty() && input.emails.is_empty() {
                true => Err(validation_err(ValidationError::new("guest-required"))),
                false => invitations::invite(&state, &r, caller(&c), id, &input).await.map(|_| ()),
            }
        }
    };
    match done {
        Ok(()) => {
            let at = given(&form.occurrence).map(|o| format!("&occurrence={}", urlencode(o))).unwrap_or_default();
            Ok(Redirect::to(&format!("/events/{id}?view={}{at}#guests", view_name(&form.view))).into_response())
        }
        Err(e) => {
            let error = form_error(e, &tr(&headers))?;
            let typed = form.remove.is_empty().then_some((&form.rest, form.guests.as_str()));
            let q = EventQuery { occurrence: form.occurrence.clone(), view: form.view.clone(), ..Default::default() };
            page(&state, &c, &headers, id, &q, error, typed).await
        }
    }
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
            let q = EventQuery { occurrence: form.occurrence, view: form.view, ..Default::default() };
            page(&state, &c, &headers, id, &q, error, None).await
        }
    }
}

/// The records a search found, to choose one of: a part of both pages.
#[derive(Template)]
#[template(path = "_records.html")]
struct RecordsTemplate {
    tr: Tr,
    /// Which is linked once it is saved; an event that is there at once.
    for_new: bool,
    q: String,
    /// What a new event is linked with so far.
    chosen: Option<LinkView>,
    choice: suite::Choice,
}

/// `chosen` is only for a new event.
async fn found_records(
    state: &AppState,
    headers: &HeaderMap,
    q: &str,
    except: &[Record],
    chosen: Option<Option<LinkView>>,
) -> RecordsTemplate {
    let q: String = q.trim().chars().take(100).collect();
    let tr = tr(headers);
    let choice = match q.chars().count() {
        0 | 1 => suite::Choice::default(),
        _ => suite::choose(state, session_token(headers).as_deref(), &tr, &q, except).await,
    };
    RecordsTemplate { tr, for_new: chosen.is_some(), q, chosen: chosen.flatten(), choice }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct RecordsQuery {
    q: String,
    /// The event to link, or none for a new one.
    event: Option<i64>,
    /// Chosen for the new one.
    link: String,
}

/// Searches while someone types.
pub async fn records(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<RecordsQuery>,
) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    let linked = match q.event {
        Some(id) => service::event(&r, id).await?.links,
        None => Vec::new(),
    };
    let mut except: Vec<Record> = linked.iter().filter_map(|l| Record::parse(l).ok()).collect();
    let chosen = match (q.event, Record::parse(&q.link)) {
        (Some(_), _) => None,
        (None, Err(_)) => Some(None),
        (None, Ok(record)) => {
            except.push(record.clone());
            Some(suite::links(&state, session_token(&headers).as_deref(), &tr(&headers), vec![record]).await.pop())
        }
    };
    Ok(HtmlTemplate(found_records(&state, &headers, &q.q, &except, chosen).await).into_response())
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
    /// The same goes for whom to invite,
    people: Vec<PersonChoice>,
    may_invite: bool,
    /// Someone is invited already and will hear of a change.
    has_guests: bool,
    /// and for the record it is about.
    /// The search for a record to link it with.
    link_search: Option<RecordsTemplate>,
    view: &'static str,
    error: String,
}

/// Names for the time zone field, as this system has them.
pub(super) fn zones() -> &'static [String] {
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
    let mut link_search = None;
    if id.is_none() {
        let given = match Record::parse(&form.link) {
            Ok(record) => suite::links(state, session_token(headers).as_deref(), &tr, vec![record]).await.pop(),
            Err(_) => None,
        };
        if given.is_some() || suite::can_choose(state).await {
            link_search = Some(found_records(state, headers, "", &[], Some(given)).await);
        }
    }
    let r = reader(state, c).await?;
    let may_invite = id.is_none() && is_member(c);
    let people = if may_invite { people(state, &[r.person().unwrap_or_default()], &form.rest).await } else { Vec::new() };
    let has_guests = match id {
        Some(id) => !r.guests(id).await?.is_empty(),
        None => false,
    };
    let view = view_name(&form.view);
    let status = form_status(&error);
    let page = FormTemplate {
        people,
        may_invite,
        has_guests,
        current: "calendar",
        id,
        form,
        calendars,
        repeats,
        days,
        scopes,
        zones: zones(),
        reminders,
        link_search,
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
    /// Colleagues to invite, `2,3`, and for how many minutes, from the free
    /// times.
    #[serde(default)]
    with: String,
    #[serde(default)]
    length: String,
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
    let length: i64 = q.length.parse().ok().filter(|l| (1..=1440).contains(l)).unwrap_or(60);
    let end = start.saturating_add(length.minutes());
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
        rest: q.with.split(',').filter_map(|id| id.parse::<i64>().ok()).map(|id| (format!("with_{id}"), "1".into())).collect(),
        ..Default::default()
    };
    form_page(&state, &c, &headers, None, form, String::new()).await
}

pub async fn create(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(form): Form<EventForm>) -> AppResult<Response> {
    let zone = display_tz(&headers);
    let r = reader(&state, &c).await?;
    let guests = invited(&form.rest, &form.guests);
    let result = async {
        guests.addresses().map_err(validation_err)?;
        let mut event = form.fields().map_err(validation_err)?;
        event.repeat = form.repeats(&event.time.start, None, None).map_err(validation_err)?;
        let reminder_minutes = reminder_minutes(&form.reminder);
        let links = given(&form.link).map(|l| vec![l.to_string()]).unwrap_or_default();
        let new = NewEvent { calendar_id: form.calendar.parse().ok(), reminder_minutes, links, event };
        service::create_event(&state, &r, &new, &zone).await
    };
    match result.await {
        Ok(_) if guests.person_ids.is_empty() && guests.emails.is_empty() => Ok(to_day(&form)),
        // The event is there now, so what is wrong with the guests shows
        // on its page.
        Ok(event) => match invitations::invite(&state, &r, caller(&c), event.id, &guests).await {
            Ok(_) => Ok(to_day(&form)),
            Err(e) => {
                let error = form_error(e, &tr(&headers))?;
                page(
                    &state,
                    &c,
                    &headers,
                    event.id,
                    &EventQuery { occurrence: String::new(), view: form.view, ..Default::default() },
                    error,
                    Some((&form.rest, &form.guests)),
                )
                .await
            }
        },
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
    if !event.can_edit {
        return Err(validation_err(ValidationError::new("event-is-invitation")));
    }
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
            let q = EventQuery { occurrence: form.occurrence, view: form.view, ..Default::default() };
            page(&state, &c, &headers, id, &q, error, None).await
        }
    }
}
