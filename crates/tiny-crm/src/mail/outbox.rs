//! Outbound replies (email-tickets step 4). A reply on a ticket that
//! came in through a mailbox is written to the outbox first
//! (`delivery_status = queued`); the worker sends it from that mailbox
//! with threading headers and records `sent` or, after retries with
//! backoff, `failed`. Nothing is lost while SMTP is briefly down.
//! The worker claims a mail (`claimed_until`) before it sends, so two
//! processes never send the same one; a claim left by a process that
//! died mid-send ends as `failed` for a person to look at, not as a
//! second mail.
//! Tickets without a mailbox keep the old behaviour: the message is a
//! note in the thread and nothing is sent.

use sqlx::SqlitePool;
use tiny_auth_client::Caller;
use tiny_crm_api::{CreateMessage, Mailbox, Message, TicketWithContact};
use tiny_mail_core::smtp::OutgoingMail;
use tiny_mail_core::thread::{new_message_id, reply_references, reply_subject};

use super::logins::{login_for, mark_needs_reconnect, LoginError};
use super::MailSettings;

/// Attempts before a mail is marked `failed`.
pub const MAX_ATTEMPTS: i64 = 5;
/// Seconds to wait before attempt n+1 (index = attempts so far − 1).
const BACKOFF_SECS: [i64; 4] = [60, 300, 900, 3600];
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
/// How long a claim holds. Far longer than a send can take (SMTP times
/// out after 30 s), so a claim that ran out means its process died.
const CLAIM_MINUTES: i64 = 15;
/// What a mail says whose send was cut off.
pub const INTERRUPTED: &str = "Sending was interrupted and may or may not have gone out. Check with the recipient before sending again.";
/// Two more reasons of our own; pages show all three translated.
pub const MAILBOX_DELETED: &str = "the mailbox was deleted";
pub const NO_SMTP_SERVER: &str = "no SMTP server set for this mailbox";

/// Who wrote a message, for the thread and the audit log.
#[derive(Debug, Clone, Default)]
pub struct Author {
    pub user_id: Option<i64>,
    pub label: String,
}

impl Author {
    pub fn from_caller(caller: Option<&Caller>) -> Self {
        match caller {
            Some(Caller::User(u)) => {
                Author { user_id: Some(u.id), label: if u.name.trim().is_empty() { u.email.clone() } else { u.name.clone() } }
            }
            Some(c) => Author { user_id: None, label: c.label() },
            None => Author::default(),
        }
    }

    pub fn named(label: &str) -> Self {
        Author { user_id: None, label: label.to_string() }
    }
}

/// Where a reply on this ticket goes: `None` means it stays a note
/// (no mailbox, or nobody to write to).
pub async fn reply_recipient(pool: &SqlitePool, ticket: &TicketWithContact) -> Result<Option<String>, sqlx::Error> {
    if ticket.mailbox_id.is_none() {
        return Ok(None);
    }
    let requester = ticket.requester_email.trim();
    if !requester.is_empty() {
        return Ok(Some(requester.to_string()));
    }
    let Some(contact_id) = ticket.contact_id else { return Ok(None) };
    let email: Option<String> = sqlx::query_scalar("SELECT email FROM contacts WHERE id = ?").bind(contact_id).fetch_optional(pool).await?;
    Ok(email.map(|e| e.trim().to_string()).filter(|e| e.contains('@')))
}

