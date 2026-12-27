//! Changes to calendars and events. Each change of an event reads, checks
//! and writes in one transaction, and counts in its calendar.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};
use sqlx::SqliteConnection;
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_core::web::random_token;
use tiny_ical::{OccurrenceId, Series, When};

use crate::access::{self, calendar_not_found, event_not_found, series_of, Level, Reader};
use crate::convert::{details_of, fields_of, ical_err, repeat_in, stamp, when_of};
use crate::db::{self, EventData, EventRow};
use crate::i18n::validation_err;
use crate::{invitations, AppState};

// ---- Calendars ----

/// Members and admins; guests use what is shared with them.
pub(crate) fn member(by: Option<&Caller>) -> AppResult<&Caller> {
    match by {
        Some(c) if c.is_guest() => Err(AppError::Forbidden("not for guests".into())),
        Some(c @ (Caller::User(_) | Caller::AuthDisabled)) => Ok(c),
        Some(Caller::Stack) => Err(AppError::Forbidden("only for people".into())),
        _ => Err(AppError::Unauthorized("authentication required".into())),
    }
}

/// Calendars with their owners' names, which tiny-auth knows.
pub async fn calendars(state: &AppState, by: Option<&Caller>) -> AppResult<Vec<Calendar>> {
    Ok(with_owners(state, Reader::new(&state.pool, by).await?.calendars()).await)
}

pub async fn with_owners(state: &AppState, mut all: Vec<Calendar>) -> Vec<Calendar> {
    if all.iter().any(|c| c.owner_id.is_some()) {
        match state.auth.list_users().await {
            Ok(users) => {
                let users = users.unwrap_or_default();
                for c in &mut all {
                    c.owner_name = users.iter().find(|u| Some(u.id) == c.owner_id).map(|u| u.name.clone());
                }
            }
            // The times matter more than the names.
            Err(e) => tracing::warn!("asking for the names of the calendars' owners failed: {e}"),
        }
    }
    all
}

/// Checked, sorted, without doubles. Whoever isn't an admin keeps one of
/// their own groups, so that nobody locks themselves out.
async fn check_groups(state: &AppState, by: &Caller, groups: &[i64]) -> AppResult<Vec<i64>> {
    let mut groups = groups.to_vec();
    groups.sort_unstable();
    groups.dedup();
    if !by.is_admin() && !groups.is_empty() && !groups.iter().any(|g| by.groups().contains(g)) {
        return Err(validation_err(ValidationError::new("access-keep-own-group")));
    }
    if let Ok(Some(known)) = state.auth.list_groups().await {
        if let Some(unknown) = groups.iter().find(|g| !known.iter().any(|k| k.id == **g)) {
            return Err(validation_err(ValidationError::new("access-group-unknown").arg("id", unknown.to_string())));
        }
    }
    Ok(groups)
}

pub async fn create_calendar(state: &AppState, by: Option<&Caller>, input: &NewCalendar) -> AppResult<Calendar> {
    let who = member(by)?;
    let color = input.color.as_deref().unwrap_or(DEFAULT_COLOR);
    validate_name(&input.name).and_then(|()| validate_color(color)).map_err(validation_err)?;
    let groups = check_groups(state, who, &input.group_ids).await?;
    let mut tx = begin_write(&state.pool).await?;
    let now = stamp(Timestamp::now());
    let id = db::insert_team(&mut tx, input.name.trim(), &color.to_ascii_lowercase(), access::person(by), &now).await?;
    db::set_groups(&mut tx, id, &groups).await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "calendar.created", calendar_id = id, groups = ?groups, by = %who.label());
    Reader::new(&state.pool, by).await?.calendar(id)
}

pub async fn update_calendar(state: &AppState, by: Option<&Caller>, id: i64, input: &CalendarInput) -> AppResult<Calendar> {
    let r = Reader::new(&state.pool, by).await?;
    let row = r.require(id, Level::Manage)?;
    validate_color(&input.color).map_err(validation_err)?;
    let name = if row.kind == KIND_TEAM {
        validate_name(&input.name).map_err(validation_err)?;
        input.name.trim()
    } else {
        ""
    };
    db::update_calendar(&state.pool, id, name, &input.color.to_ascii_lowercase()).await?;
    Reader::new(&state.pool, by).await?.calendar(id)
}

