//! The week and the month. One markup for all widths: on a phone the
//! days stand under each other as a list (styles only).

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Form, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::Deserialize;
use tiny_calendar_api::*;
use tiny_core::dates::{self, SuiteDate};
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::display_tz;
use tiny_core::i18n::Tr;
use tiny_core::web::{session_token, urlencode};

use super::{calendar_label, is_member, reader, text, view_name, HtmlTemplate, MONTH, WEEK};
use crate::access::Reader;
use crate::i18n::tr;
use crate::suite::{self, SuiteDates};
use crate::{caller, invitations, service, AppState, CallerExt};

/// Hours the week shows at least; events outside make it longer.
const FIRST_HOUR: i32 = 7;
const LAST_HOUR: i32 = 19;
/// Shorter events are drawn this long, in minutes, to hold a line.
const SHORTEST: i32 = 30;
/// Entries of a day in the month before "2 more".
const PER_DAY: usize = 4;

#[derive(Deserialize)]
pub struct ViewQuery {
    #[serde(default)]
    date: String,
}

/// The day asked for, or today.
fn day_of(text: &str, zone: &TimeZone) -> Date {
    let sane = |d: &Date| (1900..=2200).contains(&d.year());
    text.parse().ok().filter(sane).unwrap_or_else(|| today(zone))
}

pub fn today(zone: &TimeZone) -> Date {
    zone.to_datetime(Timestamp::now()).date()
}

fn plus(d: Date, days: i64) -> Date {
    d.saturating_add(days.days())
}

/// An entry of one day.
struct Chip {
    /// Empty for taken time, which leads nowhere.
    href: String,
    title: String,
    time: String,
    /// "–10:00", which gives way where there is little room.
    until: String,
    place: String,
    /// Which calendar, for the tooltip and screen readers.
    calendar: String,
    class: &'static str,
    /// How little room it has next to others at the same time.
    room: &'static str,
    style: String,
    private: bool,
    /// Tells one of the suite's dates from an event; empty for those.
    icon: &'static str,
}

struct Placed {
    start: i32,
    end: i32,
    chip: Chip,
}

struct DayView {
    date: String,
    long: String,
    short: String,
    number: i8,
    is_today: bool,
    /// Belongs to the month before or after.
    outside: bool,
    all_day: Vec<Chip>,
    timed: Vec<Chip>,
    /// Tasks and invoices, after what has a time.
    due: Vec<Chip>,
    more: usize,
}

impl DayView {
    fn is_empty(&self) -> bool {
        self.all_day.is_empty() && self.timed.is_empty() && self.due.is_empty()
    }
}

struct Toggle {
    id: i64,
    label: String,
    color: String,
    shown: bool,
    restricted: bool,
}

/// One of the suite's dates to switch on and off.
struct Layer {
    key: &'static str,
    label: String,
    icon: &'static str,
    shown: bool,
}

struct HourView {
    label: String,
    minute: i32,
}

#[derive(Template)]
#[template(path = "calendar.html")]
struct CalendarTemplate {
    tr: Tr,
    current: &'static str,
    view: &'static str,
    title: String,
    week_number: String,
    date: String,
    today: String,
    back: String,
    forward: String,
    can_add: bool,
    can_manage: bool,
    hours: Vec<HourView>,
    minutes: i32,
    weekdays: Vec<String>,
    days: Vec<DayView>,
    nothing: bool,
    /// How many invitations wait for an answer.
    invitations: usize,
    own: Vec<Toggle>,
    colleagues: Vec<Toggle>,
    layers: Vec<Layer>,
    /// Names the apps that didn't answer; empty if all did.
    missing: String,
}

/// An entry with its times on the reader's clock.
struct Local {
    start: DateTime,
    end: DateTime,
    entry: Entry,
}