/// Add a message to a ticket's thread. Outbound messages on a mailbox
/// ticket are queued for sending; everything else is stored as is.
pub async fn post_message(
    pool: &SqlitePool,
    settings: &MailSettings,
    input: &CreateMessage,
    author: &Author,
) -> Result<Message, sqlx::Error> {
    // Callers check that the author may see the ticket first.
    let ticket = crate::db::get_ticket(pool, &crate::db::Viewer::All, input.ticket_id).await?;
    let to = if input.direction == "outbound" { reply_recipient(pool, &ticket).await? } else { None };
    let Some(to) = to else {
        let id = sqlx::query("INSERT INTO messages (ticket_id, direction, body, author_user_id, author_label) VALUES (?, ?, ?, ?, ?)")
            .bind(input.ticket_id)
            .bind(&input.direction)
            .bind(&input.body)
            .bind(author.user_id)
            .bind(&author.label)
            .execute(pool)
            .await?
            .last_insert_rowid();
        return get_message(pool, id).await;
    };

    let mailbox_id = ticket.mailbox_id.expect("reply_recipient checked it");
    let mailbox = crate::db::get_mailbox(pool, mailbox_id).await?;
    // Thread onto the newest mail in the ticket that has a Message-ID.
    let parent: Option<(String, String)> = sqlx::query_as(
        "SELECT message_id, mail_references FROM messages
         WHERE ticket_id = ? AND message_id IS NOT NULL AND message_id <> ''
         ORDER BY id DESC LIMIT 1",
    )
    .bind(ticket.id)
    .fetch_optional(pool)
    .await?;
    let (in_reply_to, references) = match &parent {
        Some((id, refs)) => {
            let refs: Vec<String> = refs.split_whitespace().map(str::to_string).collect();
            (Some(id.clone()), reply_references(&refs, Some(id)))
        }
        None => (None, Vec::new()),
    };
    let message_id = new_message_id(ticket.id, &mailbox.address);
    let subject = reply_subject(&ticket.subject, ticket.id);

    let id = sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO messages (ticket_id, direction, body, author_user_id, author_label,
             mailbox_id, message_id, in_reply_to, mail_references, from_email, from_name, to_emails, subject,
             delivery_status, next_attempt_at)
         VALUES (?, 'outbound', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'queued', {NOW})"
    )))
    .bind(ticket.id)
    .bind(&input.body)
    .bind(author.user_id)
    .bind(&author.label)
    .bind(mailbox.id)
    .bind(&message_id)
    .bind(&in_reply_to)
    .bind(references.join(" "))
    .bind(&mailbox.address)
    .bind(&mailbox.name)
    .bind(&to)
    .bind(&subject)
    .execute(pool)
    .await?
    .last_insert_rowid();
    tracing::info!(target: "audit", log = "audit", event = "message.queued", message_id = id, ticket_id = ticket.id,
        mailbox_id = mailbox.id, actor = %author.label);
    settings.outbox_wake.notify_one();
    get_message(pool, id).await
}

async fn get_message(pool: &SqlitePool, id: i64) -> Result<Message, sqlx::Error> {
    sqlx::query_as("SELECT * FROM messages WHERE id = ?").bind(id).fetch_one(pool).await
}

/// Put a failed mail back into the queue. Returns false when the
/// message isn't a failed outbound mail.
pub async fn retry(pool: &SqlitePool, settings: &MailSettings, message_id: i64, actor: &str) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE messages SET delivery_status = 'queued', attempts = 0, delivery_error = '', next_attempt_at = {NOW},
             claimed_until = NULL
         WHERE id = ? AND delivery_status = 'failed'"
    )))
    .bind(message_id)
    .execute(pool)
    .await?
    .rows_affected()
        > 0;
    if done {
        tracing::info!(target: "audit", log = "audit", event = "message.retried", message_id, actor);
        settings.outbox_wake.notify_one();
    }
    Ok(done)
}

#[derive(sqlx::FromRow)]
struct Queued {
    id: i64,
    ticket_id: i64,
    mailbox_id: i64,
    body: String,
    message_id: String,
    in_reply_to: Option<String>,
    mail_references: String,
    to_emails: String,
    subject: String,
    attempts: i64,
}

/// What one outbox round did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OutboxReport {
    pub sent: usize,
    pub retrying: usize,
    pub failed: usize,
    /// Held back because the mailbox needs a reconnect.
    pub held: usize,
}