pub async fn set_access(state: &AppState, by: Option<&Caller>, id: i64, input: &CalendarAccess) -> AppResult<Calendar> {
    let r = Reader::new(&state.pool, by).await?;
    let row = r.require(id, Level::Manage)?;
    let who = member(by)?;
    match (row.kind.as_str(), &input.share, &input.group_ids) {
        (KIND_PERSONAL, Some(share), None) if SHARES.contains(&share.as_str()) => {
            db::set_share(&state.pool, id, share).await?;
            tracing::info!(target: "audit", log = "audit", event = "record.access_changed", app = "calendar", kind = "calendar", id, share = %share, by = %who.label());
        }
        (KIND_TEAM, None, Some(groups)) => {
            let groups = check_groups(state, who, groups).await?;
            let mut tx = begin_write(&state.pool).await?;
            db::set_groups(&mut tx, id, &groups).await?;
            tx.commit().await?;
            tracing::info!(target: "audit", log = "audit", event = "record.access_changed", app = "calendar", kind = "calendar", id, groups = ?groups, by = %who.label());
        }
        _ => return Err(validation_err(ValidationError::new("calendar-access-invalid"))),
    }
    Reader::new(&state.pool, by).await?.calendar(id)
}

/// To the trash, with its events. A personal calendar stays.
pub async fn delete_calendar(state: &AppState, by: Option<&Caller>, id: i64) -> AppResult<()> {
    let r = Reader::new(&state.pool, by).await?;
    if r.require(id, Level::Manage)?.kind == KIND_PERSONAL {
        return Err(validation_err(ValidationError::new("calendar-personal-stays")));
    }
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    db::set_calendar_deleted(&mut tx, id, Some(&stamp(now))).await?;
    for row in db::events_with_guests(&mut tx, id).await? {
        invitations::event_deleted(&mut tx, &row, now).await?;
    }
    tx.commit().await?;
    let label = by.map(Caller::label).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "calendar.deleted", calendar_id = id, by = %label);
    Ok(())
}

pub async fn restore_calendar(state: &AppState, by: Option<&Caller>, id: i64) -> AppResult<Calendar> {
    Reader::new(&state.pool, by).await?.require_trashed(id)?;
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    db::set_calendar_deleted(&mut tx, id, None).await?;
    for row in db::events_with_guests(&mut tx, id).await? {
        invitations::event_restored(&mut tx, &row, now).await?;
    }
    tx.commit().await?;
    let label = by.map(Caller::label).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "calendar.restored", calendar_id = id, by = %label);
    Reader::new(&state.pool, by).await?.calendar(id)
}

// ---- Events ----

/// The columns for a series. An event nobody can ever see is refused.
fn data_of(series: &Series) -> AppResult<EventData> {
    let (start, end) = series.bounds(&TimeZone::UTC).map_err(ical_err)?.ok_or_else(|| ical_err(tiny_ical::Error::NoEvent))?;
    Ok(EventData {
        uid: series.uid().to_string(),
        source: series.to_ics(),
        title: series.details().title,
        starts_at: stamp(start),
        ends_at: end.map(stamp),
        private: series.is_private(),
        search_text: search_text(series),
    })
}

/// Place and notes, and the titles of single occurrences that differ.
fn search_text(series: &Series) -> String {
    let title = series.details().title;
    let mut texts: Vec<String> = Vec::new();
    for d in series.all_details() {
        for text in [d.title, d.location, d.notes] {
            if !text.is_empty() && text != title && !texts.contains(&text) {
                texts.push(text);
            }
        }
    }
    texts.join("\n")
}

fn event_of(row: &EventRow, series: &Series, can_edit: bool) -> AppResult<Event> {
    let (when, repeat) = (series.when().map_err(ical_err)?, series.repeat().map_err(ical_err)?);
    Ok(Event {
        id: row.id,
        calendar_id: row.calendar_id,
        uid: row.uid.clone(),
        etag: row.etag.clone(),
        event: fields_of(&series.details(), &when, repeat.as_ref()),
        repeating: series.is_repeating(),
        can_edit,
        created_by: row.created_by,
        updated_at: row.updated_at.clone(),
        reminder_minutes: None,
        links: Vec::new(),
        guests: Vec::new(),
        invitation: None,
    })
}

pub async fn event(r: &Reader, id: i64) -> AppResult<Event> {
    let (row, can_edit) = r.event(id).await?;
    with_own(r, event_of(&row, &series_of(&row)?, can_edit)?, None).await
}