impl Local {
    /// A bar over the day instead of a place on the clock.
    fn whole(&self) -> bool {
        let all_day = match &self.entry {
            Entry::Event(e) => e.time.all_day,
            Entry::Busy(b) => b.all_day,
        };
        all_day || self.start.saturating_add(24.hours()) <= self.end
    }

    fn on(&self, day: Date) -> bool {
        let (from, to) = (day.at(0, 0, 0, 0), plus(day, 1).at(0, 0, 0, 0));
        self.start < to && (self.end > from || (self.start == self.end && self.start >= from))
    }

    /// Minutes of the day it covers.
    fn span(&self, day: Date) -> (i32, i32) {
        let minute = |t: DateTime| i32::from(t.hour()) * 60 + i32::from(t.minute());
        let start = if self.start.date() < day { 0 } else { minute(self.start) };
        let end = if self.end.date() > day { 1440 } else { minute(self.end) };
        // The clock can go back within an event.
        (start, end.max(start))
    }
}

/// What stands for a kind of the suite's dates.
fn layer_icon(layer: &str) -> &'static str {
    match layer {
        dates::HOLIDAY => "i-flag",
        dates::ABSENCE => "i-user-x",
        dates::SHIFT => "i-clock",
        dates::TASK => "i-check",
        _ => "i-file",
    }
}

struct Page {
    token: Option<String>,
    layers: Vec<&'static str>,
    zone: TimeZone,
    tr: Tr,
    view: &'static str,
    calendars: HashMap<i64, Calendar>,
}

impl Page {
    fn chip(&self, l: &Local, day: Date) -> Chip {
        let calendar = self.calendars.get(&l.entry.calendar_id());
        let label = calendar.map(|c| calendar_label(&self.tr, c)).unwrap_or_default();
        let time = match (l.whole(), l.start.date() == day) {
            (true, _) => String::new(),
            (_, true) => text::hours(l.start, l.end),
            _ => text::hours(day.at(0, 0, 0, 0), l.end),
        };
        let (time, until) = match time.split_once('–') {
            Some((from, to)) => (from.to_string(), format!("–{to}")),
            None => (time, String::new()),
        };
        let style = format!("--cal:{}", calendar.map_or(DEFAULT_COLOR, |c| c.color.as_str()));
        match &l.entry {
            Entry::Busy(b) => {
                let personal = calendar.is_some_and(|c| c.kind == KIND_PERSONAL && !c.own);
                let title = match &b.outside {
                    Some(name) => self.tr.t_var("busy-outside", "name", name.as_str()),
                    None if personal => self.tr.t_var("busy-of", "name", label.as_str()),
                    None => self.tr.t("busy"),
                };
                Chip {
                    href: if b.outside.is_some() { "/outside".into() } else { String::new() },
                    title,
                    time,
                    until,
                    place: String::new(),
                    calendar: label,
                    class: "is-busy",
                    room: "",
                    style,
                    private: false,
                    icon: "",
                }
            }
            Entry::Event(e) => {
                let at = e.occurrence.as_ref().map(|o| format!("&occurrence={}", urlencode(o))).unwrap_or_default();
                Chip {
                    href: format!("/events/{}?view={}{at}", e.event_id, self.view),
                    title: if e.title.is_empty() { self.tr.t("event-untitled") } else { e.title.clone() },
                    time,
                    until,
                    place: e.location.clone(),
                    calendar: label,
                    class: if e.free { "is-free" } else { "" },
                    room: "",
                    style,
                    private: e.private,
                    icon: "",
                }
            }
        }
    }

    /// One of the suite's dates. It leads to its record in its app.
    fn date_chip(&self, d: &SuiteDate) -> Chip {
        let title = match (d.kind.as_str(), d.half_day) {
            (dates::ABSENCE, true) => self.tr.t_var("away-half", "name", d.title.as_str()),
            (dates::ABSENCE, false) => self.tr.t_var("away", "name", d.title.as_str()),
            _ => d.title.clone(),
        };
        Chip {
            href: d.path.clone().unwrap_or_default(),
            title,
            time: String::new(),
            until: String::new(),
            place: String::new(),
            calendar: self.tr.t(&format!("layer-{}-one", d.kind)),
            class: "is-date",
            room: "",
            style: String::new(),
            private: false,
            icon: layer_icon(&d.kind),
        }
    }