/// Send every queued mail that is due.
pub async fn process_due(pool: &SqlitePool, settings: &MailSettings) -> Result<OutboxReport, sqlx::Error> {
    let mut report = OutboxReport::default();
    // Claims that ran out: the process sending them died. Whether the
    // mail went out is unknown, so it isn't sent again by itself.
    let interrupted: Vec<(i64, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE messages SET delivery_status = 'failed', delivery_error = ?, attempts = attempts + 1,
             next_attempt_at = NULL, claimed_until = NULL
         WHERE delivery_status = 'queued' AND claimed_until IS NOT NULL AND claimed_until <= {NOW}
         RETURNING id, ticket_id"
    )))
    .bind(INTERRUPTED)
    .fetch_all(pool)
    .await?;
    for (message_id, ticket_id) in interrupted {
        tracing::warn!(target: "audit", log = "audit", event = "message.send_failed", message_id, ticket_id, error = INTERRUPTED);
        report.failed += 1;
    }
    let due: Vec<Queued> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, ticket_id, mailbox_id, body, message_id, in_reply_to, mail_references, to_emails, subject, attempts
         FROM messages
         WHERE delivery_status = 'queued' AND mailbox_id IS NOT NULL AND claimed_until IS NULL
           AND (next_attempt_at IS NULL OR next_attempt_at <= {NOW})
         ORDER BY id LIMIT 100"
    )))
    .fetch_all(pool)
    .await?;
    for q in due {
        let mailbox = match crate::db::get_mailbox(pool, q.mailbox_id).await {
            Ok(m) => m,
            Err(sqlx::Error::RowNotFound) => {
                finish(pool, &q, Err(SendError::Permanent(MAILBOX_DELETED.into())), &mut report).await?;
                continue;
            }
            Err(e) => return Err(e),
        };
        if mailbox.needs_reconnect {
            // The queue waits until an admin fixes the login.
            report.held += 1;
            continue;
        }
        if !claim(pool, q.id).await? {
            // Another process took it since the list was read.
            continue;
        }
        let result = send_one(pool, settings, &mailbox, &q).await;
        finish(pool, &q, result, &mut report).await?;
    }
    Ok(report)
}

/// Take a queued mail for sending. Only one caller gets it; `finish`
/// lets go of it with the outcome.
async fn claim(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE messages SET claimed_until = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+{CLAIM_MINUTES} minutes')
         WHERE id = ? AND delivery_status = 'queued' AND claimed_until IS NULL"
    )))
    .bind(id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Why a mail did not go out.
#[derive(Debug)]
pub enum SendError {
    /// Login refused: the mailbox is paused until an admin reconnects it.
    Login(String),
    /// The server refused the mail for good (5xx, bad address): no retry.
    Permanent(String),
    Other(String),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Login(m) | Self::Permanent(m) | Self::Other(m) => f.write_str(m),
        }
    }
}

async fn send_one(pool: &SqlitePool, settings: &MailSettings, mailbox: &Mailbox, q: &Queued) -> Result<(), SendError> {
    let mail = OutgoingMail {
        from: String::new(),
        to: q.to_emails.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        cc: Vec::new(),
        subject: q.subject.clone(),
        body: q.body.clone(),
        message_id: Some(q.message_id.clone()),
        in_reply_to: q.in_reply_to.clone().filter(|s| !s.is_empty()),
        references: q.mail_references.split_whitespace().map(str::to_string).collect(),
        attachments: Vec::new(),
    };
    send_from(pool, settings, mailbox, mail).await
}

/// Send `mail` from `mailbox` now: its login, its address as sender
/// (`from` is set here), and a copy in its Sent folder when the mailbox
/// keeps one. A refused login pauses the mailbox (ADR 32). Used by the
/// ticket outbox and by other apps' mails (invoices, ADR 43).
pub async fn send_from(pool: &SqlitePool, settings: &MailSettings, mailbox: &Mailbox, mut mail: OutgoingMail) -> Result<(), SendError> {
    let login = match login_for(pool, settings, mailbox).await {
        Ok(l) => l,
        Err(e) if e.needs_admin() => {
            let msg = e.to_string();
            mark_needs_reconnect(pool, settings, mailbox.id, &msg).await;
            return Err(SendError::Login(msg));
        }
        Err(LoginError::Db(e)) => return Err(SendError::Other(e.to_string())),
        Err(e) => return Err(SendError::Other(e.to_string())),
    };
    if mailbox.smtp_host.trim().is_empty() {
        return Err(SendError::Other(NO_SMTP_SERVER.into()));
    }
    mail.from = if mailbox.name.trim().is_empty() {
        mailbox.address.clone()
    } else {
        format!("{} <{}>", mailbox.name.replace(['"', '<', '>'], ""), mailbox.address)
    };
    match settings.backend.send(&login.smtp, &mail).await {
        Ok(()) => {}
        Err(e) if e.is_auth() => {
            let msg = e.to_string();
            mark_needs_reconnect(pool, settings, mailbox.id, &msg).await;
            return Err(SendError::Login(msg));
        }
        Err(e @ (tiny_mail_core::MailError::Rejected(_) | tiny_mail_core::MailError::Invalid(_))) => {
            return Err(SendError::Permanent(e.to_string()))
        }
        Err(e) => return Err(SendError::Other(e.to_string())),
    }
    if mailbox.append_sent {
        // Best effort: the mail is out; a failed copy is only logged.
        if let Err(e) = append_sent(settings, &login.imap, &mailbox.sent_folder, &mail).await {
            tracing::warn!(mailbox_id = mailbox.id, error = %e, "copy to Sent failed");
        }
    }
    Ok(())
}

