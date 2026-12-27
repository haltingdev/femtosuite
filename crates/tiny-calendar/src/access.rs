//! Who sees what (ADR 79, ADR 37).
//!
//! - A **personal** calendar belongs to one person. Colleagues, admins
//!   included, get what its owner shares: when they are busy, everything
//!   but private events, or that and the right to change it. Guests get
//!   nothing from it.
//! - A **team** calendar is a record like any other: open to members, or
//!   restricted to groups, whose guests see it too. Whoever sees it may
//!   change its events; whoever made it, and admins, manage it.
//! - A **private** event is taken time for everyone but the person who
//!   entered it and the owner of the calendar.
//!
//! Every read goes through a [`Reader`] (a test checks that REST, MCP and
//! the service call no read in `db` directly). What someone may not read
//! is a 404, or a [`BusyEntry`], which has no field for a title.

use std::collections::{BTreeSet, HashMap};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use sqlx::{SqliteConnection, SqliteExecutor, SqlitePool};
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::access::Viewer;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::search::{self, SearchHit, SearchParams, SnippetPart};
use tiny_core::web::urlencode;
use tiny_ical::{Details, Moment, Series, When, Zone};

use crate::convert::{ical_err, stamp, time_of};
use crate::db::{self, BookingRow, CalendarRow, DateRow, EventRow, GuestRow, OutsideRow, OutsideTime};
use crate::i18n::validation_err;

/// What someone may do with a calendar; each includes the ones before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Busy,
    Read,
    Edit,
    Manage,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Busy => SHARE_BUSY,
            Level::Read => SHARE_READ,
            Level::Edit => SHARE_EDIT,
            Level::Manage => ACCESS_MANAGE,
        }
    }
}

/// The person behind a request. Development without sign-in is person 0;
/// other apps are nobody.
pub fn person(caller: Option<&Caller>) -> Option<i64> {
    match caller {
        Some(Caller::User(u)) => Some(u.id),
        Some(Caller::AuthDisabled) => Some(0),
        _ => None,
    }
}

pub fn calendar_not_found() -> AppError {
    AppError::NotFound("calendar not found".into())
}

pub fn event_not_found() -> AppError {
    AppError::NotFound("event not found".into())
}

pub fn invitation_not_found() -> AppError {
    AppError::NotFound("invitation not found".into())
}

/// An event nobody asked to see, for bringing copies up to date and for
/// the mails to those who are invited to it.
pub async fn event_unasked(tx: &mut SqliteConnection, id: i64) -> AppResult<Option<EventRow>> {
    Ok(db::get_event(tx, id).await?)
}

/// The invitation of someone outside, by the token in their mails.
pub async fn invited_by_token(tx: &mut SqliteConnection, token: &str) -> AppResult<(GuestRow, EventRow)> {
    if !tiny_core::security::is_token_shaped(token) {
        return Err(invitation_not_found());
    }
    let guest = db::guest_by_token(tx, token).await?.ok_or_else(invitation_not_found)?;
    let event = db::get_event(tx, guest.event_id).await?.ok_or_else(invitation_not_found)?;
    Ok((guest, event))
}

pub struct Reader {
    pool: SqlitePool,
    viewer: Viewer,
    person: Option<i64>,
    admin: bool,
    calendars: Vec<CalendarRow>,
    grants: HashMap<i64, Vec<i64>>,
}

impl Reader {
    /// Makes the person's own calendar when they come for the first time.
    pub async fn new(pool: &SqlitePool, caller: Option<&Caller>) -> Result<Self, sqlx::Error> {
        // No resolved caller sees nothing (fail closed).
        let viewer = caller.map(Caller::viewer).unwrap_or(Viewer::Guest { groups: Vec::new() });
        let person = person(caller);
        let mut calendars = db::list_calendars(pool).await?;
        if let Some(id) = person.filter(|_| !matches!(viewer, Viewer::Guest { .. })) {
            if !calendars.iter().any(|c| c.owner_id == Some(id)) {
                db::insert_personal(pool, id, COLORS[id.unsigned_abs() as usize % COLORS.len()], &stamp(Timestamp::now())).await?;
                calendars = db::list_calendars(pool).await?;
            }
        }
        let mut grants: HashMap<i64, Vec<i64>> = HashMap::new();
        for (calendar, group) in db::list_grants(pool).await? {
            grants.entry(calendar).or_default().push(group);
        }
        Ok(Self { pool: pool.clone(), viewer, person, admin: caller.is_some_and(Caller::is_admin), calendars, grants })
    }

    pub fn person(&self) -> Option<i64> {
        self.person
    }

