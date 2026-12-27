//! Fetching over IMAP: incremental by UID, idempotent, crash-safe.
//!
//! - `UID FETCH last_uid+1:*`; a changed `UIDVALIDITY` resyncs from
//!   scratch (dedup on Message-ID prevents doubles).
//! - `last_uid` advances only after a mail is stored or deliberately
//!   dropped, and only then is the mail moved/flagged — a crash
//!   re-imports rather than loses.
//! - Oversized mail is logged and skipped; at most `max_per_poll`
//!   messages per round, so one backlog doesn't block everything.
//! - A mail whose import fails is tried again on the next polls and
//!   skipped after `MAX_INGEST_ATTEMPTS`, with a row in
//!   `mail_ingest_failures`: one mail never holds up a mailbox. Errors
//!   of the connection (login, IMAP) still end the round.
//! - At the mailbox's daily limit (see `usage`) the round ends and the
//!   rest stays on the server, unfetched, until the next day.
//! - Each mailbox is polled in its own task: a panic in one fetch
//!   doesn't end the poller or the other mailboxes' rounds.

use sqlx::SqlitePool;
use tiny_crm_api::Mailbox;
use tiny_mail_core::MailError;

use super::logins::{login_for, mark_needs_reconnect, LoginError};
use super::{ingest_mail, Ingested, MailSettings};

/// The result of one fetch round.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FetchReport {
    pub created: usize,
    pub appended: usize,
    pub duplicates: usize,
    pub dropped: usize,
    /// New mail now waiting in the triage inbox.
    pub queued: usize,
    pub skipped_too_large: usize,
    /// Skipped because importing them kept failing (see
    /// `mail_ingest_failures`).
    pub failed: usize,
    /// More messages are waiting (the per-poll limit was reached).
    pub more: bool,
    /// The mailbox is at its daily limit: what is left stays on the
    /// server until tomorrow.
    pub paused: bool,
}

#[derive(Debug)]
pub enum FetchError {
    /// The org doesn't use tickets (ADR 97): what came in would be seen by
    /// nobody, so it waits at the provider.
    TicketsOff,
    /// Another fetch of this mailbox is running.
    Busy,
    /// Paused until an admin fixes the login.
    NeedsReconnect,
    Login(LoginError),
    Mail(MailError),
    Other(anyhow::Error),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::TicketsOff => f.write_str("tickets are switched off"),
            FetchError::Busy => f.write_str("a fetch is already running"),
            FetchError::NeedsReconnect => f.write_str("the login was refused; save new credentials or reconnect"),
            FetchError::Login(e) => write!(f, "{e}"),
            FetchError::Mail(e) => write!(f, "{e}"),
            FetchError::Other(e) => write!(f, "{e:#}"),
        }
    }
}

/// How often a mail's import is tried (once per poll) before the mail
/// is skipped. More than one, so a passing fault (a locked database, a
/// full disk) doesn't cost a mail.
pub const MAX_INGEST_ATTEMPTS: i64 = 3;

/// Releases the per-mailbox busy flag on drop.
struct BusyGuard<'a> {
    settings: &'a MailSettings,
    id: i64,
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.settings.busy.lock().unwrap().remove(&self.id);
    }
}

/// Fetch new mail of one mailbox now.
pub async fn fetch_mailbox(pool: &SqlitePool, settings: &MailSettings, mailbox_id: i64) -> Result<FetchReport, FetchError> {
    if !tiny_core::features::on("crm.tickets") {
        return Err(FetchError::TicketsOff);
    }
    if !settings.busy.lock().unwrap().insert(mailbox_id) {
        return Err(FetchError::Busy);
    }
    let _guard = BusyGuard { settings, id: mailbox_id };
    // The flag covers this process, the lease the others on this
    // database (ADR 70).
    let lease = tiny_core::lease::acquire(pool, &format!("mail.fetch:{mailbox_id}")).await.map_err(|e| FetchError::Other(e.into()))?;
    let Some(lease) = lease else {
        return Err(FetchError::Busy);
    };
    let result = fetch_leased(pool, settings, mailbox_id).await;
    lease.release().await;
    result
}

