//! SQL for tiny-calendar's database. Reads of calendars and events are
//! for `access::Reader` only, which knows what the caller may see.

use sqlx::{FromRow, SqliteConnection, SqliteExecutor, SqlitePool};
use tiny_calendar_api::Record;

#[derive(Debug, Clone, FromRow)]
pub struct CalendarRow {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub color: String,
    pub owner_id: Option<i64>,
    pub share: String,
    pub created_by: Option<i64>,
    pub deleted_at: Option<String>,
    /// Rises with each change of an event in it.
    pub seq: i64,
}

#[derive(Debug, Clone, FromRow)]
pub struct EventRow {
    pub id: i64,
    pub calendar_id: i64,
    pub uid: String,
    pub source: String,
    pub etag: String,
    pub title: String,
    pub starts_at: String,
    pub private: bool,
    pub created_by: Option<i64>,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

/// What is stored of a series, apart from where and by whom.
#[derive(Clone)]
pub struct EventData {
    pub uid: String,
    pub source: String,
    pub title: String,
    pub starts_at: String,
    pub ends_at: Option<String>,
    pub private: bool,
    /// For the search, next to the title.
    pub search_text: String,
}

// ---- Calendars ----

/// All of them, those in the trash included.
pub async fn list_calendars(pool: &SqlitePool) -> Result<Vec<CalendarRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, kind, name, color, owner_id, share, created_by, deleted_at, seq FROM calendars ORDER BY kind, name, id")
        .fetch_all(pool)
        .await
}

pub async fn list_grants(pool: &SqlitePool) -> Result<Vec<(i64, i64)>, sqlx::Error> {
    sqlx::query_as("SELECT calendar_id, group_id FROM calendar_groups ORDER BY group_id").fetch_all(pool).await
}

/// Two first requests at once make one calendar.
pub async fn insert_personal(pool: &SqlitePool, owner: i64, color: &str, now: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO calendars (kind, color, owner_id, created_by, created_at) VALUES ('personal', ?2, ?1, ?1, ?3)
         ON CONFLICT (owner_id) WHERE owner_id IS NOT NULL DO NOTHING",
    )
    .bind(owner)
    .bind(color)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn insert_team(tx: &mut SqliteConnection, name: &str, color: &str, by: Option<i64>, now: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("INSERT INTO calendars (kind, name, color, created_by, created_at) VALUES ('team', ?1, ?2, ?3, ?4) RETURNING id")
        .bind(name)
        .bind(color)
        .bind(by)
        .bind(now)
        .fetch_one(tx)
        .await
}

pub async fn update_calendar(pool: &SqlitePool, id: i64, name: &str, color: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE calendars SET name = ?2, color = ?3 WHERE id = ?1").bind(id).bind(name).bind(color).execute(pool).await?;
    Ok(())
}

pub async fn set_share(pool: &SqlitePool, id: i64, share: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE calendars SET share = ?2 WHERE id = ?1").bind(id).bind(share).execute(pool).await?;
    Ok(())
}

pub async fn set_groups(tx: &mut SqliteConnection, id: i64, groups: &[i64]) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM calendar_groups WHERE calendar_id = ?1").bind(id).execute(&mut *tx).await?;
    for g in groups {
        sqlx::query("INSERT INTO calendar_groups (calendar_id, group_id) VALUES (?1, ?2)").bind(id).bind(g).execute(&mut *tx).await?;
    }
    Ok(())
}

pub async fn set_calendar_deleted(tx: &mut SqliteConnection, id: i64, at: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE calendars SET deleted_at = ?2 WHERE id = ?1").bind(id).bind(at).execute(tx).await?;
    Ok(())
}

// ---- Events ----

const EVENT: &str = "SELECT id, calendar_id, uid, source, etag, title, starts_at, private, created_by, updated_at, deleted_at FROM events";

/// Events of a calendar that may have occurrences in the window.
pub async fn events_between(pool: impl SqliteExecutor<'_>, calendar: i64, from: &str, to: &str) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{EVENT} WHERE calendar_id = ?1 AND deleted_at IS NULL AND starts_at < ?3 AND (ends_at IS NULL OR ends_at >= ?2)"
    )))
    .bind(calendar)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await
}

/// One event, also from the trash.
pub async fn get_event(tx: &mut SqliteConnection, id: i64) -> Result<Option<EventRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{EVENT} WHERE id = ?1"))).bind(id).fetch_optional(tx).await
}

/// The uids in a calendar, to tell what an import would add.
pub async fn uids(tx: &mut SqliteConnection, calendar: i64) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT uid FROM events WHERE calendar_id = ?1 AND deleted_at IS NULL").bind(calendar).fetch_all(tx).await
}

pub async fn set_event_calendar(tx: &mut SqliteConnection, id: i64, calendar: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE events SET calendar_id = ?2 WHERE id = ?1").bind(id).bind(calendar).execute(tx).await?;
    Ok(())
}

// ---- What a person shows ----

pub async fn list_shown(pool: &SqlitePool, person: i64) -> Result<Vec<(i64, bool)>, sqlx::Error> {
    sqlx::query_as("SELECT calendar_id, shown FROM shown_calendars WHERE person_id = ?1").bind(person).fetch_all(pool).await
}

pub async fn set_shown(tx: &mut SqliteConnection, person: i64, calendar: i64, shown: bool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO shown_calendars (person_id, calendar_id, shown) VALUES (?1, ?2, ?3)
         ON CONFLICT (person_id, calendar_id) DO UPDATE SET shown = excluded.shown",
    )
    .bind(person)
    .bind(calendar)
    .bind(shown)
    .execute(tx)
    .await?;
    Ok(())
}

/// The suite's dates a person has switched on or off.
pub async fn list_layers(pool: &SqlitePool, person: i64) -> Result<Vec<(String, bool)>, sqlx::Error> {
    sqlx::query_as("SELECT layer, shown FROM shown_layers WHERE person_id = ?1").bind(person).fetch_all(pool).await
}

pub async fn set_layer(tx: &mut SqliteConnection, person: i64, layer: &str, shown: bool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO shown_layers (person_id, layer, shown) VALUES (?1, ?2, ?3)
         ON CONFLICT (person_id, layer) DO UPDATE SET shown = excluded.shown",
    )
    .bind(person)
    .bind(layer)
    .bind(shown)
    .execute(tx)
    .await?;
    Ok(())
}

// ---- Links with records of other apps ----