    fn level_of(&self, c: &CalendarRow) -> Option<Level> {
        let guest = matches!(self.viewer, Viewer::Guest { .. });
        if c.kind == KIND_PERSONAL {
            return match c.share.as_str() {
                _ if guest => None,
                _ if self.person.is_some() && c.owner_id == self.person => Some(Level::Manage),
                SHARE_READ => Some(Level::Read),
                SHARE_EDIT => Some(Level::Edit),
                _ => Some(Level::Busy),
            };
        }
        if !self.viewer.sees(self.grants.get(&c.id).map_or(&[], Vec::as_slice)) {
            return None;
        }
        let made = self.person.is_some() && c.created_by == self.person;
        Some(if self.admin || (made && !guest) { Level::Manage } else { Level::Edit })
    }

    fn row(&self, id: i64, trashed: bool) -> Option<(&CalendarRow, Level)> {
        let c = self.calendars.iter().find(|c| c.id == id && c.deleted_at.is_some() == trashed)?;
        Some((c, self.level_of(c)?))
    }

    /// A calendar the person may at least use like this: 404 if they don't
    /// see it, 403 if they see it but may do less.
    pub fn require(&self, id: i64, level: Level) -> AppResult<&CalendarRow> {
        let (row, has) = self.row(id, false).ok_or_else(calendar_not_found)?;
        if has < level {
            return Err(AppError::Forbidden(format!("this needs {} access to the calendar", level.as_str())));
        }
        Ok(row)
    }

    /// A deleted calendar the person may restore.
    pub fn require_trashed(&self, id: i64) -> AppResult<&CalendarRow> {
        self.row(id, true).filter(|(_, l)| *l == Level::Manage).map(|(c, _)| c).ok_or_else(calendar_not_found)
    }

    /// Whose own calendar it is, if it is someone's.
    pub fn owner_of(&self, id: i64) -> Option<i64> {
        self.calendars.iter().find(|c| c.id == id).and_then(|c| c.owner_id)
    }

    pub fn own_calendar(&self) -> Option<i64> {
        self.calendars.iter().find(|c| self.person.is_some() && c.owner_id == self.person && self.level_of(c).is_some()).map(|c| c.id)
    }

    fn show(&self, c: &CalendarRow, level: Level) -> Calendar {
        let personal = c.kind == KIND_PERSONAL;
        Calendar {
            id: c.id,
            kind: c.kind.clone(),
            name: c.name.clone(),
            color: c.color.clone(),
            owner_id: c.owner_id,
            owner_name: None,
            own: personal && level == Level::Manage,
            share: personal.then(|| c.share.clone()),
            group_ids: self.grants.get(&c.id).cloned().unwrap_or_default(),
            access: level.as_str().into(),
        }
    }

    /// The person's own calendar first.
    pub fn calendars(&self) -> Vec<Calendar> {
        let live = self.calendars.iter().filter(|c| c.deleted_at.is_none());
        let mut all: Vec<Calendar> = live.filter_map(|c| Some(self.show(c, self.level_of(c)?))).collect();
        all.sort_by_key(|c| !c.own);
        all
    }

    pub fn calendar(&self, id: i64) -> AppResult<Calendar> {
        self.row(id, false).map(|(c, l)| self.show(c, l)).ok_or_else(calendar_not_found)
    }

    /// The calendars the person has switched on. Those of colleagues are
    /// off until then.
    pub async fn shown(&self) -> AppResult<Vec<i64>> {
        let chosen: HashMap<i64, bool> = match self.person {
            Some(person) => db::list_shown(&self.pool, person).await?.into_iter().collect(),
            None => HashMap::new(),
        };
        let shown = |c: &Calendar| chosen.get(&c.id).copied().unwrap_or(c.own || c.kind == KIND_TEAM);
        Ok(self.calendars().iter().filter(|c| shown(c)).map(|c| c.id).collect())
    }

    /// The suite's dates there are for the person, each with its app. Of the
    /// apps behind them only tiny-projects lets guests in (ADR 37).
    pub fn open_layers(&self) -> impl Iterator<Item = (&'static str, &'static str)> + use<> {
        let guest = matches!(self.viewer, Viewer::Guest { .. });
        // Without the roster nobody has shifts (ADR 99).
        let roster = tiny_core::features::on("time.roster");
        let there = move |kind: &str| kind != tiny_core::dates::SHIFT || roster;
        crate::suite::LAYERS.into_iter().filter(move |(kind, app)| there(kind) && (!guest || *app == "projects"))
    }