async fn fetch_leased(pool: &SqlitePool, settings: &MailSettings, mailbox_id: i64) -> Result<FetchReport, FetchError> {
    let mailbox = crate::db::get_mailbox(pool, mailbox_id).await.map_err(|e| FetchError::Other(e.into()))?;
    if mailbox.needs_reconnect {
        return Err(FetchError::NeedsReconnect);
    }
    let result = fetch_inner(pool, settings, &mailbox).await;
    let error = match &result {
        Ok(_) => String::new(),
        Err(e) => e.to_string(),
    };
    let needs_admin = match &result {
        Err(FetchError::Login(e)) => e.needs_admin(),
        Err(FetchError::Mail(e)) => e.is_auth(),
        _ => false,
    };
    if needs_admin {
        mark_needs_reconnect(pool, settings, mailbox.id, &error).await;
    } else {
        let _ = sqlx::query("UPDATE mailboxes SET last_polled_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), last_error = ? WHERE id = ?")
            .bind(&error)
            .bind(mailbox.id)
            .execute(pool)
            .await;
    }
    match &result {
        Ok(r) if r.created + r.appended + r.queued + r.dropped + r.skipped_too_large + r.failed > 0 => {
            tracing::info!(target: "mail", log = "mail", event = "mailbox.fetched", mailbox_id = mailbox.id,
                created = r.created, appended = r.appended, queued = r.queued, duplicates = r.duplicates,
                dropped = r.dropped, skipped = r.skipped_too_large, failed = r.failed);
        }
        Err(e) => tracing::warn!(target: "mail", log = "mail", event = "mailbox.fetch_failed", mailbox_id = mailbox.id, error = %e),
        _ => {}
    }
    result
}

async fn fetch_inner(pool: &SqlitePool, settings: &MailSettings, mailbox: &Mailbox) -> Result<FetchReport, FetchError> {
    // Paused for today: no need to log in to find that out again.
    if super::usage::reached(pool, settings, mailbox.id).await.map_err(|e| FetchError::Other(e.into()))? {
        return Ok(FetchReport { paused: true, ..FetchReport::default() });
    }
    let login = login_for(pool, settings, mailbox).await.map_err(FetchError::Login)?;
    let mut session = settings.backend.open_imap(&login.imap).await.map_err(FetchError::Mail)?;
    let result = fetch_session(pool, settings, mailbox, session.as_mut()).await;
    let _ = session.logout().await;
    result
}

async fn fetch_session(
    pool: &SqlitePool,
    settings: &MailSettings,
    mailbox: &Mailbox,
    session: &mut dyn tiny_mail_core::ImapSession,
) -> Result<FetchReport, FetchError> {
    let folder = session.select(&mailbox.imap_folder).await.map_err(FetchError::Mail)?;
    let (stored_validity, mut last_uid): (i64, i64) = sqlx::query_as("SELECT uidvalidity, last_uid FROM mailboxes WHERE id = ?")
        .bind(mailbox.id)
        .fetch_one(pool)
        .await
        .map_err(|e| FetchError::Other(e.into()))?;
    if stored_validity != folder.uid_validity as i64 {
        if stored_validity != 0 {
            tracing::warn!(target: "mail", log = "mail", event = "mailbox.uidvalidity_changed", mailbox_id = mailbox.id,
                old = stored_validity, new = folder.uid_validity);
        }
        last_uid = 0;
        sqlx::query("UPDATE mailboxes SET uidvalidity = ?, last_uid = 0 WHERE id = ?")
            .bind(folder.uid_validity as i64)
            .bind(mailbox.id)
            .execute(pool)
            .await
            .map_err(|e| FetchError::Other(e.into()))?;
    }

    let mut list = session.list_after(last_uid.max(0) as u32).await.map_err(FetchError::Mail)?;
    let mut report = FetchReport::default();
    let validity = folder.uid_validity as i64;
    // Mails that failed on earlier polls and are being tried again.
    let retried: std::collections::HashSet<i64> =
        sqlx::query_scalar("SELECT uid FROM mail_ingest_failures WHERE mailbox_id = ? AND uidvalidity = ? AND skipped_at IS NULL")
            .bind(mailbox.id)
            .bind(validity)
            .fetch_all(pool)
            .await
            .map_err(|e| FetchError::Other(e.into()))?
            .into_iter()
            .collect();
    if list.len() > settings.max_per_poll {
        list.truncate(settings.max_per_poll);
        report.more = true;
    }
    for msg in list {
        if msg.size > settings.max_message_bytes {
            tracing::warn!(target: "mail", log = "mail", event = "mail.skipped_too_large", mailbox_id = mailbox.id,
                uid = msg.uid, size = msg.size);
            report.skipped_too_large += 1;
            advance(pool, mailbox.id, msg.uid).await?;
            continue;
        }
        // At the daily limit this mail and those after it stay where they
        // are: not fetched, `last_uid` not moved, so tomorrow's first
        // poll starts with them.
        if super::usage::reached(pool, settings, mailbox.id).await.map_err(|e| FetchError::Other(e.into()))? {
            report.paused = true;
            report.more = false;
            break;
        }
        let raw = session.fetch(msg.uid).await.map_err(FetchError::Mail)?;
        let outcome = match ingest_mail(pool, settings, mailbox, &raw).await {
            Ok(outcome) => outcome,
            Err(e) => {
                // This mail's fault or a passing one: count it. Below
                // the limit the round ends here and the next poll tries
                // again; at the limit the mail is skipped for good and
                // left on the server as it is.
                let attempts = record_failure(pool, mailbox.id, validity, msg.uid, &format!("{e:#}")).await?;
                if attempts < MAX_INGEST_ATTEMPTS {
                    return Err(FetchError::Other(e));
                }
                tracing::error!(target: "mail", log = "mail", event = "mail.ingest_skipped", mailbox_id = mailbox.id,
                    uid = msg.uid, uidvalidity = validity, attempts, error = %format!("{e:#}"));
                report.failed += 1;
                advance(pool, mailbox.id, msg.uid).await?;
                continue;
            }
        };
        if retried.contains(&(msg.uid as i64)) {
            // It went through after all.
            sqlx::query("DELETE FROM mail_ingest_failures WHERE mailbox_id = ? AND uidvalidity = ? AND uid = ? AND skipped_at IS NULL")
                .bind(mailbox.id)
                .bind(validity)
                .bind(msg.uid as i64)
                .execute(pool)
                .await
                .map_err(|e| FetchError::Other(e.into()))?;
        }
        match outcome {
            Ingested::Created { .. } => report.created += 1,
            Ingested::Appended { .. } => report.appended += 1,
            Ingested::Duplicate { .. } | Ingested::QueuedDuplicate { .. } => report.duplicates += 1,
            Ingested::Queued { .. } => report.queued += 1,
            Ingested::Dropped { .. } | Ingested::Blocked { .. } => report.dropped += 1,
        }
        // Stored (or deliberately dropped): remember, then act on it.
        advance(pool, mailbox.id, msg.uid).await?;
        match mailbox.after_import.as_str() {
            "move" => session.move_to(msg.uid, &mailbox.move_folder).await.map_err(FetchError::Mail)?,
            "flag" => session.mark_seen(msg.uid).await.map_err(FetchError::Mail)?,
            _ => {} // track: leave the mail as it is
        }
    }
    Ok(report)
}