pub async fn list_links(pool: &SqlitePool, event: i64) -> Result<Vec<(String, String, i64)>, sqlx::Error> {
    sqlx::query_as("SELECT app, kind, record_id FROM event_links WHERE event_id = ?1 ORDER BY app, kind, record_id")
        .bind(event)
        .fetch_all(pool)
        .await
}

/// How many there are afterwards.
pub async fn add_link(tx: &mut SqliteConnection, event: i64, r: &Record) -> Result<i64, sqlx::Error> {
    sqlx::query("INSERT INTO event_links (event_id, app, kind, record_id) VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING")
        .bind(event)
        .bind(&r.app)
        .bind(&r.kind)
        .bind(r.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query_scalar("SELECT COUNT(*) FROM event_links WHERE event_id = ?1").bind(event).fetch_one(tx).await
}

pub async fn remove_link(tx: &mut SqliteConnection, event: i64, r: &Record) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM event_links WHERE event_id = ?1 AND app = ?2 AND kind = ?3 AND record_id = ?4")
        .bind(event)
        .bind(&r.app)
        .bind(&r.kind)
        .bind(r.id)
        .execute(tx)
        .await?;
    Ok(())
}

/// A series was cut in two: both parts are about the same records.
pub async fn copy_links(tx: &mut SqliteConnection, from: i64, to: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO event_links (event_id, app, kind, record_id) SELECT ?2, app, kind, record_id FROM event_links WHERE event_id = ?1",
    )
    .bind(from)
    .bind(to)
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn events_linked(pool: &SqlitePool, r: &Record) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{EVENT} WHERE deleted_at IS NULL AND id IN (SELECT event_id FROM event_links WHERE app = ?1 AND kind = ?2 AND record_id = ?3)"
    )))
    .bind(&r.app)
    .bind(&r.kind)
    .bind(r.id)
    .fetch_all(pool)
    .await
}

pub async fn trashed_events(pool: &SqlitePool, calendar: i64) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{EVENT} WHERE calendar_id = ?1 AND deleted_at IS NOT NULL")))
        .bind(calendar)
        .fetch_all(pool)
        .await
}

pub async fn insert_event(
    tx: &mut SqliteConnection,
    calendar: i64,
    e: &EventData,
    etag: &str,
    by: Option<i64>,
    now: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO events (calendar_id, uid, source, etag, title, starts_at, ends_at, private, created_by, created_at, updated_at,
                             search_text)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11) RETURNING id",
    )
    .bind(calendar)
    .bind(&e.uid)
    .bind(&e.source)
    .bind(etag)
    .bind(&e.title)
    .bind(&e.starts_at)
    .bind(&e.ends_at)
    .bind(e.private)
    .bind(by)
    .bind(now)
    .bind(&e.search_text)
    .fetch_one(tx)
    .await
}

pub async fn update_event(tx: &mut SqliteConnection, id: i64, e: &EventData, etag: &str, now: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE events SET source = ?2, etag = ?3, title = ?4, starts_at = ?5, ends_at = ?6, private = ?7, updated_at = ?8,
         search_text = ?9 WHERE id = ?1",
    )
    .bind(id)
    .bind(&e.source)
    .bind(etag)
    .bind(&e.title)
    .bind(&e.starts_at)
    .bind(&e.ends_at)
    .bind(e.private)
    .bind(now)
    .bind(&e.search_text)
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn set_event_deleted(tx: &mut SqliteConnection, id: i64, at: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE events SET deleted_at = ?2 WHERE id = ?1").bind(id).bind(at).execute(tx).await?;
    Ok(())
}

pub async fn uid_in_use(tx: &mut SqliteConnection, calendar: i64, uid: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM events WHERE calendar_id = ?1 AND uid = ?2 AND deleted_at IS NULL)")
        .bind(calendar)
        .bind(uid)
        .fetch_one(tx)
        .await
}

/// Counts a change of an event. False when the calendar is gone.
pub async fn note_change(tx: &mut SqliteConnection, calendar: i64, uid: &str, deleted: bool) -> Result<bool, sqlx::Error> {
    let seq: Option<i64> = sqlx::query_scalar("UPDATE calendars SET seq = seq + 1 WHERE id = ?1 AND deleted_at IS NULL RETURNING seq")
        .bind(calendar)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(seq) = seq else { return Ok(false) };
    sqlx::query(
        "INSERT INTO event_changes (calendar_id, uid, seq, deleted) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (calendar_id, uid) DO UPDATE SET seq = excluded.seq, deleted = excluded.deleted",
    )
    .bind(calendar)
    .bind(uid)
    .bind(seq)
    .bind(deleted)
    .execute(tx)
    .await?;
    Ok(true)
}

/// Removes for good what was deleted before `cutoff`: (calendars, events).
pub async fn purge(pool: &SqlitePool, cutoff: &str) -> Result<(u64, u64), sqlx::Error> {
    let events = sqlx::query("DELETE FROM events WHERE deleted_at < ?1").bind(cutoff).execute(pool).await?.rows_affected();
    let calendars = sqlx::query("DELETE FROM calendars WHERE deleted_at < ?1").bind(cutoff).execute(pool).await?.rows_affected();
    Ok((calendars, events))
}

// ---- Reminders ----

#[derive(Debug, Clone, FromRow)]
pub struct ReminderRow {
    pub event_id: i64,
    pub person_id: i64,
    pub minutes: i64,
    pub done_until: String,
    pub tries: i64,
}

pub async fn get_reminder(pool: &SqlitePool, event: i64, person: i64) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT minutes FROM reminders WHERE event_id = ?1 AND person_id = ?2")
        .bind(event)
        .bind(person)
        .fetch_optional(pool)
        .await
}

/// What would have been due before `now` isn't sent any more.
pub async fn set_reminder(tx: &mut SqliteConnection, event: i64, person: i64, minutes: Option<i64>, now: &str) -> Result<(), sqlx::Error> {
    let Some(minutes) = minutes else {
        sqlx::query("DELETE FROM reminders WHERE event_id = ?1 AND person_id = ?2").bind(event).bind(person).execute(tx).await?;
        return Ok(());
    };
    sqlx::query(
        "INSERT INTO reminders (event_id, person_id, minutes, done_until) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (event_id, person_id) DO UPDATE
         SET minutes = excluded.minutes, done_until = excluded.done_until, next_at = NULL, tries = 0
         WHERE minutes <> excluded.minutes",
    )
    .bind(event)
    .bind(person)
    .bind(minutes)
    .bind(now)
    .execute(tx)
    .await?;
    Ok(())
}