    /// Those of them the person sees: all until they switch one off.
    pub async fn layers(&self) -> AppResult<Vec<&'static str>> {
        let chosen: HashMap<String, bool> = match self.person {
            Some(person) => db::list_layers(&self.pool, person).await?.into_iter().collect(),
            None => HashMap::new(),
        };
        Ok(self.open_layers().map(|l| l.0).filter(|l| chosen.get(*l).copied().unwrap_or(true)).collect())
    }

    // ---- Events ----

    /// Whether the event's content is this person's to read.
    fn reads(&self, e: &EventRow, c: &CalendarRow, level: Level) -> bool {
        level >= Level::Read && (!e.private || self.is_theirs(e.created_by, c))
    }

    /// Whether they may keep an event in this calendar private.
    fn is_theirs(&self, created_by: Option<i64>, c: &CalendarRow) -> bool {
        self.person.is_some() && (c.owner_id == self.person || created_by == self.person)
    }

    pub fn check_private(&self, calendar: i64, created_by: Option<i64>) -> AppResult<()> {
        let c = self.require(calendar, Level::Edit)?;
        if self.is_theirs(created_by, c) {
            Ok(())
        } else {
            Err(validation_err(ValidationError::new("event-private-not-yours")))
        }
    }

    /// An event the person may read, and whether they may change it.
    pub async fn event(&self, id: i64) -> AppResult<(EventRow, bool)> {
        let mut conn = self.pool.acquire().await?;
        self.event_in(&mut conn, id, false).await
    }

    /// How many minutes before the event this person is reminded.
    pub async fn reminder(&self, event: i64) -> AppResult<Option<i64>> {
        match self.person {
            Some(person) => Ok(db::get_reminder(&self.pool, event, person).await?),
            None => Ok(None),
        }
    }

    /// The records an event is about. Only for an event from
    /// [`Reader::event`]: a link is part of its content.
    pub async fn links(&self, event: i64) -> AppResult<Vec<Record>> {
        let rows = db::list_links(&self.pool, event).await?;
        Ok(rows.into_iter().map(|(app, kind, id)| Record { app, kind, id }).collect())
    }

    /// Who is invited. Only for an event from [`Reader::event`], as with
    /// its links.
    pub async fn guests(&self, event: i64) -> AppResult<Vec<GuestRow>> {
        let mut conn = self.pool.acquire().await?;
        let mut guests = db::list_guests(&mut conn, event).await?;
        guests.retain(|g| !g.removed);
        Ok(guests)
    }

    /// The answers of its guests to single dates, for the same.
    pub async fn guest_dates(&self, event: i64) -> AppResult<Vec<DateRow>> {
        let mut conn = self.pool.acquire().await?;
        Ok(db::event_dates(&mut conn, event).await?)
    }

    /// The invitation an event in a calendar came from.
    pub async fn invitation_of(&self, event: i64) -> AppResult<Option<GuestRow>> {
        let mut conn = self.pool.acquire().await?;
        Ok(db::guest_of_copy(&mut conn, event).await?)
    }

    /// An invitation of this person, with the event as it is in the
    /// calendar of whoever invites, which they may not see otherwise.
    pub async fn invitation_in(&self, tx: &mut SqliteConnection, id: i64) -> AppResult<(GuestRow, EventRow)> {
        let guest = db::get_guest(tx, id).await?.filter(|g| self.person.is_some() && g.person_id == self.person && !g.removed);
        let guest = guest.ok_or_else(invitation_not_found)?;
        let event = self.event_behind(tx, &guest).await?;
        Ok((guest, event))
    }

    async fn event_behind(&self, tx: &mut SqliteConnection, guest: &GuestRow) -> AppResult<EventRow> {
        let event = db::get_event(tx, guest.event_id).await?.filter(|e| e.deleted_at.is_none());
        let live = |e: &EventRow| self.calendars.iter().any(|c| c.id == e.calendar_id && c.deleted_at.is_none());
        event.filter(live).ok_or_else(invitation_not_found)
    }

    /// Everything this person is invited to.
    pub async fn invitations(&self) -> AppResult<Vec<(GuestRow, EventRow)>> {
        let Some(person) = self.person else { return Ok(Vec::new()) };
        let mut conn = self.pool.acquire().await?;
        let mut all = Vec::new();
        for guest in db::invitations_of(&mut conn, person).await? {
            let event = self.event_behind(&mut conn, &guest).await?;
            all.push((guest, event));
        }
        Ok(all)
    }

    /// The events about a record that the person may read, the next ones
    /// first and then those that are over.
    pub async fn linked(&self, record: &Record, now: Timestamp, zone: &TimeZone) -> AppResult<LinkedEvents> {
        let mut found: Vec<(Timestamp, LinkedEvent)> = Vec::new();
        for row in db::events_linked(&self.pool, record).await? {
            if !self.row(row.calendar_id, false).is_some_and(|(c, level)| self.reads(&row, c, level)) {
                continue;
            }
            match next(&row, now, zone) {
                Ok(e) => found.push(e),
                Err(e) => tracing::error!(event_id = row.id, "an event can't be shown: {e}"),
            }
        }
        found.sort_by_key(|(at, e)| (e.over, if e.over { -at.as_second() } else { at.as_second() }));
        found.truncate(MAX_LINKED);
        let can_add = self.calendars.iter().any(|c| c.deleted_at.is_none() && self.level_of(c) >= Some(Level::Edit));
        Ok(LinkedEvents { events: found.into_iter().map(|(_, e)| e).collect(), can_add })
    }

    /// tiny-calendar's part of the suite's search. The filter says the same
    /// as [`Reader::reads`], so that what someone may not read doesn't take
    /// up places in the answer either.
    pub async fn search(&self, params: &SearchParams, fmt: &Fmt, zone: &TimeZone) -> AppResult<Vec<SearchHit>> {
        let live = self.calendars.iter().filter(|c| c.deleted_at.is_none());
        let may: Vec<String> = live
            .filter(|c| self.level_of(c) >= Some(Level::Read))
            .map(|c| match self.person {
                Some(me) if c.owner_id == Some(me) => format!("e.calendar_id = {}", c.id),
                Some(me) => format!("(e.calendar_id = {} AND (e.private = 0 OR e.created_by = {me}))", c.id),
                None => format!("(e.calendar_id = {} AND e.private = 0)", c.id),
            })
            .collect();
        if may.is_empty() {
            return Ok(Vec::new());
        }
        let filter = format!("s.record_id IN (SELECT e.id FROM events e WHERE e.deleted_at IS NULL AND ({}))", may.join(" OR "));
        let path = |_: &str, id: i64| Some(format!("/events/{id}"));
        let mut hits = search::search(&self.pool, params, &filter, path).await?;
        // Many events have the same title, so each says when it is.
        for hit in &mut hits {
            let (row, _) = self.event(hit.id).await?;
            if let Ok((_, e)) = next(&row, Timestamp::now(), zone) {
                let day = if e.time.all_day { fmt.date(&e.time.start) } else { fmt.datetime(&e.starts_at) };
                let gap = if hit.snippet.is_empty() { "" } else { " · " };
                hit.path = e.path;
                hit.snippet.insert(0, SnippetPart { text: format!("{day}{gap}"), hit: false });
            }
        }
        Ok(hits)
    }

    /// The same within a transaction, from the calendar or from the trash.
    pub async fn event_in(&self, tx: &mut SqliteConnection, id: i64, trashed: bool) -> AppResult<(EventRow, bool)> {
        let row = db::get_event(tx, id).await?.filter(|e| e.deleted_at.is_some() == trashed).ok_or_else(event_not_found)?;
        match self.row(row.calendar_id, false) {
            Some((c, level)) if self.reads(&row, c, level) => Ok((row, level >= Level::Edit)),
            _ => Err(event_not_found()),
        }
    }

    /// The same, to change it.
    pub async fn event_to_change(&self, tx: &mut SqliteConnection, id: i64, trashed: bool) -> AppResult<EventRow> {
        match self.event_in(tx, id, trashed).await? {
            (row, true) => Ok(row),
            _ => Err(AppError::Forbidden("this needs edit access to the calendar".into())),
        }
    }

    /// Everything in the window, by start, or only from some calendars.
    /// `zone` is the reader's.
    pub async fn entries(&self, from: Timestamp, to: Timestamp, only: Option<&[i64]>, zone: &TimeZone) -> AppResult<Vec<Entry>> {
        for id in only.unwrap_or_default() {
            self.row(*id, false).ok_or_else(calendar_not_found)?;
        }
        // Whole days and times without a zone are stored as if in UTC.
        let day = SignedDuration::from_hours(24);
        let (first, last) = (stamp(from.saturating_sub(day).unwrap_or(from)), stamp(to.saturating_add(day).unwrap_or(to)));
        let mut found: Vec<(Timestamp, Entry)> = Vec::new();
        for c in self.calendars.iter().filter(|c| c.deleted_at.is_none() && only.is_none_or(|ids| ids.contains(&c.id))) {
            let Some(level) = self.level_of(c) else { continue };
            let cancelled = db::cancelled_bookings(&self.pool, c.id).await?;
            for row in db::events_between(&self.pool, c.id, &first, &last).await? {
                let before = found.len();
                if let Err(e) = self.add(&mut found, &row, self.reads(&row, c, level), level >= Level::Edit, (from, to), zone) {
                    // One event we can't show must not hide the others.
                    tracing::error!(event_id = row.id, "an event can't be shown: {e}");
                }
                if cancelled.contains(&row.id) {
                    // Whoever booked it isn't coming, so the time is free.
                    let ones = found.split_off(before);
                    found.extend(ones.into_iter().filter_map(|(at, e)| match e {
                        Entry::Event(e) => Some((at, Entry::Event(EventEntry { free: true, ..e }))),
                        Entry::Busy(_) => None,
                    }));
                }
                if found.len() > MAX_ENTRIES {
                    return Err(validation_err(ValidationError::new("entries-too-many").arg("max", MAX_ENTRIES.to_string())));
                }
            }
            for (name, (start, end), all_day) in self.taken_outside(&self.pool, c, (from, to), zone).await? {
                let outside = (c.owner_id == self.person).then_some(name);
                let busy = BusyEntry { calendar_id: c.id, all_day, starts_at: stamp(start), ends_at: stamp(end), outside };
                found.push((start, Entry::Busy(busy)));
            }
        }
        found.sort_by_key(|(at, e)| (*at, e.calendar_id()));
        Ok(found.into_iter().map(|(_, e)| e).collect())
    }

    fn add(
        &self,
        found: &mut Vec<(Timestamp, Entry)>,
        row: &EventRow,
        reads: bool,
        can_edit: bool,
        (from, to): (Timestamp, Timestamp),
        zone: &TimeZone,
    ) -> tiny_ical::Result<()> {
        let series = Series::parse(&row.source)?;
        let repeating = series.is_repeating();
        for o in series.occurrences(from, to, zone)? {
            let (start, end) = o.when.instants(zone)?;
            let (starts_at, ends_at) = (stamp(start), stamp(end));
            let entry = if reads {
                Entry::Event(EventEntry {
                    calendar_id: row.calendar_id,
                    event_id: row.id,
                    occurrence: repeating.then(|| o.id.to_string()),
                    title: o.details.title.clone(),
                    location: o.details.location.clone(),
                    free: !o.details.busy,
                    private: row.private,
                    changed: o.changed,
                    time: time_of(&o.when),
                    starts_at,
                    ends_at,
                    can_edit,
                })
            } else if o.details.busy {
                Entry::Busy(BusyEntry { calendar_id: row.calendar_id, all_day: o.when.all_day(), starts_at, ends_at, outside: None })
            } else {
                continue;
            };
            found.push((start, entry));
        }
        Ok(())
    }

    /// What the owner of a calendar has planned elsewhere, by the name of
    /// the calendar there (ADR 95). Whoever sees when they are busy sees
    /// these hours too, but not the name.
    async fn taken_outside(
        &self,
        conn: impl SqliteExecutor<'_>,
        c: &CalendarRow,
        (from, to): (Timestamp, Timestamp),
        zone: &TimeZone,
    ) -> AppResult<Vec<(String, (Timestamp, Timestamp), bool)>> {
        let Some(owner) = c.owner_id else { return Ok(Vec::new()) };
        let day = SignedDuration::from_hours(24);
        let (first, last) = (stamp(from.saturating_sub(day).unwrap_or(from)), stamp(to.saturating_add(day).unwrap_or(to)));
        let mut found = Vec::new();
        for (kind, name, time) in db::outside_times(conn, owner, &first, &last).await? {
            if !crate::outside::is_on(&kind) {
                continue;
            }
            match instants(&time, zone) {
                Some((start, end)) if start < to && end > from => found.push((name, (start, end), time.all_day)),
                Some(_) => {}
                None => tracing::error!("a stored time of an outside calendar can't be read"),
            }
        }
        Ok(found)
    }

    /// When this person is taken in their own calendar, for their booking
    /// page: hours and nothing else. Whole days are by their own clock.
    /// Within a transaction, so that nobody takes a time in between.
    pub async fn own_taken(
        &self,
        tx: &mut SqliteConnection,
        (from, to): (Timestamp, Timestamp),
        zone: &TimeZone,
    ) -> AppResult<Vec<(Timestamp, Timestamp)>> {
        let own = self.own_calendar().ok_or_else(calendar_not_found)?;
        let c = self.calendars.iter().find(|c| c.id == own).ok_or_else(calendar_not_found)?;
        let day = SignedDuration::from_hours(24);
        let (first, last) = (stamp(from.saturating_sub(day).unwrap_or(from)), stamp(to.saturating_add(day).unwrap_or(to)));
        let cancelled = db::cancelled_bookings(&mut *tx, own).await?;
        let mut taken = Vec::new();
        for row in db::events_between(&mut *tx, own, &first, &last).await? {
            if cancelled.contains(&row.id) {
                continue;
            }
            let mut add = || -> tiny_ical::Result<()> {
                for o in Series::parse(&row.source)?.occurrences(from, to, zone)?.into_iter().filter(|o| o.details.busy) {
                    taken.push(o.when.instants(zone)?);
                }
                Ok(())
            };
            if let Err(e) = add() {
                tracing::error!(event_id = row.id, "an event doesn't count for the booking page: {e}");
            }
        }
        taken.extend(self.taken_outside(&mut *tx, c, (from, to), zone).await?.into_iter().map(|(_, time, _)| time));
        Ok(taken)
    }

    /// What someone outside wrote when they booked an event. Only for one
    /// from [`Reader::event`].
    pub async fn booking(&self, event: i64) -> AppResult<Option<BookingRow>> {
        Ok(db::booking_of(&self.pool, event).await?)
    }

    /// The calendars this person keeps elsewhere.
    pub async fn outside(&self) -> AppResult<Vec<OutsideRow>> {
        match self.person {
            Some(person) => Ok(db::list_outside(&self.pool, person).await?),
            None => Ok(Vec::new()),
        }
    }

    /// The person's own subscription to a calendar.
    pub async fn feed_info(&self, calendar: i64) -> AppResult<Option<Feed>> {
        self.require(calendar, Level::Busy)?;
        let Some(person) = self.person else { return Ok(None) };
        let found = db::get_feed(&self.pool, calendar, person).await?;
        Ok(found.map(|(created_at, used_at)| Feed { created_at, used_at, url: None }))
    }

    /// A calendar for a subscription, from a year ago on. What the person
    /// may not read is taken time under the title `busy`, up to a year
    /// ahead: only its hours leave the calendar, not even that some of them
    /// belong to one series.
    pub async fn feed(&self, calendar: i64, busy: &str, now: Timestamp, zone: &TimeZone) -> AppResult<Vec<Series>> {
        let (c, level) = self.row(calendar, false).ok_or_else(calendar_not_found)?;
        let year = SignedDuration::from_hours(FEED_DAYS * 24);
        let (from, to) = (now.saturating_sub(year).unwrap_or(now), now.saturating_add(year).unwrap_or(now));
        let mut series = Vec::new();
        let mut taken = BTreeSet::new();
        let cancelled = db::cancelled_bookings(&self.pool, c.id).await?;
        for row in db::events_between(&self.pool, c.id, &stamp(from), "9999").await? {
            let mut add = || -> tiny_ical::Result<()> {
                let one = Series::parse(&row.source)?;
                if self.reads(&row, c, level) {
                    series.push(one);
                    return Ok(());
                }
                if cancelled.contains(&row.id) {
                    return Ok(());
                }
                for o in one.occurrences(from, to, zone)?.into_iter().filter(|o| o.details.busy) {
                    let (start, end) = o.when.instants(zone)?;
                    taken.insert((start, end, o.when.all_day()));
                }
                Ok(())
            };
            if let Err(e) = add() {
                // One event we can't show must not hide the others.
                tracing::error!(event_id = row.id, "an event can't be shown: {e}");
            }
            if taken.len() > MAX_ENTRIES {
                return Err(validation_err(ValidationError::new("entries-too-many").arg("max", MAX_ENTRIES.to_string())));
            }
        }
        // Its owner has these where they come from. Sending them back could
        // go round in circles.
        if c.owner_id != self.person {
            taken.extend(
                self.taken_outside(&self.pool, c, (from, to), zone)
                    .await?
                    .into_iter()
                    .map(|(_, (start, end), all_day)| (start, end, all_day)),
            );
        }
        for (start, end, all_day) in taken {
            series.push(taken_time(calendar, busy, (start, end, all_day), zone).map_err(ical_err)?);
        }
        Ok(series)
    }

    // ---- Calendar programs (ADR 92) ----

    /// The calendars for the person's programs: those whose events they may
    /// read. The mere busy times of all colleagues stay on our pages.
    pub fn synced(&self) -> Vec<Synced> {
        let live = self.calendars.iter().filter(|c| c.deleted_at.is_none());
        let readable = live.filter_map(|c| Some((c, self.level_of(c).filter(|l| *l >= Level::Read)?)));
        let mut all: Vec<Synced> = readable.map(|(c, level)| Synced { calendar: self.show(c, level), level, seq: c.seq }).collect();
        all.sort_by_key(|c| !c.calendar.own);
        all
    }

    /// The events of a calendar that the person may read, with the names
    /// that end their addresses; all, or those that take place in a window.
    /// Private ones of others are missing: under an address of their own
    /// they would be there to be changed.
    pub async fn dav_events(
        &self,
        calendar: i64,
        window: Option<(Option<Timestamp>, Option<Timestamp>, &TimeZone)>,
    ) -> AppResult<Vec<(String, EventRow)>> {
        let c = self.require(calendar, Level::Read)?;
        let names: HashMap<String, String> = db::dav_names(&self.pool, calendar).await?.into_iter().collect();
        let day = SignedDuration::from_hours(24);
        let (from, to) = window.map_or((None, None), |(from, to, _)| (from, to));
        // Whole days and times without a zone are stored as if in UTC.
        let first = from.map_or(String::new(), |t| stamp(t.saturating_sub(day).unwrap_or(t)));
        let last = to.map_or("9999".into(), |t| stamp(t.saturating_add(day).unwrap_or(t)));
        let mut found = Vec::new();
        for row in db::events_between(&self.pool, calendar, &first, &last).await? {
            if !self.reads(&row, c, Level::Read) {
                continue;
            }
            if let (Some((_, _, zone)), Some(from), Some(to)) = (window, from, to) {
                // One we can't count out is rather shown than hidden.
                if Series::parse(&row.source).and_then(|s| s.occurrences(from, to, zone)).is_ok_and(|o| o.is_empty()) {
                    continue;
                }
            }
            found.push((names.get(&row.uid).cloned().unwrap_or_else(|| default_name(&row.uid)), row));
        }
        Ok(found)
    }

    /// The event at an address, if the person may read it.
    pub async fn dav_event(&self, calendar: i64, name: &str) -> AppResult<Option<EventRow>> {
        let mut conn = self.pool.acquire().await?;
        Ok(self.dav_event_in(&mut conn, calendar, name).await?.filter(|(_, reads)| *reads).map(|(row, _)| row))
    }

    /// The same within a transaction, and whether they may read it.
    pub async fn dav_event_in(&self, tx: &mut SqliteConnection, calendar: i64, name: &str) -> AppResult<Option<(EventRow, bool)>> {
        let c = self.require(calendar, Level::Read)?;
        let mut uid = db::dav_uid(tx, calendar, name).await?;
        if uid.is_none() {
            let stem = name.strip_suffix(".ics").unwrap_or(name);
            uid = if default_name(stem) != name {
                None
            } else if db::uid_in_use(tx, calendar, stem).await? {
                Some(stem.to_string())
            } else if stem.len() == 64 {
                // Perhaps the hash of a uid that doesn't fit into an address.
                db::uids(tx, calendar).await?.into_iter().find(|uid| default_name(uid) == name)
            } else {
                None
            };
            if let Some(found) = &uid {
                if db::dav_name(tx, calendar, found).await?.is_some_and(|own| own != name) {
                    uid = None;
                }
            }
        }
        let Some(uid) = uid else { return Ok(None) };
        let row = db::event_by_uid(tx, calendar, &uid).await?;
        Ok(row.map(|row| {
            let reads = self.reads(&row, c, Level::Read);
            (row, reads)
        }))
    }

    /// What changed since the counter was at `seq`: the event, or nothing
    /// for one that is gone or that the person may not read (any more).
    pub async fn dav_changes(&self, calendar: i64, seq: i64) -> AppResult<Vec<(String, Option<EventRow>)>> {
        let changed = db::changed_since(&self.pool, calendar, seq).await?;
        if changed.is_empty() {
            return Ok(Vec::new());
        }
        let mut there: HashMap<String, EventRow> = self.dav_events(calendar, None).await?.into_iter().collect();
        let names: HashMap<String, String> = db::dav_names(&self.pool, calendar).await?.into_iter().collect();
        let mut found = Vec::new();
        for uid in changed {
            let name = names.get(&uid).cloned().unwrap_or_else(|| default_name(&uid));
            match there.remove(&name) {
                Some(row) if row.uid == uid => found.push((name, Some(row))),
                // Another event has taken over the name.
                Some(row) => _ = there.insert(name, row),
                None if found.iter().any(|(n, _)| *n == name) => {}
                None => found.push((name, None)),
            }
        }
        Ok(found)
    }

    /// What the person may restore, last deleted first.
    pub async fn trash(&self) -> AppResult<Trash> {
        let mut trash = Trash::default();
        for c in &self.calendars {
            let Some(level) = self.level_of(c) else { continue };
            if let Some(at) = c.deleted_at.clone() {
                if level == Level::Manage {
                    trash.calendars.push(TrashedCalendar { id: c.id, name: c.name.clone(), deleted_at: at });
                }
            } else if level >= Level::Edit {
                let rows = db::trashed_events(&self.pool, c.id).await?;
                trash.events.extend(rows.into_iter().filter(|e| self.reads(e, c, level)).map(|e| TrashedEvent {
                    id: e.id,
                    calendar_id: e.calendar_id,
                    title: e.title,
                    starts_at: e.starts_at,
                    deleted_at: e.deleted_at.unwrap_or_default(),
                }));
            }
        }
        trash.calendars.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        trash.events.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        Ok(trash)
    }
}

