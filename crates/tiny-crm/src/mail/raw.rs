//! Raw mail (the original `.eml`), kept in the table `raw_mails` for
//! audit and re-parsing (ADR 65). The message or inbox row names it in
//! `raw_path`: `<mailbox id>/<yyyy>/<message id>.eml`.
//!
//! Before ADR 65 the mails were files at that path under
//! `TINY_MAIL_DIR`. [`import_files`] copies them into the database;
//! until it has, [`read`] falls back to the file.

use sqlx::{SqliteConnection, SqlitePool};
use std::path::{Component, Path, PathBuf};

/// The `raw_path` of a message's raw mail.
pub fn message_path(mailbox_id: i64, year: i16, message_row_id: i64) -> String {
    format!("{mailbox_id}/{year}/{message_row_id}.eml")
}

/// The `raw_path` of a mail waiting in the triage inbox. It keeps this
/// path when the mail is accepted.
pub fn inbox_path(mailbox_id: i64, year: i16, inbox_row_id: i64) -> String {
    format!("{mailbox_id}/{year}/inbox-{inbox_row_id}.eml")
}

/// Store a raw mail, in the transaction that stores its row.
pub async fn store(conn: &mut SqliteConnection, path: &str, raw: &[u8]) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO raw_mails (path, content) VALUES (?, ?)").bind(path).bind(raw).execute(conn).await.map(|_| ())
}

/// A stored raw mail; `None` when there is none.
pub async fn read(pool: &SqlitePool, mail_dir: &Path, path: &str) -> anyhow::Result<Option<Vec<u8>>> {
    let stored = sqlx::query_scalar("SELECT content FROM raw_mails WHERE path = ?").bind(path).fetch_optional(pool).await?;
    match stored {
        Some(raw) => Ok(Some(raw)),
        None => Ok(read_file(mail_dir, path).await?),
    }
}

/// Delete a raw mail (retention), and its file if there still is one.
pub async fn remove(pool: &SqlitePool, mail_dir: &Path, path: &str) -> anyhow::Result<()> {
    let file = file_path(mail_dir, path)?;
    sqlx::query("DELETE FROM raw_mails WHERE path = ?").bind(path).execute(pool).await?;
    match tokio::fs::remove_file(file).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// The messages a delete is about to remove: a ticket's, or one.
#[derive(Debug, Clone, Copy)]
pub enum Deleted {
    Ticket(i64),
    Message(i64),
}

/// The SHA-256 of a mail's de-duplication key, as `deleted_mails` keeps it.
pub fn key_hash(key: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether this mail was imported into the mailbox before and deleted
/// since: it must not come back as a new ticket.
pub async fn was_deleted(pool: &SqlitePool, mailbox_id: i64, key: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM deleted_mails WHERE mailbox_id = ? AND key_hash = ?)")
        .bind(mailbox_id)
        .bind(key_hash(key))
        .fetch_one(pool)
        .await
}

/// Delete the original mails of messages, in the transaction that
/// deletes the messages and before it does. Whoever deletes a ticket
/// expects its mail to be gone, so:
///
/// - the row in `raw_mails` goes, unless a message that stays names it;
/// - the triage inbox's copy of an accepted mail loses its text, as
///   retention does it ([`crate::inbox::strip_expired`]);
/// - a hash of the mail's key stays in `deleted_mails`, so that reading
///   the mailbox from the start doesn't bring the mail back.
///
/// Returns the paths, for [`remove_files`] after the commit.
pub async fn forget(conn: &mut SqliteConnection, deleted: Deleted) -> sqlx::Result<Vec<String>> {
    let (column, id) = match deleted {
        Deleted::Ticket(id) => ("ticket_id", id),
        Deleted::Message(id) => ("id", id),
    };
    let rows: Vec<(Option<i64>, Option<String>, String, String)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT mailbox_id, message_id, direction, raw_path FROM messages WHERE {column} = ?")))
            .bind(id)
            .fetch_all(&mut *conn)
            .await?;
    let mut paths = Vec::new();
    for (mailbox_id, key, direction, path) in rows {
        // Only mail that came in can come in again.
        if let (Some(mailbox_id), Some(key), "inbound") = (mailbox_id, key.filter(|k| !k.is_empty()), direction.as_str()) {
            sqlx::query("INSERT OR IGNORE INTO deleted_mails (mailbox_id, key_hash) VALUES (?, ?)")
                .bind(mailbox_id)
                .bind(key_hash(&key))
                .execute(&mut *conn)
                .await?;
        }
        if path.is_empty() {
            continue;
        }
        // A message that stays may name the same mail.
        let shared: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM messages WHERE raw_path = ?1 AND {column} <> ?2)"
        )))
        .bind(&path)
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
        if shared {
            continue;
        }
        sqlx::query("DELETE FROM raw_mails WHERE path = ?").bind(&path).execute(&mut *conn).await?;
        // The inbox row keeps the decision and the Message-ID (a
        // re-fetch stays a duplicate), like a mail past its retention.
        sqlx::query(
            "UPDATE inbox_mails SET body = '', body_full = '', raw_path = '', to_emails = '', cc_emails = '',
                 from_name = '', requester_name = '', in_reply_to = '', mail_references = '',
                 from_email = CASE WHEN instr(from_email, '@') > 0 THEN substr(from_email, instr(from_email, '@')) ELSE '' END,
                 requester_email = CASE WHEN instr(requester_email, '@') > 0 THEN substr(requester_email, instr(requester_email, '@')) ELSE '' END,
                 stripped_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE raw_path = ?",
        )
        .bind(&path)
        .execute(&mut *conn)
        .await?;
        paths.push(path);
    }
    Ok(paths)
}