async fn append_sent(
    settings: &MailSettings,
    imap: &tiny_mail_core::ImapConfig,
    folder: &str,
    mail: &OutgoingMail,
) -> Result<(), tiny_mail_core::MailError> {
    let raw = mail.to_bytes()?;
    let mut session = settings.backend.open_imap(imap).await?;
    let r = session.append(folder, &raw).await;
    let _ = session.logout().await;
    r
}

async fn finish(pool: &SqlitePool, q: &Queued, result: Result<(), SendError>, report: &mut OutboxReport) -> Result<(), sqlx::Error> {
    match result {
        Ok(()) => {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE messages SET delivery_status = 'sent', delivery_error = '', attempts = attempts + 1,
                     sent_at = {NOW}, next_attempt_at = NULL, claimed_until = NULL WHERE id = ?"
            )))
            .bind(q.id)
            .execute(pool)
            .await?;
            tracing::info!(target: "audit", log = "audit", event = "message.sent", message_id = q.id, ticket_id = q.ticket_id,
                mailbox_id = q.mailbox_id);
            report.sent += 1;
        }
        Err(SendError::Login(error)) => {
            // Not the mail's fault: keep it queued, attempts unchanged.
            sqlx::query("UPDATE messages SET delivery_error = ?, claimed_until = NULL WHERE id = ?")
                .bind(&error)
                .bind(q.id)
                .execute(pool)
                .await?;
            report.held += 1;
        }
        Err(failure @ (SendError::Other(_) | SendError::Permanent(_))) => {
            let (error, permanent) = match failure {
                SendError::Permanent(e) => (e, true),
                SendError::Other(e) => (e, false),
                SendError::Login(_) => unreachable!(),
            };
            let attempts = q.attempts + 1;
            if permanent || attempts >= MAX_ATTEMPTS {
                sqlx::query(
                    "UPDATE messages SET delivery_status = 'failed', delivery_error = ?, attempts = ?, next_attempt_at = NULL,
                         claimed_until = NULL
                     WHERE id = ?",
                )
                .bind(&error)
                .bind(attempts)
                .bind(q.id)
                .execute(pool)
                .await?;
                tracing::warn!(target: "audit", log = "audit", event = "message.send_failed", message_id = q.id,
                    ticket_id = q.ticket_id, mailbox_id = q.mailbox_id, error = %error);
                report.failed += 1;
            } else {
                let wait = BACKOFF_SECS[(attempts as usize - 1).min(BACKOFF_SECS.len() - 1)];
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE messages SET delivery_error = ?, attempts = ?, claimed_until = NULL,
                         next_attempt_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+{wait} seconds')
                     WHERE id = ?"
                )))
                .bind(&error)
                .bind(attempts)
                .bind(q.id)
                .execute(pool)
                .await?;
                report.retrying += 1;
            }
        }
    }
    Ok(())
}

/// Run the outbox: on every queued reply (wake-up) and every 30 s for
/// retries that came due.
pub fn spawn_worker(pool: SqlitePool, settings: MailSettings) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            {
                // A shutdown waits a moment for a mail on its way
                // (tiny_core::serve); one that is cut is sent again.
                let _busy = tiny_core::serve::busy();
                if let Err(e) = process_due(&pool, &settings).await {
                    tracing::warn!(error = %e, "outbox round failed");
                }
            }
            tokio::select! {
                _ = settings.outbox_wake.notified() => {}
                _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
            }
        }
    })
}