/// A calendar as a program on a phone has it.
pub struct Synced {
    pub calendar: Calendar,
    /// At least [`Level::Read`].
    pub level: Level,
    /// The counter of its changes.
    pub seq: i64,
}

impl Synced {
    /// A colleague's calendar that is only to be read.
    pub fn without_alarms(&self) -> bool {
        self.calendar.kind == KIND_PERSONAL && !self.calendar.own && self.level < Level::Edit
    }

    /// Names the text of [`Self::source`]. Without alarms it is another one:
    /// whoever may change the event from now on has to fetch it first, or
    /// would send it back without the owner's alarms.
    pub fn etag(&self, row: &EventRow) -> String {
        if self.without_alarms() {
            format!("{}-r", row.etag)
        } else {
            row.etag.clone()
        }
    }

    /// The event's iCalendar text. A colleague's alarms don't ring for
    /// others, unless they may change the event and would send it back
    /// without them.
    pub fn source(&self, row: &EventRow) -> String {
        if !self.without_alarms() {
            return row.source.clone();
        }
        match Series::parse(&row.source) {
            Ok(series) => series.without_alarms().to_ics(),
            Err(_) => row.source.clone(),
        }
    }
}

/// What an event's address ends in, unless a program named it: the uid, or
/// its hash if that isn't fit for an address.
pub fn default_name(uid: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '+' | '~');
    if !uid.is_empty() && uid.len() <= 200 && !uid.starts_with('.') && uid.chars().all(plain) {
        format!("{uid}.ics")
    } else {
        format!("{}.ics", fundament_auth::token::hash(uid))
    }
}