/// The event changed: its reminders have to be worked out anew.
pub async fn recheck_reminders(tx: &mut SqliteConnection, event: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE reminders SET next_at = NULL WHERE event_id = ?1").bind(event).execute(tx).await?;
    Ok(())
}

/// A series was cut in two: everyone keeps their reminder in both parts.
pub async fn copy_reminders(tx: &mut SqliteConnection, from: i64, to: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO reminders (event_id, person_id, minutes, done_until)
         SELECT ?2, person_id, minutes, done_until FROM reminders WHERE event_id = ?1",
    )
    .bind(from)
    .bind(to)
    .execute(tx)
    .await?;
    Ok(())
}

/// Reminders to look at now, person by person.
pub async fn reminders_to_check(pool: &SqlitePool, now: &str) -> Result<Vec<ReminderRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.event_id, r.person_id, r.minutes, r.done_until, r.tries FROM reminders r
         JOIN events e ON e.id = r.event_id JOIN calendars c ON c.id = e.calendar_id
         WHERE (r.next_at IS NULL OR r.next_at <= ?1) AND e.deleted_at IS NULL AND c.deleted_at IS NULL
         ORDER BY r.person_id, r.next_at",
    )
    .bind(now)
    .fetch_all(pool)
    .await
}

/// Moves a reminder on, unless it was changed or moved on meanwhile.
pub async fn claim_reminder(pool: &SqlitePool, r: &ReminderRow, until: &str) -> Result<bool, sqlx::Error> {
    let done =
        sqlx::query("UPDATE reminders SET done_until = ?5 WHERE event_id = ?1 AND person_id = ?2 AND minutes = ?3 AND done_until = ?4")
            .bind(r.event_id)
            .bind(r.person_id)
            .bind(r.minutes)
            .bind(&r.done_until)
            .bind(until)
            .execute(pool)
            .await?;
    Ok(done.rows_affected() == 1)
}

/// Back to before a claim: the mail wasn't sent.
pub async fn retry_reminder(pool: &SqlitePool, r: &ReminderRow, claimed: &str, next: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE reminders SET done_until = ?4, tries = tries + 1, next_at = ?6
         WHERE event_id = ?1 AND person_id = ?2 AND minutes = ?3 AND done_until = ?5",
    )
    .bind(r.event_id)
    .bind(r.person_id)
    .bind(r.minutes)
    .bind(&r.done_until)
    .bind(claimed)
    .bind(next)
    .execute(pool)
    .await?;
    Ok(())
}

/// When to look again. Nothing happens if the reminder changed since, or
/// the event is no longer the one with this `etag`.
pub async fn schedule_reminder(pool: &SqlitePool, r: &ReminderRow, etag: Option<&str>, next: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE reminders SET next_at = ?6, tries = 0
         WHERE event_id = ?1 AND person_id = ?2 AND minutes = ?3 AND done_until = ?4
         AND (?5 IS NULL OR EXISTS (SELECT 1 FROM events WHERE id = ?1 AND etag = ?5))",
    )
    .bind(r.event_id)
    .bind(r.person_id)
    .bind(r.minutes)
    .bind(&r.done_until)
    .bind(etag)
    .bind(next)
    .execute(pool)
    .await?;
    Ok(())
}

/// Someone's account is gone.
pub async fn delete_reminders_of(pool: &SqlitePool, person: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM reminders WHERE person_id = ?1").bind(person).execute(pool).await?;
    Ok(())
}

// ---- Subscriptions ----

/// When the person's address was made, and when it was last fetched.
pub async fn get_feed(pool: &SqlitePool, calendar: i64, person: i64) -> Result<Option<(String, Option<String>)>, sqlx::Error> {
    sqlx::query_as("SELECT created_at, used_at FROM feeds WHERE calendar_id = ?1 AND person_id = ?2")
        .bind(calendar)
        .bind(person)
        .fetch_optional(pool)
        .await
}

pub async fn set_feed(tx: &mut SqliteConnection, calendar: i64, person: i64, hash: &str, now: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO feeds (calendar_id, person_id, token_hash, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (calendar_id, person_id) DO UPDATE
         SET token_hash = excluded.token_hash, created_at = excluded.created_at, used_at = NULL",
    )
    .bind(calendar)
    .bind(person)
    .bind(hash)
    .bind(now)
    .execute(tx)
    .await?;
    Ok(())
}

/// Whether there was one.
pub async fn delete_feed(pool: &SqlitePool, calendar: i64, person: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("DELETE FROM feeds WHERE calendar_id = ?1 AND person_id = ?2").bind(calendar).bind(person).execute(pool).await?;
    Ok(done.rows_affected() > 0)
}

/// Calendar and person of an address.
pub async fn feed_owner(pool: &SqlitePool, hash: &str) -> Result<Option<(i64, i64)>, sqlx::Error> {
    sqlx::query_as("SELECT calendar_id, person_id FROM feeds WHERE token_hash = ?1").bind(hash).fetch_optional(pool).await
}

pub async fn note_feed_used(pool: &SqlitePool, hash: &str, now: &str, before: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE feeds SET used_at = ?2 WHERE token_hash = ?1 AND (used_at IS NULL OR used_at < ?3)")
        .bind(hash)
        .bind(now)
        .bind(before)
        .execute(pool)
        .await?;
    Ok(())
}

/// Someone's account is gone.
pub async fn delete_feeds_of(pool: &SqlitePool, person: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM feeds WHERE person_id = ?1").bind(person).execute(pool).await?;
    Ok(())
}

// ---- Calendar programs ----

/// Names that aren't made from the uid, those of deleted events included.
pub async fn dav_names(pool: &SqlitePool, calendar: i64) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT uid, name FROM dav_names WHERE calendar_id = ?1").bind(calendar).fetch_all(pool).await
}

/// The live event a program gave this name.
pub async fn dav_uid(tx: &mut SqliteConnection, calendar: i64, name: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT n.uid FROM dav_names n JOIN events e ON e.calendar_id = n.calendar_id AND e.uid = n.uid AND e.deleted_at IS NULL
         WHERE n.calendar_id = ?1 AND n.name = ?2",
    )
    .bind(calendar)
    .bind(name)
    .fetch_optional(tx)
    .await
}