async fn advance(pool: &SqlitePool, mailbox_id: i64, uid: u32) -> Result<(), FetchError> {
    sqlx::query("UPDATE mailboxes SET last_uid = MAX(last_uid, ?) WHERE id = ?")
        .bind(uid as i64)
        .bind(mailbox_id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| FetchError::Other(e.into()))
}

/// Count a failed import of one mail; returns the attempts so far. At
/// `MAX_INGEST_ATTEMPTS` the row is marked skipped.
async fn record_failure(pool: &SqlitePool, mailbox_id: i64, validity: i64, uid: u32, error: &str) -> Result<i64, FetchError> {
    let error: String = error.chars().take(1000).collect();
    let db = |e: sqlx::Error| FetchError::Other(e.into());
    let attempts: i64 = sqlx::query_scalar(
        "INSERT INTO mail_ingest_failures (mailbox_id, uidvalidity, uid, error) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(mailbox_id, uidvalidity, uid) DO UPDATE SET
             attempts = attempts + 1, error = excluded.error,
             last_failed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         RETURNING attempts",
    )
    .bind(mailbox_id)
    .bind(validity)
    .bind(uid as i64)
    .bind(&error)
    .fetch_one(pool)
    .await
    .map_err(db)?;
    if attempts >= MAX_INGEST_ATTEMPTS {
        sqlx::query(
            "UPDATE mail_ingest_failures SET skipped_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE mailbox_id = ?1 AND uidvalidity = ?2 AND uid = ?3",
        )
        .bind(mailbox_id)
        .bind(validity)
        .bind(uid as i64)
        .execute(pool)
        .await
        .map_err(db)?;
    }
    Ok(attempts)
}