/// From when to when a time elsewhere lasts; whole days by the reader's zone.
fn instants(time: &OutsideTime, zone: &TimeZone) -> Option<(Timestamp, Timestamp)> {
    let at = |text: &str| -> Option<Timestamp> {
        if time.all_day {
            zone.to_timestamp(text.parse::<jiff::civil::Date>().ok()?.at(0, 0, 0, 0)).ok()
        } else {
            text.parse().ok()
        }
    };
    Some((at(&time.starts_at)?, at(&time.ends_at)?))
}

/// How far a subscription goes back, and ahead with taken time.
const FEED_DAYS: i64 = 366;

/// Taken time as an event of its own. It is the same each time it is
/// fetched, down to its uid.
fn taken_time(
    calendar: i64,
    title: &str,
    (start, end, all_day): (Timestamp, Timestamp, bool),
    zone: &TimeZone,
) -> tiny_ical::Result<Series> {
    let when = if all_day {
        When::AllDay { start: zone.to_datetime(start).date(), end: zone.to_datetime(end).date() }
    } else {
        let at = |t: Timestamp| Moment::new(TimeZone::UTC.to_datetime(t), Some(Zone::utc()));
        When::Timed { start: at(start)?, end: at(end)? }
    };
    let uid = format!("busy-{calendar}-{}-{}@tiny-calendar", start.as_second(), end.as_second());
    let details = Details { title: title.to_string(), ..Details::default() };
    Series::new(&uid, &details, &when, None, Timestamp::UNIX_EPOCH)
}

