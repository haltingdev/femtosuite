//! The daily limit of a mailbox: how much mail it may store per day.
//!
//! Without one, a flood of mail (or one sender in a loop) fills the
//! database. Every stored mail is counted in `mailbox_daily_usage`, in
//! the transaction that stores it. At the limit the fetch stops for the
//! rest of the day (UTC) and leaves the mail on the server, unfetched
//! and with `last_uid` where it is, so it comes in the next day: nothing
//! is lost, only late.

use std::collections::HashSet;

use sqlx::{SqliteConnection, SqlitePool};

use super::MailSettings;

/// `TINY_MAIL_DAILY_MAX_MAILS`: mails a mailbox stores per day. Far above
/// a busy support address, and still lets a mailbox that is connected
/// with years of mail in it come in within days.
pub const DEFAULT_DAILY_MAX_MAILS: u64 = 5000;
/// `TINY_MAIL_DAILY_MAX_BYTES`: their size together, 1 GiB.
pub const DEFAULT_DAILY_MAX_BYTES: u64 = 1024 * 1024 * 1024;

/// Count one stored mail of today, in the transaction that stores it.
pub async fn record(conn: &mut SqliteConnection, mailbox_id: i64, bytes: usize) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO mailbox_daily_usage (mailbox_id, day, mails, bytes) VALUES (?1, strftime('%Y-%m-%d', 'now'), 1, ?2)
         ON CONFLICT(mailbox_id, day) DO UPDATE SET mails = mails + 1, bytes = bytes + excluded.bytes",
    )
    .bind(mailbox_id)
    .bind(bytes as i64)
    .execute(conn)
    .await
    .map(|_| ())
}

/// The condition "today's row is at a limit"; ?1 mails, ?2 bytes, 0 for
/// no limit.
const AT_LIMIT: &str = "day = strftime('%Y-%m-%d', 'now') AND ((?1 > 0 AND mails >= ?1) OR (?2 > 0 AND bytes >= ?2))";

/// Whether the mailbox has reached a limit today. The first time this
/// is noticed, it is logged.
pub async fn reached(pool: &SqlitePool, settings: &MailSettings, mailbox_id: i64) -> sqlx::Result<bool> {
    let today: Option<(i64, i64, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT mails, bytes, capped_at IS NOT NULL FROM mailbox_daily_usage WHERE mailbox_id = ?3 AND {AT_LIMIT}"
    )))
    .bind(settings.daily_max_mails as i64)
    .bind(settings.daily_max_bytes as i64)
    .bind(mailbox_id)
    .fetch_optional(pool)
    .await?;
    let Some((mails, bytes, logged)) = today else {
        return Ok(false);
    };
    if !logged {
        // Only the process whose update lands logs it.
        let first = sqlx::query(
            "UPDATE mailbox_daily_usage SET capped_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE mailbox_id = ? AND day = strftime('%Y-%m-%d', 'now') AND capped_at IS NULL",
        )
        .bind(mailbox_id)
        .execute(pool)
        .await?
        .rows_affected()
            > 0;
        if first {
            tracing::warn!(target: "audit", log = "audit", event = "mailbox.daily_limit_reached", mailbox_id, mails, bytes,
                max_mails = settings.daily_max_mails, max_bytes = settings.daily_max_bytes);
        }
    }
    Ok(true)
}

/// The mailboxes that are paused for the rest of today, for the
/// mailboxes page.
pub async fn paused_today(pool: &SqlitePool, settings: &MailSettings) -> sqlx::Result<HashSet<i64>> {
    let ids: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT mailbox_id FROM mailbox_daily_usage WHERE {AT_LIMIT}")))
        .bind(settings.daily_max_mails as i64)
        .bind(settings.daily_max_bytes as i64)
        .fetch_all(pool)
        .await?;
    Ok(ids.into_iter().collect())
}