    /// The suite's dates of one day: what goes above the events, and what
    /// is due.
    fn dates_on(&self, dates: &SuiteDates, day: Date) -> (Vec<Chip>, Vec<Chip>) {
        let day = day.to_string();
        let mut on: Vec<&SuiteDate> = dates.dates.iter().filter(|d| d.date == day).collect();
        on.sort_by_key(|d| suite::LAYERS.iter().position(|l| l.0 == d.kind));
        let (above, due): (Vec<_>, Vec<_>) =
            on.into_iter().partition(|d| [dates::HOLIDAY, dates::SHIFT, dates::ABSENCE].contains(&d.kind.as_str()));
        (above.into_iter().map(|d| self.date_chip(d)).collect(), due.into_iter().map(|d| self.date_chip(d)).collect())
    }

    /// Events and the suite's dates, up to but not including `to`.
    async fn load_all(&self, state: &AppState, r: &Reader, from: Date, to: Date) -> AppResult<(Vec<Local>, SuiteDates)> {
        let dates = suite::dates(state, self.token.as_deref(), self.tr.lang(), (from, plus(to, -1)), &self.layers);
        let (entries, dates) = tokio::join!(self.load(r, from, to), dates);
        Ok((entries?, dates))
    }

    async fn load(&self, r: &Reader, from: Date, to: Date) -> AppResult<Vec<Local>> {
        self.load_from(r, from, to, &r.shown().await?).await
    }

    async fn load_from(&self, r: &Reader, from: Date, to: Date, calendars: &[i64]) -> AppResult<Vec<Local>> {
        let midnight = |d: Date| self.zone.to_timestamp(d.at(0, 0, 0, 0)).map_err(|e| AppError::Internal(e.into()));
        let entries = r.entries(midnight(from)?, midnight(to)?, Some(calendars), &self.zone).await?;
        let local = |t: &str| t.parse::<Timestamp>().map(|t| self.zone.to_datetime(t)).map_err(|e| AppError::Internal(e.into()));
        entries
            .into_iter()
            .map(|entry| {
                let end = match &entry {
                    Entry::Event(e) => &e.ends_at,
                    Entry::Busy(b) => &b.ends_at,
                };
                Ok(Local { start: local(entry.starts_at())?, end: local(end)?, entry })
            })
            .collect()
    }

    fn day(&self, day: Date, outside: bool) -> DayView {
        DayView {
            date: day.to_string(),
            long: text::day_long(&self.tr, day),
            short: text::weekday_short(&self.tr, day),
            number: day.day(),
            is_today: day == today(&self.zone),
            outside,
            all_day: Vec::new(),
            timed: Vec::new(),
            due: Vec::new(),
            more: 0,
        }
    }
}

/// Puts events that overlap next to each other: each group of them
/// shares the width. Gives lane and number of lanes, in the order of the
/// spans, which are sorted by start.
fn lanes(spans: &[(i32, i32)]) -> Vec<(usize, usize)> {
    let mut placed: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
    let mut ends: Vec<i32> = Vec::new();
    let mut group = 0;
    for (i, &(start, end)) in spans.iter().enumerate() {
        if ends.iter().all(|e| *e <= start) {
            // A new group: the one before knows its width now.
            placed[group..].iter_mut().for_each(|p| p.1 = ends.len());
            ends.clear();
            group = i;
        }
        let lane = ends.iter().position(|e| *e <= start).unwrap_or(ends.len());
        if lane == ends.len() {
            ends.push(end);
        } else {
            ends[lane] = end;
        }
        placed.push((lane, 1));
    }
    placed[group..].iter_mut().for_each(|p| p.1 = ends.len());
    placed
}