/// Most events in [`Reader::linked`].
const MAX_LINKED: usize = 20;

/// An event with the occurrence that is on or comes next, or else the last
/// one, as far as a good year lies between.
fn next(row: &EventRow, now: Timestamp, zone: &TimeZone) -> AppResult<(Timestamp, LinkedEvent)> {
    let series = series_of(row)?;
    let year = SignedDuration::from_hours(MAX_WINDOW_DAYS * 24);
    let (before, after) = (now.saturating_sub(year).unwrap_or(now), now.saturating_add(year).unwrap_or(now));
    let mut found = series.occurrences(now, after, zone).map_err(ical_err)?.into_iter().next();
    if found.is_none() {
        found = series.occurrences(before, now, zone).map_err(ical_err)?.into_iter().last();
    }
    // The address leads to the date that is shown, not to the first one.
    let at = found.as_ref().filter(|_| series.is_repeating()).map(|o| urlencode(&o.id.to_string()));
    let (when, title, location) = match found {
        Some(o) => (o.when, o.details.title.clone(), o.details.location.clone()),
        None => (series.when().map_err(ical_err)?, series.details().title, series.details().location),
    };
    let (start, end) = when.instants(zone).map_err(ical_err)?;
    let event = LinkedEvent {
        event_id: row.id,
        title,
        location,
        repeating: series.is_repeating(),
        over: end < now,
        time: time_of(&when),
        starts_at: stamp(start),
        path: format!("/events/{}{}", row.id, at.map(|at| format!("?occurrence={at}")).unwrap_or_default()),
    };
    Ok((start, event))
}