pub async fn dav_name(tx: &mut SqliteConnection, calendar: i64, uid: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT name FROM dav_names WHERE calendar_id = ?1 AND uid = ?2").bind(calendar).bind(uid).fetch_optional(tx).await
}

/// `None`: the one made from the uid.
pub async fn set_dav_name(tx: &mut SqliteConnection, calendar: i64, uid: &str, name: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM dav_names WHERE calendar_id = ?1 AND uid = ?2").bind(calendar).bind(uid).execute(&mut *tx).await?;
    if let Some(name) = name {
        sqlx::query("INSERT INTO dav_names (calendar_id, uid, name) VALUES (?1, ?2, ?3)")
            .bind(calendar)
            .bind(uid)
            .bind(name)
            .execute(tx)
            .await?;
    }
    Ok(())
}

pub async fn event_by_uid(tx: &mut SqliteConnection, calendar: i64, uid: &str) -> Result<Option<EventRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{EVENT} WHERE calendar_id = ?1 AND uid = ?2 AND deleted_at IS NULL")))
        .bind(calendar)
        .bind(uid)
        .fetch_optional(tx)
        .await
}

/// The uids changed or deleted since the counter was at `seq`.
pub async fn changed_since(pool: &SqlitePool, calendar: i64, seq: i64) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT uid FROM event_changes WHERE calendar_id = ?1 AND seq > ?2 ORDER BY seq")
        .bind(calendar)
        .bind(seq)
        .fetch_all(pool)
        .await
}

// ---- Invitations ----

#[derive(Debug, Clone, FromRow)]
pub struct GuestRow {
    pub id: i64,
    pub event_id: i64,
    pub person_id: Option<i64>,
    pub email: Option<String>,
    pub name: String,
    pub answer: String,
    pub answered_at: Option<String>,
    pub asked_seq: i64,
    pub invited_by: i64,
    pub copy_id: Option<i64>,
    pub token: Option<String>,
    pub pending: Option<String>,
    pub tries: i64,
    pub mailed_at: Option<String>,
    pub failed: bool,
    pub tell: bool,
    pub removed: bool,
    /// Their calendar has the event but for the dates they declined, or
    /// else only the dates they accepted.
    pub whole: bool,
    /// They booked it themselves.
    pub booked: bool,
}

const GUEST: &str = "SELECT g.id, g.event_id, g.person_id, g.email, g.name, g.answer, g.answered_at, g.asked_seq, g.invited_by, g.copy_id,
    g.token, g.pending, g.tries, g.mailed_at, g.failed, g.tell, g.removed, g.whole, g.booked FROM event_guests g";

/// A new guest. `pending`: whether a mail goes out.
pub struct NewGuest<'a> {
    pub event: i64,
    pub person: Option<i64>,
    pub email: Option<&'a str>,
    pub token: Option<&'a str>,
    pub answer: &'a str,
    pub invited_by: i64,
    pub pending: bool,
    pub whole: bool,
    pub booked: bool,
}

/// Those no longer invited included, as long as they wait for their mail.
pub async fn list_guests(tx: &mut SqliteConnection, event: i64) -> Result<Vec<GuestRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{GUEST} WHERE g.event_id = ?1 ORDER BY g.person_id IS NULL, g.id")))
        .bind(event)
        .fetch_all(tx)
        .await
}

pub async fn get_guest(tx: &mut SqliteConnection, id: i64) -> Result<Option<GuestRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{GUEST} WHERE g.id = ?1"))).bind(id).fetch_optional(tx).await
}

/// Whose invitation an event in a calendar came from.
pub async fn guest_of_copy(tx: &mut SqliteConnection, copy: i64) -> Result<Option<GuestRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{GUEST} WHERE g.copy_id = ?1"))).bind(copy).fetch_optional(tx).await
}

const LIVE: &str = "g.removed = 0 AND EXISTS (SELECT 1 FROM events e JOIN calendars c ON c.id = e.calendar_id
    WHERE e.id = g.event_id AND e.deleted_at IS NULL AND c.deleted_at IS NULL";

pub async fn guest_by_token(tx: &mut SqliteConnection, token: &str) -> Result<Option<GuestRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{GUEST} WHERE g.token = ?1 AND {LIVE})"))).bind(token).fetch_optional(tx).await
}

/// Someone outside, by what a mail program answers with.
pub async fn guest_by_uid(tx: &mut SqliteConnection, uid: &str, email: &str) -> Result<Option<GuestRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{GUEST} WHERE g.email = ?2 AND {LIVE} AND e.uid = ?1)")))
        .bind(uid)
        .bind(email)
        .fetch_optional(tx)
        .await
}

pub async fn invitations_of(tx: &mut SqliteConnection, person: i64) -> Result<Vec<GuestRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{GUEST} WHERE g.person_id = ?1 AND {LIVE})"))).bind(person).fetch_all(tx).await
}

/// Nothing happens if they are invited already.
pub async fn insert_guest(tx: &mut SqliteConnection, g: &NewGuest<'_>, now: &str) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO event_guests (event_id, person_id, email, token, answer, invited_by, created_at, pending, next_at, asked_seq, whole, booked)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, CASE WHEN ?8 THEN 'invite' END, ?7, invite_seq, ?9, ?10 FROM events WHERE id = ?1
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(g.event)
    .bind(g.person)
    .bind(g.email)
    .bind(g.token)
    .bind(g.answer)
    .bind(g.invited_by)
    .bind(now)
    .bind(g.pending)
    .bind(g.whole)
    .bind(g.booked)
    .fetch_optional(tx)
    .await
}

/// Someone who was no longer invited, or whom no mail has reached, is
/// invited anew.
pub async fn invite_again(tx: &mut SqliteConnection, id: i64, by: i64, pending: bool, now: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE event_guests SET answer = CASE WHEN removed THEN 'open' ELSE answer END,
         whole = CASE WHEN removed THEN 0 ELSE whole END, removed = 0, invited_by = ?2, failed = 0,
         tries = 0, pending = CASE WHEN ?3 THEN 'invite' END, next_at = ?4 WHERE id = ?1",
    )
    .bind(id)
    .bind(by)
    .bind(pending)
    .bind(now)
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn delete_guest(tx: &mut SqliteConnection, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM event_guests WHERE id = ?1").bind(id).execute(tx).await?;
    Ok(())
}