/// What is kept next to the event: the person's reminder, links, guests,
/// and their answer if it is an invitation.
async fn with_own(r: &Reader, mut event: Event, at: Option<OccurrenceId>) -> AppResult<Event> {
    let id = event.id;
    event.reminder_minutes = r.reminder(id).await?;
    event.links = r.links(id).await?.iter().map(Record::to_string).collect();
    event.guests = invitations::guests(r, id, event.can_edit, at).await?;
    if let Some(g) = r.invitation_of(id).await? {
        event.can_edit = false;
        if g.person_id == r.person() {
            let answer = invitations::answer_at(&g, &r.guest_dates(g.event_id).await?, at);
            event.invitation = Some(OwnInvitation { id: g.id, answer, invited_by: g.invited_by });
        }
    }
    Ok(event)
}

/// One occurrence with its own details and time, as a form needs it.
pub async fn occurrence(r: &Reader, id: i64, occurrence: &str) -> AppResult<Event> {
    let (row, can_edit) = r.event(id).await?;
    let series = series_of(&row)?;
    let one = series.occurrence(occurrence_id(Some(occurrence))?).map_err(ical_err)?;
    let mut event = with_own(r, event_of(&row, &series, can_edit)?, Some(one.id)).await?;
    event.event = EventFields { repeat: event.event.repeat, ..fields_of(&one.details, &one.when, None) };
    Ok(event)
}

/// The event's iCalendar source.
pub async fn source(r: &Reader, id: i64) -> AppResult<String> {
    Ok(r.event(id).await?.0.source)
}

pub(crate) fn occurrence_id(text: Option<&str>) -> AppResult<OccurrenceId> {
    let text = text.ok_or_else(|| validation_err(ValidationError::new("event-occurrence-required")))?;
    text.parse().map_err(ical_err)
}

/// Stores a new series in a calendar.
pub(crate) async fn insert(tx: &mut SqliteConnection, calendar: i64, series: &Series, by: Option<i64>, now: Timestamp) -> AppResult<i64> {
    insert_data(tx, calendar, data_of(series)?, by, now).await
}

async fn insert_data(tx: &mut SqliteConnection, calendar: i64, data: EventData, by: Option<i64>, now: Timestamp) -> AppResult<i64> {
    if !db::note_change(tx, calendar, &data.uid, false).await? {
        return Err(calendar_not_found());
    }
    Ok(db::insert_event(tx, calendar, &data, &random_token(), by, &stamp(now)).await?)
}

pub async fn create_event(state: &AppState, r: &Reader, input: &NewEvent, zone: &TimeZone) -> AppResult<Event> {
    let calendar = input.calendar_id.or_else(|| r.own_calendar()).ok_or_else(calendar_not_found)?;
    r.require(calendar, Level::Edit)?;
    input.event.validate().map_err(validation_err)?;
    Reminder { minutes: input.reminder_minutes }.validate().map_err(validation_err)?;
    if input.event.private {
        r.check_private(calendar, r.person())?;
    }
    let links = input.links.iter().map(|l| Record::parse(l)).collect::<Result<Vec<_>, _>>().map_err(validation_err)?;
    let when = when_of(&input.event.time, None, zone)?;
    let repeat = input.event.repeat.as_ref().map(repeat_in).transpose()?;
    let now = Timestamp::now();
    let series = Series::new(&random_token(), &details_of(&input.event), &when, repeat.as_ref(), now).map_err(ical_err)?;
    let mut tx = begin_write(&state.pool).await?;
    let id = insert(&mut tx, calendar, &series, r.person(), now).await?;
    if let (Some(person), Some(minutes)) = (r.person(), input.reminder_minutes) {
        db::set_reminder(&mut tx, id, person, Some(minutes), &stamp(now)).await?;
    }
    for link in &links {
        link_in(&mut tx, id, link).await?;
    }
    tx.commit().await?;
    event(r, id).await
}

/// Reads the event to change it, and refuses if it isn't the one the
/// person saw.
async fn open(r: &Reader, tx: &mut SqliteConnection, id: i64, target: &Target) -> AppResult<(EventRow, Series)> {
    let row = r.event_to_change(tx, id, false).await?;
    if target.etag.as_ref().is_some_and(|etag| *etag != row.etag) {
        return Err(AppError::Conflict("the event changed since it was read".into()));
    }
    let series = series_of(&row)?;
    Ok((row, series))
}