/// "Test connection": IMAP login + folder select, SMTP EHLO + auth.
/// Returns (imap result, smtp result) as error texts.
pub async fn test_connection(pool: &SqlitePool, settings: &MailSettings, mailbox: &Mailbox) -> (Result<u32, String>, Result<(), String>) {
    let login = match login_for(pool, settings, mailbox).await {
        Ok(l) => l,
        Err(e) => {
            let msg = e.to_string();
            return (Err(msg.clone()), Err(msg));
        }
    };
    let imap = async {
        let mut s = settings.backend.open_imap(&login.imap).await?;
        let folder = s.select(&mailbox.imap_folder).await;
        let _ = s.logout().await;
        folder.map(|f| f.exists)
    }
    .await
    .map_err(|e| e.to_string());
    let smtp = settings.backend.check_smtp(&login.smtp).await.map_err(|e| e.to_string());
    tracing::info!(target: "audit", log = "audit", event = "mailbox.tested", mailbox_id = mailbox.id,
        imap_ok = imap.is_ok(), smtp_ok = smtp.is_ok());
    (imap, smtp)
}

/// The background poller: every `poll_secs`, fetch every enabled
/// mailbox that isn't paused, concurrently. Several processes on one
/// database share the work by leases (ADR 70): one per mailbox, and one
/// for the hourly housekeeping.
pub fn spawn_poller(pool: SqlitePool, settings: MailSettings) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(settings.poll_secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_hourly: Option<std::time::Instant> = None;
        loop {
            tick.tick().await;
            let first = last_hourly.is_none();
            let hourly = last_hourly.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(3600));
            if hourly {
                last_hourly = Some(std::time::Instant::now());
            }
            let housekeeping = if hourly { housekeeping_lease(&pool).await } else { None };
            if housekeeping.is_some() {
                import_raw_files(&pool, &settings, first).await;
            }
            // Nobody would see what comes in while the org doesn't use
            // tickets (ADR 97); it waits at the provider. Replies that are
            // written go out all the same (`outbox`).
            if tiny_core::features::job_may_run("crm.tickets").await {
                poll_all(&pool, &settings).await;
            }
            // Retention for dismissed inbox mail.
            if let Some(lease) = housekeeping {
                if let Err(e) = crate::inbox::strip_expired(&pool, &settings.mail_dir).await {
                    tracing::warn!(target: "mail", log = "mail", event = "inbox.strip_failed", error = %e);
                }
                lease.release().await;
            }
        }
    })
}

/// The lease for the hourly jobs; `None` when another process has it.
async fn housekeeping_lease(pool: &SqlitePool) -> Option<tiny_core::lease::Lease> {
    match tiny_core::lease::acquire(pool, "mail.housekeeping").await {
        Ok(lease) => lease,
        Err(e) => {
            tracing::warn!(target: "mail", log = "mail", event = "mail.lease_failed", error = %e);
            None
        }
    }
}

/// Raw mails that are still files go into the database (ADR 65).
async fn import_raw_files(pool: &SqlitePool, settings: &MailSettings, first: bool) {
    match super::raw::import_files(pool, &settings.mail_dir).await {
        Ok(r) => {
            if r.imported > 0 {
                tracing::info!(target: "mail", log = "mail", event = "raw_mail.files_imported", count = r.imported);
            }
            // Once per start is enough: they won't come back by themselves.
            if first && r.missing > 0 {
                tracing::warn!(target: "mail", log = "mail", event = "raw_mail.missing", count = r.missing,
                    mail_dir = %settings.mail_dir.display());
            }
        }
        Err(e) => tracing::warn!(target: "mail", log = "mail", event = "raw_mail.import_failed", error = %e),
    }
}

/// One round over all mailboxes due for a poll.
pub async fn poll_all(pool: &SqlitePool, settings: &MailSettings) {
    let ids: Vec<i64> = match sqlx::query_scalar("SELECT id FROM mailboxes WHERE enabled = 1 AND needs_reconnect = 0 AND imap_host <> ''")
        .fetch_all(pool)
        .await
    {
        Ok(ids) => ids,
        Err(e) => {
            tracing::error!("mail poller: {e}");
            return;
        }
    };
    // One task per mailbox: an error ends that mailbox's round (and is
    // on its row), a panic ends only its task.
    let rounds: Vec<(i64, tokio::task::JoinHandle<()>)> = ids
        .into_iter()
        .map(|id| {
            let (pool, settings) = (pool.clone(), settings.clone());
            let round = tokio::spawn(async move {
                // Keep going while the per-poll limit leaves mail waiting.
                for _ in 0..10 {
                    match fetch_mailbox(&pool, &settings, id).await {
                        Ok(r) if r.more => continue,
                        _ => break,
                    }
                }
            });
            (id, round)
        })
        .collect();
    for (id, round) in rounds {
        if let Err(e) = round.await {
            tracing::error!(target: "mail", log = "mail", event = "mailbox.fetch_panicked", mailbox_id = id, error = %e);
        }
    }
}
