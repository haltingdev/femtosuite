//! SQL for tiny-calendar's database. Reads of calendars and events are
//! for `access::Reader` only, which knows what the caller may see.

use sqlx::{FromRow, SqliteConnection, SqlitePool};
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

pub async fn set_calendar_deleted(pool: &SqlitePool, id: i64, at: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE calendars SET deleted_at = ?2 WHERE id = ?1").bind(id).bind(at).execute(pool).await?;
    Ok(())
}

// ---- Events ----

const EVENT: &str = "SELECT id, calendar_id, uid, source, etag, title, starts_at, private, created_by, updated_at, deleted_at FROM events";

/// Events of a calendar that may have occurrences in the window.
pub async fn events_between(pool: &SqlitePool, calendar: i64, from: &str, to: &str) -> Result<Vec<EventRow>, sqlx::Error> {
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