/// The same, for a change that isn't open to whoever accepted an
/// invitation: the event is its organiser's.
async fn open_own(r: &Reader, tx: &mut SqliteConnection, id: i64, target: &Target) -> AppResult<(EventRow, Series)> {
    let opened = open(r, tx, id, target).await?;
    match db::guest_of_copy(tx, id).await? {
        Some(_) => Err(validation_err(ValidationError::new("event-is-invitation"))),
        None => Ok(opened),
    }
}

/// Writes a changed series back, and tells its guests.
async fn save(tx: &mut SqliteConnection, r: &Reader, row: &EventRow, series: &Series, now: Timestamp) -> AppResult<()> {
    let data = data_of(series)?;
    if data.private {
        r.check_private(row.calendar_id, row.created_by)?;
    }
    write_data(tx, row, &data, now).await?;
    invitations::event_changed(tx, row, series, now).await
}

/// Writes a series without a look at who may, or who is invited.
pub(crate) async fn write(tx: &mut SqliteConnection, row: &EventRow, series: &Series, now: Timestamp) -> AppResult<()> {
    write_data(tx, row, &data_of(series)?, now).await
}

async fn write_data(tx: &mut SqliteConnection, row: &EventRow, data: &EventData, now: Timestamp) -> AppResult<()> {
    if !db::note_change(tx, row.calendar_id, &row.uid, false).await? {
        return Err(event_not_found());
    }
    db::recheck_reminders(tx, row.id).await?;
    Ok(db::update_event(tx, row.id, data, &random_token(), &stamp(now)).await?)
}

/// Changes an event. The answer is the event that holds the change: for
/// `following` a new one.
pub async fn update_event(state: &AppState, r: &Reader, id: i64, change: &EventChange, zone: &TimeZone) -> AppResult<Event> {
    change.event.validate().map_err(validation_err)?;
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let (row, mut series) = open_own(r, &mut tx, id, &change.target).await?;
    let details = details_of(&change.event);
    let repeat = change.event.repeat.as_ref().map(repeat_in).transpose()?;
    let time = &change.event.time;
    let mut changed = id;
    match change.target.scope.as_deref().unwrap_or(SCOPE_ALL) {
        SCOPE_ALL => {
            let when = when_of(time, Some(&series.when().map_err(ical_err)?), zone)?;
            series.update_all(&details, &when, repeat.as_ref(), now).map_err(ical_err)?;
        }
        SCOPE_ONE => {
            let at = occurrence_id(change.target.occurrence.as_deref())?;
            let was = series.occurrence(at).map_err(ical_err)?;
            series.update_one(at, &details, &when_of(time, Some(&was.when), zone)?, now).map_err(ical_err)?;
        }
        SCOPE_FOLLOWING => {
            let at = occurrence_id(change.target.occurrence.as_deref())?;
            let was = series.occurrence(at).map_err(ical_err)?;
            let when = when_of(time, Some(&was.when), zone)?;
            let moved = when != was.when || repeat != series.repeat().map_err(ical_err)?;
            let after = series.update_following(at, &details, &when, repeat.as_ref(), &random_token(), now).map_err(ical_err)?;
            if let Some(after) = after {
                if after.is_private() {
                    r.check_private(row.calendar_id, row.created_by)?;
                }
                changed = insert(&mut tx, row.calendar_id, &after, row.created_by, now).await?;
                db::copy_reminders(&mut tx, id, changed).await?;
                db::copy_links(&mut tx, id, changed).await?;
                invitations::event_split(&mut tx, id, changed, &after, moved, now).await?;
            }
        }
        other => return Err(scope_invalid(other)),
    }
    save(&mut tx, r, &row, &series, now).await?;
    if let Some(to) = change.calendar_id.filter(|to| *to != row.calendar_id) {
        if change.target.scope.as_deref().unwrap_or(SCOPE_ALL) != SCOPE_ALL {
            return Err(validation_err(ValidationError::new("event-move-needs-all")));
        }
        move_event(&mut tx, r, &row, series.is_private(), to).await?;
    }
    tx.commit().await?;
    event(r, changed).await
}

/// The person's own reminder. Reading the event is enough, and it doesn't
/// count as a change of the event.
pub async fn set_reminder(state: &AppState, r: &Reader, id: i64, input: &Reminder) -> AppResult<Reminder> {
    input.validate().map_err(validation_err)?;
    let person = r.person().ok_or_else(|| AppError::Forbidden("only for people".into()))?;
    let mut tx = begin_write(&state.pool).await?;
    r.event_in(&mut tx, id, false).await?;
    db::set_reminder(&mut tx, id, person, input.minutes, &stamp(Timestamp::now())).await?;
    tx.commit().await?;
    Ok(*input)
}