pub async fn week(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<ViewQuery>) -> AppResult<Response> {
    let (r, page) = open(&state, &c, &headers, WEEK).await?;
    let date = day_of(&q.date, &page.zone);
    let monday = plus(date, -i64::from(date.weekday().to_monday_zero_offset()));
    let (entries, dates) = page.load_all(&state, &r, monday, plus(monday, 7)).await?;

    let columns = (0..7).map(|i| {
        let day = plus(monday, i);
        let mut view = page.day(day, false);
        (view.all_day, view.due) = page.dates_on(&dates, day);
        (view, day, &entries[..])
    });
    let (days, hours, minutes) = grid(&page, columns.collect());
    let mut t = template(&state, page, &c, &r, date).await?;
    t.missing = dates.missing.join(", ");
    t.title = text::week_title(&t.tr, monday, plus(monday, 6));
    t.week_number = t.tr.t_var("week-number", "n", monday.iso_week_date().week().to_string());
    t.back = plus(date, -7).to_string();
    t.forward = plus(date, 7).to_string();
    t.hours = hours;
    t.minutes = minutes;
    t.nothing = days.iter().all(DayView::is_empty);
    t.days = days;
    Ok(HtmlTemplate(t).into_response())
}

/// Puts entries on a clock, a column next to the other. Gives the
/// columns, the hours beside them, and how many minutes they span.
fn grid(page: &Page, columns: Vec<(DayView, Date, &[Local])>) -> (Vec<DayView>, Vec<HourView>, i32) {
    let mut days = Vec::new();
    let mut placed: Vec<Vec<Placed>> = Vec::new();
    let (mut first, mut last) = (FIRST_HOUR, LAST_HOUR);
    for (mut view, day, entries) in columns {
        let mut timed = Vec::new();
        for l in entries.iter().filter(|l| l.on(day)) {
            let chip = page.chip(l, day);
            if l.whole() {
                view.all_day.push(chip);
                continue;
            }
            let (start, end) = l.span(day);
            let start = start.min(1440 - SHORTEST);
            let end = end.max(start + SHORTEST);
            first = first.min(start / 60);
            last = last.max((end + 59) / 60);
            timed.push(Placed { start, end, chip });
        }
        timed.sort_by_key(|p| (p.start, -p.end));
        days.push(view);
        placed.push(timed);
    }
    for (view, timed) in days.iter_mut().zip(placed) {
        let spans: Vec<_> = timed.iter().map(|p| (p.start, p.end)).collect();
        for (p, (lane, of)) in timed.into_iter().zip(lanes(&spans)) {
            let mut chip = p.chip;
            chip.style += &format!(";--t:{};--d:{};--l:{lane};--n:{of}", p.start - first * 60, p.end - p.start);
            chip.room = match of {
                1 => "",
                2 => "is-narrow",
                _ => "is-narrow is-tight",
            };
            if p.end - p.start < 45 && chip.class.is_empty() {
                chip.class = "is-short";
            }
            view.timed.push(chip);
        }
    }
    let hours = (first..last).map(|h| HourView { label: format!("{h:02}:00"), minute: (h - first) * 60 }).collect();
    (days, hours, (last - first) * 60)
}