/// Whoever answers in the suite has seen the event as it is, so mail that
/// still waits to tell them of it stays unsent.
async fn has_seen(tx: &mut SqliteConnection, id: i64, now: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE event_guests SET pending = NULL, mailed_at = COALESCE(mailed_at, ?2)
         WHERE id = ?1 AND person_id IS NOT NULL AND pending <> 'cancel'",
    )
    .bind(id)
    .bind(now)
    .execute(tx)
    .await?;
    Ok(())
}

/// The answer for all of an event. `whole` as in [`GuestRow`].
pub async fn set_answer(
    tx: &mut SqliteConnection,
    id: i64,
    answer: &str,
    whole: bool,
    at: &str,
    tell: bool,
    now: &str,
) -> Result<(), sqlx::Error> {
    has_seen(tx, id, now).await?;
    // An older answer that arrives late leaves newer ones for dates.
    sqlx::query("DELETE FROM guest_dates WHERE guest_id = ?1 AND answered_at <= ?2").bind(id).bind(at).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE event_guests SET answer = ?2, whole = ?6, answered_at = ?3, tell = ?4,
         next_at = CASE WHEN ?4 AND pending IS NULL THEN ?5 ELSE next_at END, tries = CASE WHEN pending IS NULL THEN 0 ELSE tries END
         WHERE id = ?1",
    )
    .bind(id)
    .bind(answer)
    .bind(at)
    .bind(tell)
    .bind(now)
    .bind(whole)
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn set_whole(tx: &mut SqliteConnection, id: i64, whole: bool) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE event_guests SET whole = ?2 WHERE id = ?1").bind(id).bind(whole).execute(tx).await?;
    Ok(())
}

/// An answer to one date of a series.
#[derive(Debug, Clone, FromRow)]
pub struct DateRow {
    pub guest_id: i64,
    pub occurrence: String,
    pub answer: String,
    pub answered_at: String,
    pub tell: bool,
    pub next_at: String,
    pub tries: i64,
}

const DATE: &str = "SELECT d.guest_id, d.occurrence, d.answer, d.answered_at, d.tell, d.next_at, d.tries FROM guest_dates d";

pub async fn guest_dates(tx: &mut SqliteConnection, guest: i64) -> Result<Vec<DateRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{DATE} WHERE d.guest_id = ?1 ORDER BY d.occurrence"))).bind(guest).fetch_all(tx).await
}

/// Those of everyone invited to an event.
pub async fn event_dates(tx: &mut SqliteConnection, event: i64) -> Result<Vec<DateRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{DATE} JOIN event_guests g ON g.id = d.guest_id WHERE g.event_id = ?1 ORDER BY d.guest_id, d.occurrence"
    )))
    .bind(event)
    .fetch_all(tx)
    .await
}

pub async fn set_date(tx: &mut SqliteConnection, d: &DateRow, now: &str) -> Result<(), sqlx::Error> {
    has_seen(tx, d.guest_id, now).await?;
    sqlx::query(
        "INSERT OR REPLACE INTO guest_dates (guest_id, occurrence, answer, answered_at, tell, next_at, tries)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(d.guest_id)
    .bind(&d.occurrence)
    .bind(&d.answer)
    .bind(&d.answered_at)
    .bind(d.tell)
    .bind(&d.next_at)
    .bind(d.tries)
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn delete_date(tx: &mut SqliteConnection, guest: i64, occurrence: &str) -> Result<(), sqlx::Error> {
    let sql = "DELETE FROM guest_dates WHERE guest_id = ?1 AND occurrence = ?2";
    sqlx::query(sql).bind(guest).bind(occurrence).execute(tx).await?;
    Ok(())
}

/// Guests whose answers to dates whoever invited them is to hear of now.
pub async fn dates_due(pool: &SqlitePool, now: &str) -> Result<Vec<i64>, sqlx::Error> {
    let sql = "SELECT DISTINCT guest_id FROM guest_dates WHERE tell = 1 AND next_at <= ?1 ORDER BY guest_id";
    sqlx::query_scalar(sql).bind(now).fetch_all(pool).await
}

/// Takes the mail about them on; all that wait go into the one.
pub async fn claim_dates(pool: &SqlitePool, guest: i64) -> Result<Vec<DateRow>, sqlx::Error> {
    let mut claimed: Vec<DateRow> = sqlx::query_as(
        "UPDATE guest_dates SET tell = 0 WHERE guest_id = ?1 AND tell = 1
         RETURNING guest_id, occurrence, answer, answered_at, tell, next_at, tries",
    )
    .bind(guest)
    .fetch_all(pool)
    .await?;
    claimed.sort_by(|a, b| a.occurrence.cmp(&b.occurrence));
    Ok(claimed)
}

/// Back to before the claim, where the answer is still the same.
pub async fn retry_date(pool: &SqlitePool, d: &DateRow, next: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE guest_dates SET tell = 1, tries = tries + 1, next_at = ?4 WHERE guest_id = ?1 AND occurrence = ?2 AND answer = ?3 AND tell = 0",
    )
    .bind(d.guest_id)
    .bind(&d.occurrence)
    .bind(&d.answer)
    .bind(next)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_copy(tx: &mut SqliteConnection, id: i64, copy: Option<i64>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE event_guests SET copy_id = ?2 WHERE id = ?1").bind(id).bind(copy).execute(tx).await?;
    Ok(())
}

/// A copy of an invitation goes for good; the event itself is elsewhere.
pub async fn delete_event(tx: &mut SqliteConnection, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM events WHERE id = ?1").bind(id).execute(tx).await?;
    Ok(())
}

pub async fn next_invite_seq(tx: &mut SqliteConnection, event: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE events SET invite_seq = invite_seq + 1 WHERE id = ?1").bind(event).execute(tx).await?;
    Ok(())
}

pub async fn invite_seq(tx: &mut SqliteConnection, event: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT invite_seq FROM events WHERE id = ?1").bind(event).fetch_one(tx).await
}

/// The guests are to hear of a change. `ask`: they have to answer again,
/// for the time is new, and that stays the news until they are told.
/// Whoever declined all of it hears only of a new time.
pub async fn guests_hear(tx: &mut SqliteConnection, event: i64, ask: bool, at: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE event_guests SET pending = CASE WHEN ?2 AND pending IS NOT 'invite' THEN 'moved' ELSE COALESCE(pending, 'update') END, next_at = ?3, tries = 0, failed = 0,
         answer = CASE WHEN ?2 THEN 'open' ELSE answer END, tell = CASE WHEN ?2 THEN 0 ELSE tell END,
         asked_seq = CASE WHEN ?2 THEN (SELECT invite_seq FROM events WHERE id = ?1) ELSE asked_seq END
         WHERE event_id = ?1 AND removed = 0
         AND (?2 OR answer <> 'declined' OR EXISTS (SELECT 1 FROM guest_dates d WHERE d.guest_id = event_guests.id AND d.answer <> 'declined'))
         AND (person_id IS NOT NULL OR mailed_at IS NOT NULL OR pending IS NOT NULL)",
    )
    .bind(event)
    .bind(ask)
    .bind(at)
    .execute(&mut *tx)
    .await?;
    if ask {
        // Those outside whom no mail reaches.
        sqlx::query(
            "UPDATE event_guests SET answer = 'open', tell = 0, asked_seq = (SELECT invite_seq FROM events WHERE id = ?1)
             WHERE event_id = ?1 AND removed = 0 AND answer <> 'open'",
        )
        .bind(event)
        .execute(tx)
        .await?;
    }
    Ok(())
}

/// `None`: nothing to send (any more).
pub async fn set_pending(tx: &mut SqliteConnection, id: i64, pending: Option<&str>, removed: bool, at: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE event_guests SET pending = ?2, next_at = ?4, tries = 0, failed = 0, tell = 0, removed = ?3 WHERE id = ?1")
        .bind(id)
        .bind(pending)
        .bind(removed)
        .bind(at)
        .execute(tx)
        .await?;
    Ok(())
}

pub async fn events_with_guests(tx: &mut SqliteConnection, calendar: i64) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{EVENT} WHERE calendar_id = ?1 AND deleted_at IS NULL AND id IN (SELECT event_id FROM event_guests)"
    )))
    .bind(calendar)
    .fetch_all(tx)
    .await
}