async fn link_in(tx: &mut SqliteConnection, id: i64, record: &Record) -> AppResult<()> {
    if db::add_link(tx, id, record).await? > MAX_LINKS as i64 {
        return Err(validation_err(ValidationError::new("links-too-many").arg("max", MAX_LINKS.to_string())));
    }
    Ok(())
}

/// Links the whole event with a record of another app, or no longer.
/// Whether the record exists is that app's business (ADR 5). The event
/// itself stays as it is, for calendar programs too.
pub async fn set_link(state: &AppState, r: &Reader, id: i64, target: &str, linked: bool) -> AppResult<()> {
    let record = Record::parse(target).map_err(validation_err)?;
    let mut tx = begin_write(&state.pool).await?;
    r.event_to_change(&mut tx, id, false).await?;
    if linked {
        link_in(&mut tx, id, &record).await?;
    } else {
        db::remove_link(&mut tx, id, &record).await?;
    }
    Ok(tx.commit().await?)
}

/// To another calendar. For the first one that is a deletion.
async fn move_event(tx: &mut SqliteConnection, r: &Reader, row: &EventRow, private: bool, to: i64) -> AppResult<()> {
    r.require(to, Level::Edit)?;
    if private {
        r.check_private(to, row.created_by)?;
    }
    if db::uid_in_use(tx, to, &row.uid).await? {
        return Err(validation_err(ValidationError::new("event-move-exists")));
    }
    if !db::note_change(tx, row.calendar_id, &row.uid, true).await? {
        return Err(event_not_found());
    }
    if !db::note_change(tx, to, &row.uid, false).await? {
        return Err(calendar_not_found());
    }
    db::set_event_calendar(tx, row.id, to).await?;
    invitations::event_moved(tx, row.id, r.owner_of(to)).await
}

/// What a form that shows one occurrence means for the whole series, or
/// for this occurrence and all after it. What wasn't touched stays as the
/// series has it, also where this occurrence differs; a new time moves the
/// first occurrence by as many days. `repeat` is left to the caller.
pub fn for_series(series: &Series, occurrence: &str, scope: &str, sent: &EventFields, own: &TimeZone) -> AppResult<EventFields> {
    let at = occurrence_id(Some(occurrence))?;
    let one = series.occurrence(at).map_err(ical_err)?;
    let main = fields_of(&series.details(), &series.when().map_err(ical_err)?, None);
    let (new, was) = (details_of(sent), &one.details);
    let mut fields = EventFields {
        title: if new.title == was.title { main.title } else { new.title },
        location: if new.location == was.location { main.location } else { new.location },
        notes: if new.notes == was.notes { main.notes } else { new.notes },
        free: if new.busy == was.busy { main.free } else { sent.free },
        private: if new.private == was.private { main.private } else { sent.private },
        ..Default::default()
    };
    let invalid = |text: &str| validation_err(ValidationError::new("event-date-invalid").arg("value", text));
    let day = |text: &str| -> AppResult<Date> { text.trim().get(..10).and_then(|d| d.parse().ok()).ok_or_else(|| invalid(text)) };
    let moved = when_of(&sent.time, Some(&one.when), own)? != one.when;
    let original: DateTime = at.to_string().parse().map_err(|_| invalid(occurrence))?;
    fields.time = match (moved, scope) {
        (false, SCOPE_ALL) => main.time,
        (false, _) if !one.changed => fields_of(was, &one.when, None).time,
        (true, SCOPE_ALL) => {
            // The clock times as sent, on the days counted from the first.
            let first = day(&main.time.start)?;
            let on = |text: &str| -> AppResult<String> {
                let days = original.date().until(day(text)?).map_err(|_| invalid(text))?.get_days();
                let date = first.checked_add(days.days()).map_err(|_| invalid(text))?;
                Ok(format!("{date}{}", text.trim().get(10..).unwrap_or_default()))
            };
            EventTime { start: on(&sent.time.start)?, end: on(&sent.time.end)?, ..sent.time.clone() }
        }
        (true, _) => sent.time.clone(),
        // This one was moved by itself; the ones after it go by the rule.
        (false, _) => regular(&main.time, original).ok_or_else(|| invalid(occurrence))?,
    };
    Ok(fields)
}

