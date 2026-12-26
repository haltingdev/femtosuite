//! SQL for tiny-calendar's database. Reads of calendars and events are
//! for `access::Reader` only, which knows what the caller may see.

use sqlx::{FromRow, SqliteConnection, SqlitePool};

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
pub struct EventData {
    pub uid: String,
    pub source: String,
    pub title: String,
    pub starts_at: String,
    pub ends_at: Option<String>,
    pub private: bool,
}

// ---- Calendars ----

/// All of them, those in the trash included.
pub async fn list_calendars(pool: &SqlitePool) -> Result<Vec<CalendarRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, kind, name, color, owner_id, share, created_by, deleted_at FROM calendars ORDER BY kind, name, id")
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
        "INSERT INTO events (calendar_id, uid, source, etag, title, starts_at, ends_at, private, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10) RETURNING id",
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
    .fetch_one(tx)
    .await
}

pub async fn update_event(tx: &mut SqliteConnection, id: i64, e: &EventData, etag: &str, now: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE events SET source = ?2, etag = ?3, title = ?4, starts_at = ?5, ends_at = ?6, private = ?7, updated_at = ?8 WHERE id = ?1",
    )
    .bind(id)
    .bind(&e.source)
    .bind(etag)
    .bind(&e.title)
    .bind(&e.starts_at)
    .bind(&e.ends_at)
    .bind(e.private)
    .bind(now)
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