pub async fn month(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<ViewQuery>) -> AppResult<Response> {
    let (r, page) = open(&state, &c, &headers, MONTH).await?;
    let date = day_of(&q.date, &page.zone);
    let first = date.first_of_month();
    let from = plus(first, -i64::from(first.weekday().to_monday_zero_offset()));
    let end = date.last_of_month();
    let to = plus(end, 7 - i64::from(end.weekday().to_monday_zero_offset()));
    let (entries, dates) = page.load_all(&state, &r, from, to).await?;

    let mut days = Vec::new();
    let mut day = from;
    while day < to {
        let mut view = page.day(day, day.month() != date.month());
        let mut on: Vec<&Local> = entries.iter().filter(|l| l.on(day)).collect();
        on.sort_by_key(|l| (!l.whole(), l.start));
        (view.all_day, view.due) = page.dates_on(&dates, day);
        let all = view.all_day.len() + on.len() + view.due.len();
        // "1 more" would take the line the entry itself fits in.
        let show = if all > PER_DAY + 1 { PER_DAY } else { all };
        view.more = all - show;
        view.all_day.truncate(show);
        for l in on.into_iter().take(show - view.all_day.len()) {
            let chip = page.chip(l, day);
            if l.whole() { &mut view.all_day } else { &mut view.timed }.push(chip);
        }
        view.due.truncate(show - view.all_day.len() - view.timed.len());
        days.push(view);
        day = plus(day, 1);
    }
    let mut t = template(&state, page, &c, &r, date).await?;
    t.missing = dates.missing.join(", ");
    t.title = text::month_title(&t.tr, date);
    t.back = first.saturating_sub(1.month()).to_string();
    t.forward = first.saturating_add(1.month()).to_string();
    t.nothing = days.iter().filter(|d| !d.outside).all(DayView::is_empty);
    t.days = days;
    Ok(HtmlTemplate(t).into_response())
}

async fn open(state: &AppState, c: &CallerExt, headers: &HeaderMap, view: &'static str) -> AppResult<(Reader, Page)> {
    let r = reader(state, c).await?;
    let calendars = service::calendars(state, caller(c)).await?.into_iter().map(|c| (c.id, c)).collect();
    let layers = r.layers().await?;
    let page = Page { token: session_token(headers), layers, zone: display_tz(headers), tr: tr(headers), view, calendars };
    Ok((r, page))
}

/// What both views share; the rest is filled in after.
async fn template(state: &AppState, page: Page, c: &CallerExt, r: &Reader, date: Date) -> AppResult<CalendarTemplate> {
    let shown = r.shown().await?;
    let mut all: Vec<&Calendar> = page.calendars.values().collect();
    all.sort_by_key(|c| (!c.own, calendar_label(&page.tr, c).to_lowercase(), c.id));
    let (mut own, mut colleagues) = (Vec::new(), Vec::new());
    for c in &all {
        let toggle = Toggle {
            id: c.id,
            label: calendar_label(&page.tr, c),
            color: c.color.clone(),
            shown: shown.contains(&c.id),
            restricted: !c.group_ids.is_empty(),
        };
        if c.own || c.kind == KIND_TEAM { &mut own } else { &mut colleagues }.push(toggle);
    }
    let there = r.open_layers().filter(|(_, app)| state.apps.iter().any(|a| a.id == *app));
    let layers = there.map(|(key, _)| Layer {
        key,
        label: page.tr.t(&format!("layer-{key}")),
        icon: layer_icon(key),
        shown: page.layers.contains(&key),
    });
    let layers = layers.collect();
    let can_add = all.iter().any(|c| c.access == SHARE_EDIT || c.access == ACCESS_MANAGE);
    let monday = plus(date, -i64::from(date.weekday().to_monday_zero_offset()));
    Ok(CalendarTemplate {
        weekdays: (0..7).map(|i| text::weekday_short(&page.tr, plus(monday, i))).collect(),
        today: today(&page.zone).to_string(),
        tr: page.tr,
        current: "calendar",
        view: page.view,
        title: String::new(),
        week_number: String::new(),
        date: date.to_string(),
        back: String::new(),
        forward: String::new(),
        can_add,
        can_manage: is_member(c),
        hours: Vec::new(),
        minutes: 0,
        days: Vec::new(),
        nothing: false,
        invitations: invitations::open_count(r).await?,
        own,
        colleagues,
        layers,
        missing: String::new(),
    })
}