pub async fn personal_calendar(tx: &mut SqliteConnection, person: i64) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM calendars WHERE owner_id = ?1").bind(person).fetch_optional(tx).await
}

/// What the job has to send now.
pub async fn guests_due(pool: &SqlitePool, now: &str) -> Result<Vec<GuestRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{GUEST} WHERE (g.pending IS NOT NULL OR g.tell = 1) AND (g.next_at IS NULL OR g.next_at <= ?1) ORDER BY g.id"
    )))
    .bind(now)
    .fetch_all(pool)
    .await
}

/// Events from before the search was built, which it finds by their title
/// only: their ids and sources.
pub async fn search_to_fill(pool: &SqlitePool, most: i64) -> Result<Vec<(i64, String)>, sqlx::Error> {
    sqlx::query_as("SELECT e.id, e.source FROM search_to_fill f JOIN events e ON e.id = f.event_id ORDER BY e.id LIMIT ?1")
        .bind(most)
        .fetch_all(pool)
        .await
}

/// `text`: `None` if the source can't be read. An event that was changed
/// meanwhile has its text already.
pub async fn fill_search(tx: &mut SqliteConnection, id: i64, source: &str, text: Option<&str>) -> Result<(), sqlx::Error> {
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        sqlx::query("UPDATE events SET search_text = ?3 WHERE id = ?1 AND source = ?2")
            .bind(id)
            .bind(source)
            .bind(text)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("DELETE FROM search_to_fill WHERE event_id = ?1").bind(id).execute(tx).await?;
    Ok(())
}

/// Takes the mail to a guest on, unless something changed meanwhile. A
/// change from now on is a mail of its own.
pub async fn claim_mail(pool: &SqlitePool, id: i64, pending: &str) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("UPDATE event_guests SET pending = NULL WHERE id = ?1 AND pending = ?2").bind(id).bind(pending).execute(pool);
    Ok(done.await?.rows_affected() == 1)
}

pub async fn claim_tell(pool: &SqlitePool, id: i64, answer: &str) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("UPDATE event_guests SET tell = 0 WHERE id = ?1 AND tell = 1 AND answer = ?2").bind(id).bind(answer);
    Ok(done.execute(pool).await?.rows_affected() == 1)
}

pub async fn mail_sent(pool: &SqlitePool, id: i64, now: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE event_guests SET mailed_at = ?2, tries = 0, failed = 0 WHERE id = ?1").bind(id).bind(now).execute(pool).await?;
    Ok(())
}

pub async fn mail_failed(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE event_guests SET failed = 1, tries = 0 WHERE id = ?1").bind(id).execute(pool).await?;
    Ok(())
}

/// Back to before a claim, unless there is something newer to send.
pub async fn retry_mail(pool: &SqlitePool, id: i64, pending: Option<&str>, next: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE event_guests SET pending = COALESCE(pending, ?2), tell = CASE WHEN ?2 IS NULL THEN 1 ELSE tell END, tries = tries + 1,
         next_at = ?3 WHERE id = ?1",
    )
    .bind(id)
    .bind(pending)
    .bind(next)
    .execute(pool)
    .await?;
    Ok(())
}

/// Whoever is no longer invited and has heard of it.
pub async fn forget_removed(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM event_guests WHERE removed = 1 AND pending IS NULL").execute(pool).await?;
    Ok(())
}

pub async fn send_mailbox(tx: &mut SqliteConnection) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT send_mailbox_id FROM settings WHERE id = 1").fetch_one(tx).await
}

pub async fn set_send_mailbox(pool: &SqlitePool, id: Option<i64>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE settings SET send_mailbox_id = ?1 WHERE id = 1").bind(id).execute(pool).await?;
    Ok(())
}

// ---- Calendars people keep elsewhere (ADR 95) ----

#[derive(Debug, Clone, FromRow)]
pub struct OutsideRow {
    pub id: i64,
    pub person_id: i64,
    pub kind: String,
    pub name: String,
    /// Sealed.
    pub secret: String,
    pub created_at: String,
    pub fetched_at: Option<String>,
    pub tries: i64,
    pub problem: String,
    pub skipped: i64,
}

const OUTSIDE: &str = "SELECT id, person_id, kind, name, secret, created_at, fetched_at, tries, problem, skipped FROM outside_calendars";

/// Taken time elsewhere, as it is stored.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, FromRow)]
pub struct OutsideTime {
    pub starts_at: String,
    pub ends_at: String,
    pub all_day: bool,
}

pub async fn list_outside(pool: &SqlitePool, person: i64) -> Result<Vec<OutsideRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{OUTSIDE} WHERE person_id = ?1 ORDER BY id"))).bind(person).fetch_all(pool).await
}