/// The time an occurrence has by the rule.
fn regular(first: &EventTime, at: DateTime) -> Option<EventTime> {
    let (start, end) = if first.all_day {
        let days = first.start.parse::<Date>().ok()?.until(first.end.parse::<Date>().ok()?).ok()?.get_days();
        (at.date().to_string(), at.date().checked_add(days.days()).ok()?.to_string())
    } else {
        let length = first.start.parse::<DateTime>().ok()?.duration_until(first.end.parse().ok()?);
        (at.to_string(), at.checked_add(length).ok()?.to_string())
    };
    Some(EventTime { start, end, ..first.clone() })
}

/// The stored series behind an event, for a form.
pub async fn series(r: &Reader, id: i64) -> AppResult<(EventRow, Series)> {
    let (row, _) = r.event(id).await?;
    let series = series_of(&row)?;
    Ok((row, series))
}

/// When an event, or one occurrence of it, starts and ends for a reader.
pub fn times(series: &Series, occurrence: Option<&str>, zone: &TimeZone) -> AppResult<(Timestamp, Timestamp)> {
    let when: When = match occurrence {
        Some(at) => series.occurrence(occurrence_id(Some(at))?).map_err(ical_err)?.when,
        None => series.when().map_err(ical_err)?,
    };
    when.instants(zone).map_err(ical_err)
}

fn scope_invalid(scope: &str) -> AppError {
    validation_err(ValidationError::new("event-scope-invalid").arg("value", scope))
}