/// What to show: checkboxes `cal_<id>` for calendars and `layer_<name>`
/// for the suite's dates.
pub async fn set_shown(State(state): State<AppState>, c: CallerExt, Form(form): Form<HashMap<String, String>>) -> AppResult<Redirect> {
    let r = reader(&state, &c).await?;
    let shown: Vec<i64> = form.keys().filter_map(|k| k.strip_prefix("cal_")?.parse().ok()).collect();
    service::set_shown(&state, &r, &shown).await?;
    let layers: Vec<&str> = form.keys().filter_map(|k| k.strip_prefix("layer_")).collect();
    service::set_layers(&state, &r, &layers).await?;
    let text = |key: &str| form.get(key).map(String::as_str).unwrap_or_default();
    Ok(Redirect::to(&format!("/{}?date={}", view_name(text("view")), urlencode(text("date")))))
}

// ---- Free times next to each other (ADR 93) ----

/// The hours free times are looked for in, in minutes of the day.
const WORK: (i32, i32) = (8 * 60, 18 * 60);
const LENGTHS: [i32; 6] = [15, 30, 45, 60, 90, 120];
/// People next to each other.
const COLUMNS: usize = 8;

struct FreePerson {
    id: i64,
    name: String,
    chosen: bool,
}

struct FreeDay {
    date: String,
    name: String,
    /// From when until when, and the address to make an event then.
    times: Vec<(String, String)>,
}

#[derive(Template)]
#[template(path = "free.html")]
struct FreeTemplate {
    tr: Tr,
    current: &'static str,
    title: String,
    date: String,
    today: String,
    back: String,
    forward: String,
    /// The choice, for the links: `&length=60&with_2=1`.
    choice: String,
    /// The same for a new event.
    with: String,
    people: Vec<FreePerson>,
    lengths: Vec<(i32, String, bool)>,
    length: i32,
    hours: Vec<HourView>,
    minutes: i32,
    days: Vec<DayView>,
    free: Vec<FreeDay>,
    /// Who is away on the day shown.
    away: String,
}

/// What is left of the working hours, where it is long enough.
fn gaps(mut taken: Vec<(i32, i32)>, from: i32, length: i32) -> Vec<(i32, i32)> {
    taken.sort_unstable();
    taken.push((WORK.1, WORK.1));
    let (mut at, mut free) = (from.max(WORK.0), Vec::new());
    for (start, end) in taken {
        let start = start.min(WORK.1);
        if start - at >= length {
            free.push((at, start));
        }
        at = at.max(end);
    }
    free
}