pub async fn get_outside(tx: &mut SqliteConnection, id: i64) -> Result<Option<OutsideRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{OUTSIDE} WHERE id = ?1"))).bind(id).fetch_optional(tx).await
}

/// Those to be read again, the ones that waited longest first.
pub async fn outside_due(pool: &SqlitePool, now: &str, limit: i64) -> Result<Vec<OutsideRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{OUTSIDE} WHERE next_at <= ?1 ORDER BY next_at, id LIMIT ?2")))
        .bind(now)
        .bind(limit)
        .fetch_all(pool)
        .await
}

/// What a person's outside calendars take in a window: the kind and name
/// of the calendar with each.
pub async fn outside_times(
    pool: impl SqliteExecutor<'_>,
    person: i64,
    first: &str,
    last: &str,
) -> Result<Vec<(String, String, OutsideTime)>, sqlx::Error> {
    let rows: Vec<(String, String, String, String, bool)> = sqlx::query_as(
        "SELECT o.kind, o.name, t.starts_at, t.ends_at, t.all_day FROM outside_times t JOIN outside_calendars o ON o.id = t.outside_id
         WHERE o.person_id = ?1 AND t.starts_at < ?3 AND t.ends_at > ?2 ORDER BY t.starts_at, t.ends_at, o.id",
    )
    .bind(person)
    .bind(first)
    .bind(last)
    .fetch_all(pool)
    .await?;
    let time = |(kind, name, starts_at, ends_at, all_day)| (kind, name, OutsideTime { starts_at, ends_at, all_day });
    Ok(rows.into_iter().map(time).collect())
}

/// Without its secret, which is sealed for the id.
pub async fn insert_outside(tx: &mut SqliteConnection, person: i64, kind: &str, name: &str, now: &str) -> Result<i64, sqlx::Error> {
    let sql = "INSERT INTO outside_calendars (person_id, kind, name, secret, created_at, next_at) VALUES (?1, ?2, ?3, '', ?4, ?4)";
    Ok(sqlx::query(sql).bind(person).bind(kind).bind(name).bind(now).execute(tx).await?.last_insert_rowid())
}

/// Another secret in place of `old`. False when that isn't there any more.
pub async fn set_outside_secret(tx: &mut SqliteConnection, id: i64, old: &str, secret: &str) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("UPDATE outside_calendars SET secret = ?3 WHERE id = ?1 AND secret = ?2").bind(id).bind(old).bind(secret);
    Ok(done.execute(tx).await?.rows_affected() == 1)
}

/// What was read with `secret`; nothing changes if that was replaced or
/// the calendar removed meanwhile.
pub async fn set_outside_times(
    tx: &mut SqliteConnection,
    id: i64,
    secret: &str,
    times: &[OutsideTime],
    skipped: i64,
    now: &str,
    next: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE outside_calendars SET fetched_at = ?3, next_at = ?4, tries = 0, problem = '', skipped = ?5 WHERE id = ?1 AND secret = ?2",
    )
    .bind(id)
    .bind(secret)
    .bind(now)
    .bind(next)
    .bind(skipped)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM outside_times WHERE outside_id = ?1").bind(id).execute(&mut *tx).await?;
    for t in times {
        sqlx::query("INSERT INTO outside_times (outside_id, starts_at, ends_at, all_day) VALUES (?1, ?2, ?3, ?4)")
            .bind(id)
            .bind(&t.starts_at)
            .bind(&t.ends_at)
            .bind(t.all_day)
            .execute(&mut *tx)
            .await?;
    }
    Ok(true)
}

pub async fn set_outside_problem(pool: &SqlitePool, id: i64, secret: &str, problem: &str, next: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE outside_calendars SET tries = tries + 1, problem = ?3, next_at = ?4 WHERE id = ?1 AND secret = ?2")
        .bind(id)
        .bind(secret)
        .bind(problem)
        .bind(next)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn wait_outside(pool: &SqlitePool, id: i64, next: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE outside_calendars SET next_at = ?2 WHERE id = ?1").bind(id).bind(next).execute(pool).await?;
    Ok(())
}

pub async fn delete_outside(pool: &SqlitePool, person: i64, id: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("DELETE FROM outside_calendars WHERE id = ?1 AND person_id = ?2").bind(id).bind(person).execute(pool).await?;
    Ok(done.rows_affected() == 1)
}

pub async fn delete_outside_of(pool: &SqlitePool, person: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM outside_calendars WHERE person_id = ?1").bind(person).execute(pool).await?;
    Ok(())
}

/// The organisation's app at a provider.
#[derive(Debug, Clone, Default, FromRow)]
pub struct ClientRow {
    pub client_id: String,
    /// Sealed.
    pub client_secret: String,
    pub tenant: String,
}

pub async fn get_client(pool: &SqlitePool, kind: &str) -> Result<Option<ClientRow>, sqlx::Error> {
    let sql = "SELECT client_id, client_secret, tenant FROM outside_clients WHERE kind = ?1";
    sqlx::query_as(sql).bind(kind).fetch_optional(pool).await
}

pub async fn set_client(pool: &SqlitePool, kind: &str, c: &ClientRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO outside_clients (kind, client_id, client_secret, tenant) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (kind) DO UPDATE SET client_id = ?2, client_secret = ?3, tenant = ?4",
    )
    .bind(kind)
    .bind(&c.client_id)
    .bind(&c.client_secret)
    .bind(&c.tenant)
    .execute(pool)
    .await?;
    Ok(())
}

/// Whether a calendar of this kind has this problem.
pub async fn outside_has_problem(pool: &SqlitePool, kind: &str, problem: &str) -> Result<bool, sqlx::Error> {
    let sql = "SELECT EXISTS (SELECT 1 FROM outside_calendars WHERE kind = ?1 AND problem = ?2)";
    sqlx::query_scalar(sql).bind(kind).bind(problem).fetch_one(pool).await
}

/// Everything sealed, with the slot it was sealed for.
pub async fn sealed(pool: &SqlitePool) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT 'outside:' || id, secret FROM outside_calendars UNION ALL SELECT 'outside_client:' || kind, client_secret FROM outside_clients",
    )
    .fetch_all(pool)
    .await
}

// ---- Booking pages (ADR 96) ----

#[derive(Debug, Clone, FromRow)]
pub struct BookingPageRow {
    pub person_id: i64,
    pub slug: String,
    pub enabled: bool,
    pub title: String,
    pub intro: String,
    pub location: String,
    pub minutes: i64,
    pub buffer_minutes: i64,
    pub notice_hours: i64,
    pub days_ahead: i64,
    pub make_contact: bool,
}