/// Delete the original mails that only a mailbox's triage inbox names,
/// in the transaction that deletes the mailbox (its inbox rows go with
/// it; tickets and their mails stay). Returns the paths, for
/// [`remove_files`] after the commit.
pub async fn forget_inbox_of(conn: &mut SqliteConnection, mailbox_id: i64) -> sqlx::Result<Vec<String>> {
    let paths: Vec<String> = sqlx::query_scalar(
        "SELECT raw_path FROM inbox_mails i WHERE mailbox_id = ? AND raw_path <> ''
         AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.raw_path = i.raw_path)",
    )
    .bind(mailbox_id)
    .fetch_all(&mut *conn)
    .await?;
    for path in &paths {
        sqlx::query("DELETE FROM raw_mails WHERE path = ?").bind(path).execute(&mut *conn).await?;
    }
    Ok(paths)
}

/// Remove what is left of deleted mails under `TINY_MAIL_DIR` (files
/// from before ADR 65). After the commit and best effort: the database
/// no longer names them, so nothing reads or imports them again.
pub async fn remove_files(mail_dir: &Path, paths: &[String]) {
    for path in paths {
        let Ok(file) = file_path(mail_dir, path) else { continue };
        match tokio::fs::remove_file(file).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!(target: "mail", log = "mail", event = "raw_mail.file_not_removed", path, error = %e);
            }
            _ => {}
        }
    }
}

/// What [`import_files`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub imported: usize,
    /// Rows whose raw mail is neither in the database nor a readable file.
    pub missing: usize,
}

/// Copy raw mails that are still files into the database. The files
/// stay: an older version may still read them (rollback). Safe to
/// repeat, which also picks up what an older version running alongside
/// has written since.
pub async fn import_files(pool: &SqlitePool, mail_dir: &Path) -> sqlx::Result<ImportReport> {
    let paths: Vec<String> = sqlx::query_scalar(
        "SELECT raw_path FROM (SELECT raw_path FROM messages UNION SELECT raw_path FROM inbox_mails)
         WHERE raw_path <> '' AND raw_path NOT IN (SELECT path FROM raw_mails)",
    )
    .fetch_all(pool)
    .await?;
    let mut report = ImportReport::default();
    for path in &paths {
        let raw = match read_file(mail_dir, path).await {
            Ok(Some(raw)) => raw,
            Ok(None) => {
                report.missing += 1;
                continue;
            }
            Err(e) => {
                tracing::warn!(target: "mail", log = "mail", event = "raw_mail.unreadable", path, error = %e);
                report.missing += 1;
                continue;
            }
        };
        // Only while a row still names it: retention may have removed the
        // mail since the list was read.
        let stored = sqlx::query(
            "INSERT OR IGNORE INTO raw_mails (path, content)
             SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM messages WHERE raw_path = ?1)
                 OR EXISTS (SELECT 1 FROM inbox_mails WHERE raw_path = ?1)",
        )
        .bind(path)
        .bind(raw)
        .execute(pool)
        .await?;
        report.imported += stored.rows_affected() as usize;
    }
    Ok(report)
}

/// The file of a raw mail. Refuses paths that would leave `mail_dir`.
fn file_path(mail_dir: &Path, path: &str) -> std::io::Result<PathBuf> {
    let rel = Path::new(path);
    if path.is_empty() || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad raw mail path"));
    }
    Ok(mail_dir.join(rel))
}

async fn read_file(mail_dir: &Path, path: &str) -> std::io::Result<Option<Vec<u8>>> {
    match tokio::fs::read(file_path(mail_dir, path)?).await {
        Ok(raw) => Ok(Some(raw)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_paths_stay_in_the_mail_dir() {
        let dir = Path::new("/data/mail");
        for bad in ["", "../etc/passwd", "/etc/passwd", "1/../../x.eml"] {
            assert!(file_path(dir, bad).is_err(), "{bad}");
        }
        assert_eq!(file_path(dir, &message_path(3, 2026, 42)).unwrap(), Path::new("/data/mail/3/2026/42.eml"));
    }
}
