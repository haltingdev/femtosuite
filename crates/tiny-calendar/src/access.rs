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

use std::collections::HashMap;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use sqlx::{SqliteConnection, SqlitePool};
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::access::Viewer;
use tiny_core::error::{AppError, AppResult};
use tiny_ical::Series;

use crate::convert::{ical_err, stamp, time_of};
use crate::db::{self, CalendarRow, EventRow};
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
                db::insert_personal(pool, id, DEFAULT_COLOR, &stamp(Timestamp::now())).await?;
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

    /// Everything in the window, by start. `zone` is the reader's.
    pub async fn entries(&self, from: Timestamp, to: Timestamp, only: Option<i64>, zone: &TimeZone) -> AppResult<Vec<Entry>> {
        if let Some(id) = only {
            self.row(id, false).ok_or_else(calendar_not_found)?;
        }
        // Whole days and times without a zone are stored as if in UTC.
        let day = SignedDuration::from_hours(24);
        let (first, last) = (stamp(from.saturating_sub(day).unwrap_or(from)), stamp(to.saturating_add(day).unwrap_or(to)));
        let mut found: Vec<(Timestamp, Entry)> = Vec::new();
        for c in self.calendars.iter().filter(|c| c.deleted_at.is_none() && only.is_none_or(|id| id == c.id)) {
            let Some(level) = self.level_of(c) else { continue };
            for row in db::events_between(&self.pool, c.id, &first, &last).await? {
                if let Err(e) = self.add(&mut found, &row, self.reads(&row, c, level), level >= Level::Edit, (from, to), zone) {
                    // One event we can't show must not hide the others.
                    tracing::error!(event_id = row.id, "an event can't be shown: {e}");
                }
                if found.len() > MAX_ENTRIES {
                    return Err(validation_err(ValidationError::new("entries-too-many").arg("max", MAX_ENTRIES.to_string())));
                }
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
                Entry::Busy(BusyEntry { calendar_id: row.calendar_id, all_day: o.when.all_day(), starts_at, ends_at })
            } else {
                continue;
            };
            found.push((start, entry));
        }
        Ok(())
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
        let reads = ["db::list_calendars(", "db::list_grants(", "db::events_between(", "db::get_event(", "db::trashed_events("];
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|f| !f.ends_with("access.rs")) {
            let src = std::fs::read_to_string(&f).unwrap();
            for r in reads {
                assert!(!src.contains(r), "{} calls {r} directly; use access::Reader", f.display());
            }
        }
    }
}