const BOOKING_PAGE: &str = "SELECT person_id, slug, enabled, title, intro, location, minutes, buffer_minutes, notice_hours, days_ahead,
    make_contact FROM booking_pages";

pub async fn booking_page_of(tx: &mut SqliteConnection, person: i64) -> Result<Option<BookingPageRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{BOOKING_PAGE} WHERE person_id = ?1"))).bind(person).fetch_optional(tx).await
}

pub async fn open_booking_page(tx: &mut SqliteConnection, slug: &str) -> Result<Option<BookingPageRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{BOOKING_PAGE} WHERE slug = ?1 AND enabled = 1"))).bind(slug).fetch_optional(tx).await
}

pub async fn booking_slug_taken(tx: &mut SqliteConnection, slug: &str, person: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM booking_pages WHERE slug = ?1 AND person_id <> ?2)")
        .bind(slug)
        .bind(person)
        .fetch_one(tx)
        .await
}

/// Weekday, start and end.
pub async fn booking_hours(tx: &mut SqliteConnection, person: i64) -> Result<Vec<(i64, String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT weekday, starts, ends FROM booking_hours WHERE person_id = ?1 ORDER BY weekday").bind(person).fetch_all(tx).await
}

pub async fn set_booking_page(tx: &mut SqliteConnection, p: &BookingPageRow, hours: &[(i64, &str, &str)]) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO booking_pages (person_id, slug, enabled, title, intro, location, minutes, buffer_minutes, notice_hours, days_ahead,
         make_contact) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (person_id) DO UPDATE SET slug = excluded.slug, enabled = excluded.enabled, title = excluded.title,
         intro = excluded.intro, location = excluded.location, minutes = excluded.minutes, buffer_minutes = excluded.buffer_minutes,
         notice_hours = excluded.notice_hours, days_ahead = excluded.days_ahead, make_contact = excluded.make_contact",
    )
    .bind(p.person_id)
    .bind(&p.slug)
    .bind(p.enabled)
    .bind(&p.title)
    .bind(&p.intro)
    .bind(&p.location)
    .bind(p.minutes)
    .bind(p.buffer_minutes)
    .bind(p.notice_hours)
    .bind(p.days_ahead)
    .bind(p.make_contact)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM booking_hours WHERE person_id = ?1").bind(p.person_id).execute(&mut *tx).await?;
    for (weekday, starts, ends) in hours {
        sqlx::query("INSERT INTO booking_hours (person_id, weekday, starts, ends) VALUES (?1, ?2, ?3, ?4)")
            .bind(p.person_id)
            .bind(weekday)
            .bind(starts)
            .bind(ends)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

/// Events in a calendar that were booked and cancelled by who booked them,
/// with nobody else invited: their time is free again.
pub async fn cancelled_bookings(conn: impl SqliteExecutor<'_>, calendar: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT e.id FROM events e JOIN event_guests g ON g.event_id = e.id WHERE e.calendar_id = ?1 AND g.booked = 1
         AND g.answer = 'declined'
         AND NOT EXISTS (SELECT 1 FROM event_guests o WHERE o.event_id = e.id AND o.id <> g.id AND o.removed = 0)",
    )
    .bind(calendar)
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone, FromRow)]
pub struct BookingRow {
    pub event_id: i64,
    pub person_id: i64,
    pub name: String,
    pub email: String,
    pub message: String,
    pub starts_at: String,
    pub created_at: String,
    pub tell: bool,
    pub contact: bool,
    pub tries: i64,
}

const BOOKING: &str = "SELECT event_id, person_id, name, email, message, starts_at, created_at, tell, contact, tries FROM bookings";

/// Due at once.
pub async fn insert_booking(tx: &mut SqliteConnection, b: &BookingRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO bookings (event_id, person_id, name, email, message, starts_at, created_at, tell, contact, next_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?7)",
    )
    .bind(b.event_id)
    .bind(b.person_id)
    .bind(&b.name)
    .bind(&b.email)
    .bind(&b.message)
    .bind(&b.starts_at)
    .bind(&b.created_at)
    .bind(b.tell)
    .bind(b.contact)
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn booking_of(pool: &SqlitePool, event: i64) -> Result<Option<BookingRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{BOOKING} WHERE event_id = ?1"))).bind(event).fetch_optional(pool).await
}

/// How often a page was booked since, and how many appointments an address
/// still has to come, with anyone.
pub async fn booking_counts(
    tx: &mut SqliteConnection,
    person: i64,
    since: &str,
    email: &str,
    now: &str,
) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM bookings WHERE person_id = ?1 AND created_at > ?2),
         (SELECT COUNT(*) FROM bookings WHERE email = ?3 AND starts_at > ?4)",
    )
    .bind(person)
    .bind(since)
    .bind(email)
    .bind(now)
    .fetch_one(tx)
    .await
}

pub async fn bookings_due(pool: &SqlitePool, now: &str) -> Result<Vec<BookingRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{BOOKING} WHERE (tell = 1 OR contact = 1) AND next_at <= ?1 ORDER BY event_id")))
        .bind(now)
        .fetch_all(pool)
        .await
}

/// Takes the mail about a booking on; `false`: someone else has.
pub async fn claim_booking_mail(pool: &SqlitePool, event: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("UPDATE bookings SET tell = 0 WHERE event_id = ?1 AND tell = 1").bind(event).execute(pool).await?;
    Ok(done.rows_affected() == 1)
}

pub async fn booking_contact_done(tx: &mut SqliteConnection, event: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE bookings SET contact = 0 WHERE event_id = ?1").bind(event).execute(tx).await?;
    Ok(())
}

/// Tries again what is left to do.
pub async fn retry_booking(pool: &SqlitePool, event: i64, tell: bool, next: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE bookings SET tell = MAX(tell, ?2), tries = tries + 1, next_at = ?3 WHERE event_id = ?1")
        .bind(event)
        .bind(tell)
        .bind(next)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn privacy_url(tx: &mut SqliteConnection) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT privacy_url FROM settings WHERE id = 1").fetch_one(tx).await
}

pub async fn set_privacy_url(pool: &SqlitePool, url: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE settings SET privacy_url = ?1 WHERE id = 1").bind(url).execute(pool).await?;
    Ok(())
}