/// The stored series. We wrote it, so a failure is ours.
pub fn series_of(row: &EventRow) -> AppResult<Series> {
    Series::parse(&row.source).map_err(|e| {
        tracing::error!(event_id = row.id, "a stored event can't be read: {e}");
        ical_err(e)
    })
}

#[cfg(test)]
mod tests {
    /// Handlers read calendars and events only through a Reader.
    #[test]
    fn handlers_read_through_the_reader() {
        let reads = [
            "db::list_calendars(",
            "db::list_grants(",
            "db::events_between(",
            "db::get_event(",
            "db::trashed_events(",
            "db::list_shown(",
            "db::get_reminder(",
            "db::list_layers(",
            "db::list_links(",
            "db::get_feed(",
            "db::dav_names(",
            "db::dav_uid(",
            "db::event_by_uid(",
            "db::changed_since(",
            "db::events_linked(",
            "db::invitations_of(",
            "db::guest_by_token(",
            "db::outside_times(",
            "db::list_outside(",
            "db::booking_of(",
            "db::cancelled_bookings(",
            "search::search(",
        ];
        let files = |dir: &str| -> Vec<_> { std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|f| f.is_file()).collect() };
        let mut all = files(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        all.extend(files(concat!(env!("CARGO_MANIFEST_DIR"), "/src/web")));
        all.extend(files(concat!(env!("CARGO_MANIFEST_DIR"), "/src/dav")));
        for f in all.into_iter().filter(|f| !f.ends_with("access.rs")) {
            let src = std::fs::read_to_string(&f).unwrap();
            for r in reads {
                assert!(!src.contains(r), "{} calls {r} directly; use access::Reader", f.display());
            }
        }
    }
}