/// When several people have time: their calendars for a day next to each
/// other, and the times of the week that suit all of them. Whoever shows
/// only when they are busy shows no more here.
pub async fn free(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Response> {
    if !is_member(&c) {
        return Err(AppError::Forbidden("not for guests".into()));
    }
    let (r, page) = open(&state, &c, &headers, WEEK).await?;
    let given = |key: &str| q.get(key).map(String::as_str).unwrap_or_default();
    let mut date = day_of(given("date"), &page.zone);
    let weekday = i64::from(date.weekday().to_monday_zero_offset());
    if given("date").is_empty() && weekday > 4 {
        // At the weekend the working days to look at are the next ones.
        date = plus(date, 7 - weekday);
    }
    let length = given("length").parse().ok().filter(|l| LENGTHS.contains(l)).unwrap_or(60);
    let mut all: Vec<&Calendar> = page.calendars.values().filter(|c| c.kind == KIND_PERSONAL).collect();
    all.sort_by_key(|c| (!c.own, calendar_label(&page.tr, c).to_lowercase(), c.id));
    let mut chosen: Vec<&Calendar> = Vec::new();
    let mut people = Vec::new();
    for calendar in all {
        let Some(id) = calendar.owner_id else { continue };
        let on = calendar.own || (q.contains_key(&format!("with_{id}")) && chosen.len() < COLUMNS);
        if on {
            chosen.push(calendar);
        }
        if !calendar.own {
            people.push(FreePerson { id, name: calendar_label(&page.tr, calendar), chosen: on });
        }
    }

    let monday = plus(date, -i64::from(date.weekday().to_monday_zero_offset()));
    let mut entries = Vec::new();
    for calendar in &chosen {
        entries.push(page.load_from(&r, monday, plus(monday, 7), &[calendar.id]).await?);
    }
    let with: Vec<String> = people.iter().filter(|p| p.chosen).map(|p| p.id.to_string()).collect();
    let choice = with.iter().fold(format!("&length={length}"), |all, id| format!("{all}&with_{id}=1"));
    let with = with.join(",");

    let now = page.zone.to_datetime(Timestamp::now());
    let mut free = Vec::new();
    for day in (0..5).map(|i| plus(monday, i)).filter(|d| *d >= now.date()) {
        let takes = |l: &&Local| l.on(day) && !matches!(&l.entry, Entry::Event(e) if e.free);
        let taken = entries.iter().flatten().filter(takes).map(|l| l.span(day)).collect();
        // Today from the next quarter of an hour.
        let from = if day == now.date() { (i32::from(now.hour()) * 60 + i32::from(now.minute()) + 14) / 15 * 15 } else { 0 };
        let clock = |m: i32| format!("{:02}:{:02}", m / 60, m % 60);
        let times = gaps(taken, from, length).into_iter().map(|(start, end)| {
            let href = format!("/events/new?date={day}&time={}&length={length}&with={with}", clock(start));
            (format!("{}–{}", clock(start), clock(end)), href)
        });
        let times: Vec<_> = times.collect();
        if !times.is_empty() {
            free.push(FreeDay { date: day.to_string(), name: format!("{} {}", text::weekday(&page.tr, day), day.day()), times });
        }
    }

    let absent = suite::dates(&state, page.token.as_deref(), page.tr.lang(), (date, date), &[dates::ABSENCE]).await;
    let away: Vec<String> = absent.dates.into_iter().filter(|d| d.date == date.to_string()).map(|d| d.title).collect();
    let columns = chosen.iter().zip(&entries).map(|(calendar, entries)| {
        let mut view = page.day(date, false);
        view.long = calendar_label(&page.tr, calendar);
        (view, date, &entries[..])
    });
    let (days, hours, minutes) = grid(&page, columns.collect());
    let lengths = LENGTHS.map(|l| (l, page.tr.t_var("free-minutes", "count", l), l == length));
    let template = FreeTemplate {
        current: "calendar",
        title: text::day_long(&page.tr, date),
        date: date.to_string(),
        today: today(&page.zone).to_string(),
        back: plus(date, -1).to_string(),
        forward: plus(date, 1).to_string(),
        choice,
        with,
        people,
        lengths: lengths.into(),
        length,
        hours,
        minutes,
        days,
        free,
        away: away.join(", "),
        tr: page.tr,
    };
    Ok(HtmlTemplate(template).into_response())
}

#[cfg(test)]
mod tests {
    use super::{gaps, lanes};

    #[test]
    fn what_is_left_of_a_day() {
        assert_eq!(gaps(vec![], 0, 60), [(480, 1080)]);
        // Overlaps, something long before, and a gap that is too short.
        assert_eq!(gaps(vec![(600, 660), (0, 540), (630, 720), (750, 900)], 0, 60), [(540, 600), (900, 1080)]);
        assert_eq!(gaps(vec![(0, 1440)], 0, 15), []);
        assert_eq!(gaps(vec![], 1050, 60), []);
        assert_eq!(gaps(vec![(1100, 1200)], 990, 60), [(990, 1080)]);
    }

    #[test]
    fn overlapping_events_share_the_width() {
        // Two at once, then one that touches the first group's end.
        assert_eq!(lanes(&[(540, 600), (570, 660), (660, 720)]), [(0, 2), (1, 2), (0, 1)]);
        // The third fits under the first.
        assert_eq!(lanes(&[(540, 600), (540, 720), (600, 660)]), [(0, 2), (1, 2), (0, 2)]);
        assert_eq!(lanes(&[]), []);
    }
}