/// Deletes an event or a part of it. The whole event goes to the trash,
/// also when the part was all that was left.
pub async fn delete_event(state: &AppState, r: &Reader, id: i64, target: &Target) -> AppResult<()> {
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let (row, mut series) = open(r, &mut tx, id, target).await?;
    if let Some(guest) = db::guest_of_copy(&mut tx, id).await? {
        // Whoever else may write in this calendar can't answer for them.
        match target.scope.as_deref().unwrap_or(SCOPE_ALL) {
            _ if guest.person_id != r.person() => return Err(validation_err(ValidationError::new("event-is-invitation"))),
            SCOPE_ALL => invitations::copy_deleted(&mut tx, &guest, &row, now).await?,
            SCOPE_ONE => {
                let at = occurrence_id(target.occurrence.as_deref())?;
                invitations::copy_date_deleted(&mut tx, &guest, &series, at, now).await?;
            }
            _ => return Err(validation_err(ValidationError::new("event-is-invitation"))),
        }
        return Ok(tx.commit().await?);
    }
    let at = || occurrence_id(target.occurrence.as_deref());
    let left = match target.scope.as_deref().unwrap_or(SCOPE_ALL) {
        SCOPE_ALL => false,
        SCOPE_ONE => series.delete_one(at()?, now).map_err(ical_err)?,
        SCOPE_FOLLOWING => series.delete_following(at()?, now).map_err(ical_err)?,
        other => return Err(scope_invalid(other)),
    };
    if left {
        save(&mut tx, r, &row, &series, now).await?;
    } else {
        if !db::note_change(&mut tx, row.calendar_id, &row.uid, true).await? {
            return Err(event_not_found());
        }
        db::set_event_deleted(&mut tx, id, Some(&stamp(now))).await?;
        invitations::event_deleted(&mut tx, &row, now).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn restore_event(state: &AppState, r: &Reader, id: i64) -> AppResult<Event> {
    let mut tx = begin_write(&state.pool).await?;
    let row = r.event_to_change(&mut tx, id, true).await?;
    if db::uid_in_use(&mut tx, row.calendar_id, &row.uid).await? {
        return Err(AppError::Conflict("the event is in the calendar again already".into()));
    }
    if !db::note_change(&mut tx, row.calendar_id, &row.uid, false).await? {
        return Err(event_not_found());
    }
    db::set_event_deleted(&mut tx, id, None).await?;
    invitations::event_restored(&mut tx, &row, Timestamp::now()).await?;
    tx.commit().await?;
    event(r, id).await
}

// ---- Calendar programs (ADR 92) ----

/// What a program believes is at an address it writes to.
#[derive(Debug, PartialEq, Eq)]
pub enum Expected {
    /// It didn't say.
    Any,
    Nothing,
    Something,
    Etags(Vec<String>),
}

impl Expected {
    pub fn allows(&self, etag: Option<&str>) -> bool {
        match self {
            Self::Any => true,
            Self::Nothing => etag.is_none(),
            Self::Something => etag.is_some(),
            Self::Etags(tags) => etag.is_some_and(|e| tags.iter().any(|t| t == e)),
        }
    }
}

pub enum Put {
    Created,
    Changed,
    /// Refused: the calendar has this event already, under this name.
    UidAt(String),
}

/// Takes over an event as a program sends it, with everything in it, also
/// what we don't know. `name` is what its address ends in.
pub async fn put_source(state: &AppState, r: &Reader, calendar: i64, name: &str, text: String, expected: &Expected) -> AppResult<Put> {
    r.require(calendar, Level::Edit)?;
    if name.is_empty() || name.len() > 255 || name.chars().any(char::is_control) {
        return Err(AppError::Forbidden("this address can't be used".into()));
    }
    let read = tokio::task::spawn_blocking(move || Series::parse(&text));
    let series = read.await.map_err(|e| AppError::Internal(e.into()))?.map_err(ical_err)?;
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let there = r.dav_event_in(&mut tx, calendar, name).await?;
    if !expected.allows(there.as_ref().map(|(row, _)| row.etag.as_str())) {
        return Err(AppError::Conflict("the event changed since it was read".into()));
    }
    let done = match there {
        Some((_, false)) => return Err(AppError::Forbidden("this event is private".into())),
        Some((row, true)) if row.uid != series.uid() => return Ok(Put::UidAt(name.to_string())),
        Some((row, true)) => {
            match db::guest_of_copy(&mut tx, row.id).await? {
                Some(guest) => invitations::copy_written(&mut tx, &guest, &row, &series, now).await?,
                None => save(&mut tx, r, &row, &series, now).await?,
            }
            Put::Changed
        }
        None => {
            if db::uid_in_use(&mut tx, calendar, series.uid()).await? {
                let own = db::dav_name(&mut tx, calendar, series.uid()).await?;
                return Ok(Put::UidAt(own.unwrap_or_else(|| access::default_name(series.uid()))));
            }
            if series.is_private() {
                r.check_private(calendar, r.person())?;
            }
            insert(&mut tx, calendar, &series, r.person(), now).await?;
            let own = Some(name).filter(|n| *n != access::default_name(series.uid()));
            db::set_dav_name(&mut tx, calendar, series.uid(), own).await?;
            Put::Created
        }
    };
    tx.commit().await?;
    Ok(done)
}

// ---- Import of a file ----

/// What a file would add to a calendar.
pub struct Import {
    pub new: Vec<ImportedEvent>,
    /// Already in the calendar, by their uid.
    pub known: usize,
    /// Titles of events that can't be taken over, and why.
    pub skipped: Vec<(String, AppError)>,
}

pub struct ImportedEvent {
    pub when: When,
    pub repeating: bool,
    data: EventData,
}

impl ImportedEvent {
    pub fn title(&self) -> &str {
        &self.data.title
    }
}

/// Reads a file for a calendar, without changing anything.
pub async fn read_import(state: &AppState, r: &Reader, calendar: i64, text: String) -> AppResult<Import> {
    r.require(calendar, Level::Edit)?;
    // A large file keeps a processor busy for a moment.
    let read = tokio::task::spawn_blocking(move || -> AppResult<Import> {
        let file = tiny_ical::read_file(&text).map_err(ical_err)?;
        let mut skipped: Vec<_> = file.skipped.into_iter().map(|s| (s.title, ical_err(s.error))).collect();
        let mut new = Vec::new();
        for s in &file.series {
            match data_of(s).and_then(|data| Ok(ImportedEvent { when: s.when().map_err(ical_err)?, repeating: s.is_repeating(), data })) {
                Ok(event) => new.push(event),
                Err(e) => skipped.push((s.details().title, e)),
            }
        }
        Ok(Import { new, known: 0, skipped })
    });
    let mut import = read.await.map_err(|e| AppError::Internal(e.into()))??;
    let mut conn = state.pool.acquire().await?;
    let there: std::collections::HashSet<String> = db::uids(&mut conn, calendar).await?.into_iter().collect();
    let all = import.new.len();
    import.new.retain(|e| !there.contains(&e.data.uid));
    import.known = all - import.new.len();
    Ok(import)
}

/// Adds what is new in the file, all of it or nothing. The same file
/// twice adds nothing.
pub async fn run_import(state: &AppState, r: &Reader, calendar: i64, text: String) -> AppResult<Import> {
    let mut import = read_import(state, r, calendar, text).await?;
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    // Someone else may have been faster.
    let there: std::collections::HashSet<String> = db::uids(&mut tx, calendar).await?.into_iter().collect();
    let read = import.new.len();
    import.new.retain(|e| !there.contains(&e.data.uid));
    import.known += read - import.new.len();
    for e in &import.new {
        insert_data(&mut tx, calendar, e.data.clone(), r.person(), now).await?;
    }
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "calendar.imported", calendar_id = calendar, added = import.new.len(), by = ?r.person());
    Ok(import)
}

/// Remembers which of the calendars someone sees are switched on.
pub async fn set_shown(state: &AppState, r: &Reader, shown: &[i64]) -> AppResult<()> {
    let Some(person) = r.person() else { return Ok(()) };
    let mut tx = begin_write(&state.pool).await?;
    for c in r.calendars() {
        db::set_shown(&mut tx, person, c.id, shown.contains(&c.id)).await?;
    }
    Ok(tx.commit().await?)
}

/// The same for the suite's dates.
pub async fn set_layers(state: &AppState, r: &Reader, shown: &[&str]) -> AppResult<()> {
    let Some(person) = r.person() else { return Ok(()) };
    let mut tx = begin_write(&state.pool).await?;
    for (layer, _) in r.open_layers() {
        db::set_layer(&mut tx, person, layer, shown.contains(&layer)).await?;
    }
    Ok(tx.commit().await?)
}

// ---- Entries ----

pub async fn entries(r: &Reader, params: &EntriesParams, own: TimeZone) -> AppResult<Vec<Entry>> {
    let zone = crate::convert::reader_zone(params.zone.as_deref(), own)?;
    let (from, to) = (crate::convert::window_end(&params.from, &zone)?, crate::convert::window_end(&params.to, &zone)?);
    // An hour more for a window that ends after a clock change.
    let longest = SignedDuration::from_hours(MAX_WINDOW_DAYS * 24 + 1);
    if to <= from || to.duration_since(from) > longest {
        return Err(validation_err(ValidationError::new("entries-window-invalid").arg("max", MAX_WINDOW_DAYS.to_string())));
    }
    r.entries(from, to, params.calendar_id.as_ref().map(std::slice::from_ref), &zone).await
}

// ---- Trash ----

/// Empties what has been in the trash for [`TRASH_DAYS`].
pub async fn purge(state: &AppState, now: Timestamp) -> AppResult<()> {
    let cutoff = now.checked_sub(SignedDuration::from_hours(TRASH_DAYS * 24)).unwrap_or(Timestamp::MIN);
    let (calendars, events) = db::purge(&state.pool, &stamp(cutoff)).await?;
    if calendars + events > 0 {
        tracing::info!(target: "audit", log = "audit", event = "calendar.trash_purged", calendars, events);
    }
    Ok(())
}

/// Fills in what the search is to find of events from before it was built.
/// Safe to run twice, and it goes on where it was stopped.
pub async fn fill_search(state: &AppState) -> AppResult<()> {
    let mut done = 0;
    loop {
        let rows = db::search_to_fill(&state.pool, 200).await?;
        if rows.is_empty() {
            break;
        }
        done += rows.len();
        let mut tx = begin_write(&state.pool).await?;
        for (id, source) in rows {
            let text = match Series::parse(&source) {
                Ok(series) => Some(search_text(&series)),
                Err(e) => {
                    tracing::error!(event_id = id, "the search finds an event by its title only: {e}");
                    None
                }
            };
            db::fill_search(&mut tx, id, &source, text.as_deref()).await?;
        }
        tx.commit().await?;
    }
    if done > 0 {
        tracing::info!(events = done, "the search knows older events in full");
    }
    Ok(())
}

pub fn spawn_fill_search(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if let Err(e) = fill_search(&state).await {
            tracing::warn!("older events aren't in the search in full yet, trying again at the next start: {e}");
        }
    })
}

pub fn spawn_purge(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(std::time::Duration::from_secs(3600));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            match tiny_core::lease::acquire(&state.pool, "purge").await {
                Ok(Some(lease)) => {
                    if let Err(e) = purge(&state, Timestamp::now()).await {
                        tracing::warn!("emptying the trash failed: {e}");
                    }
                    lease.release().await;
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("taking the lease for the trash failed: {e}"),
            }
        }
    })
}
