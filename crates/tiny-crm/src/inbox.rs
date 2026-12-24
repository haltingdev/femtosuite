//! The triage inbox (plan mail-triage.md): new mail from a mailbox with
//! triage on waits here until someone decides whether it is a ticket and
//! what happens to its sender. Each decision stays on the row: it is the
//! labelled data plan decision-models.md is waiting for.
//!
//! Ingest writes the rows (`mail::ingest`); this module reads and decides.

use sqlx::SqlitePool;
use tiny_crm_api::*;

use crate::db::{self, EventSource, TicketField};
use crate::mail::outbox::Author;

/// How long a dismissed mail keeps its text (then only the decision,
/// subject and sender domain stay).
pub const RETENTION_DAYS: i64 = 90;

/// Why a decision could not be made.
#[derive(Debug)]
pub enum DecideError {
    /// Already decided (someone else was quicker), or not decidable.
    NotWaiting,
    Invalid(ValidationError),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for DecideError {
    fn from(e: sqlx::Error) -> Self {
        DecideError::Db(e)
    }
}

impl From<ValidationError> for DecideError {
    fn from(e: ValidationError) -> Self {
        DecideError::Invalid(e)
    }
}

const SELECT: &str = "SELECT i.*, mb.name AS mailbox_name,
        (SELECT COUNT(*) FROM inbox_mails f WHERE f.parent_id = i.id) AS follow_ups,
        (SELECT c.id FROM contacts c WHERE lower(trim(c.email)) = i.requester_email AND i.requester_email <> '' ORDER BY c.id LIMIT 1) AS known_contact_id,
        (SELECT c.name FROM contacts c WHERE lower(trim(c.email)) = i.requester_email AND i.requester_email <> '' ORDER BY c.id LIMIT 1) AS known_contact_name
     FROM inbox_mails i JOIN mailboxes mb ON mb.id = i.mailbox_id";

/// The mailboxes whose inbox the viewer may see and decide: the visible
/// ones (ADR 32, 37) with triage on, with mail still waiting, or with
/// blocked senders (their mail is dismissed whatever the setting).
pub async fn triage_mailboxes(pool: &SqlitePool, viewer: &db::Viewer) -> Result<Vec<Mailbox>, sqlx::Error> {
    let in_use: Vec<i64> = sqlx::query_scalar(
        "SELECT mailbox_id FROM inbox_mails WHERE status = 'waiting' UNION SELECT mailbox_id FROM inbox_blocked_senders",
    )
    .fetch_all(pool)
    .await?;
    Ok(db::list_visible_mailboxes(pool, viewer).await?.into_iter().filter(|m| m.triage != "off" || in_use.contains(&m.id)).collect())
}

fn id_list(ids: &[i64]) -> String {
    if ids.is_empty() {
        "NULL".to_string()
    } else {
        ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
    }
}

/// A conversation, if the viewer may see its mailbox; else
/// `RowNotFound` (a 404, like a ticket in a hidden mailbox).
pub async fn visible_thread(pool: &SqlitePool, viewer: &db::Viewer, id: i64) -> Result<InboxThread, sqlx::Error> {
    let thread = get_thread(pool, id).await?;
    let visible = db::list_visible_mailboxes(pool, viewer).await?;
    if !visible.iter().any(|m| m.id == thread.mail.mailbox_id) {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(thread)
}

/// First mails of conversations in these mailboxes: waiting ones oldest
/// first, decided ones newest first.
pub async fn list(pool: &SqlitePool, mailbox_ids: &[i64], status: &str, limit: i64) -> Result<Vec<InboxMail>, sqlx::Error> {
    let (order, time) = if status == "waiting" { ("ASC", "i.received_at") } else { ("DESC", "i.decided_at") };
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE i.parent_id IS NULL AND i.status = ? AND i.mailbox_id IN ({})
         ORDER BY {time} {order}, i.id {order} LIMIT ?",
        id_list(mailbox_ids)
    )))
    .bind(status)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// The list REST and MCP return: the viewer's triage mailboxes (or one
/// of them), newest decisions first for decided statuses.
pub async fn list_for(pool: &SqlitePool, viewer: &db::Viewer, params: &ListInboxParams) -> Result<Vec<InboxMail>, sqlx::Error> {
    let ids: Vec<i64> = triage_mailboxes(pool, viewer)
        .await?
        .into_iter()
        .map(|m| m.id)
        .filter(|id| params.mailbox_id.is_none_or(|want| want == *id))
        .collect();
    list(pool, &ids, params.status.as_deref().unwrap_or("waiting"), 500).await
}

/// Waiting conversations per mailbox (the nav count sums them).
pub async fn count_waiting(pool: &SqlitePool, mailbox_ids: &[i64]) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM inbox_mails WHERE parent_id IS NULL AND status = 'waiting' AND mailbox_id IN ({})",
        id_list(mailbox_ids)
    )))
    .fetch_one(pool)
    .await
}

/// A mail with its follow-ups; a follow-up's id gives its conversation.
pub async fn get_thread(pool: &SqlitePool, id: i64) -> Result<InboxThread, sqlx::Error> {
    let root: i64 = sqlx::query_scalar("SELECT COALESCE(parent_id, id) FROM inbox_mails WHERE id = ?").bind(id).fetch_one(pool).await?;
    let mail: InboxMail = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE i.id = ?"))).bind(root).fetch_one(pool).await?;
    let follow_ups = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE i.parent_id = ? ORDER BY i.received_at, i.id")))
        .bind(root)
        .fetch_all(pool)
        .await?;
    Ok(InboxThread { mail, follow_ups })
}

/// The contact the decision names: (action stored, contact id).
async fn resolve_contact(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    mail: &InboxMail,
    mailbox: &Mailbox,
    choice: &str,
    contact_id: Option<i64>,
    default_create: bool,
) -> Result<(&'static str, Option<i64>), DecideError> {
    let known = mail.known_contact_id;
    match choice {
        "link" => {
            let id = contact_id.ok_or_else(|| ValidationError::new("inbox-contact-required"))?;
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM contacts WHERE id = ?)").bind(id).fetch_one(&mut **tx).await?;
            if !exists {
                return Err(ValidationError::new("inbox-contact-required").into());
            }
            Ok(("linked", Some(id)))
        }
        "none" => Ok(("none", None)),
        // A sender who already is a contact is linked, never doubled.
        _ if known.is_some() && choice != "none" => Ok(("linked", known)),
        "create" => Ok(("created", Some(create_contact(tx, mail, mailbox).await?))),
        _ if default_create && mail.requester_email.contains('@') => Ok(("created", Some(create_contact(tx, mail, mailbox).await?))),
        _ => Ok(("none", None)),
    }
}

async fn create_contact(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>, mail: &InboxMail, mailbox: &Mailbox) -> Result<i64, sqlx::Error> {
    let name = if mail.requester_name.trim().is_empty() { mail.requester_email.clone() } else { mail.requester_name.clone() };
    let id = sqlx::query("INSERT INTO contacts (name, email, source, source_mailbox_id) VALUES (?, ?, 'email', ?)")
        .bind(&name)
        .bind(&mail.requester_email)
        .bind(mailbox.id)
        .execute(&mut **tx)
        .await?
        .last_insert_rowid();
    tracing::info!(target: "audit", log = "audit", event = "contact.created_from_inbox", contact_id = id, mailbox_id = mailbox.id);
    Ok(id)
}

async fn waiting_thread(pool: &SqlitePool, id: i64) -> Result<InboxThread, DecideError> {
    let thread = get_thread(pool, id).await?;
    if thread.mail.status != "waiting" {
        return Err(DecideError::NotWaiting);
    }
    Ok(thread)
}

fn all_ids(thread: &InboxThread) -> Vec<i64> {
    std::iter::once(thread.mail.id).chain(thread.follow_ups.iter().map(|f| f.id)).collect()
}

/// "This is a ticket": open one (or add to `decision.ticket_id`) with the
/// mail and its follow-ups as inbound messages. Returns the ticket id.
/// An existing ticket must be one the viewer can see.
pub async fn accept(
    pool: &SqlitePool,
    viewer: &db::Viewer,
    id: i64,
    decision: &AcceptInboxMail,
    author: &Author,
) -> Result<i64, DecideError> {
    decision.validate()?;
    visible_thread(pool, viewer, id).await?;
    if let Some(tid) = decision.ticket_id {
        if db::get_ticket(pool, viewer, tid).await.is_err() {
            return Err(ValidationError::new("inbox-ticket-invalid").into());
        }
    }
    let thread = waiting_thread(pool, id).await?;
    let mailbox = db::get_mailbox(pool, thread.mail.mailbox_id).await?;
    if decision.ticket_id.is_none() && !db::usable_category(pool, decision.category_id).await? {
        return Err(ValidationError::new("category-invalid").into());
    }
    let mail = &thread.mail;
    let mut tx = tiny_core::db::begin_write(pool).await?;
    // Re-check inside the transaction: two people may decide at once.
    let still: bool =
        sqlx::query_scalar("SELECT status = 'waiting' FROM inbox_mails WHERE id = ?").bind(mail.id).fetch_one(&mut *tx).await?;
    if !still {
        return Err(DecideError::NotWaiting);
    }
    let (contact_action, contact_id) =
        resolve_contact(&mut tx, mail, &mailbox, &decision.contact, decision.contact_id, mailbox.auto_create_contacts).await?;
    let priority = decision.priority.clone().unwrap_or_else(|| "normal".to_string());
    let (ticket_id, joined) = match decision.ticket_id {
        Some(tid) => {
            let status: Option<String> =
                sqlx::query_scalar("SELECT status FROM tickets WHERE id = ?").bind(tid).fetch_optional(&mut *tx).await?;
            let status = status.ok_or_else(|| ValidationError::new("inbox-ticket-invalid"))?;
            if status == "closed" {
                sqlx::query("UPDATE tickets SET status = 'open' WHERE id = ?").bind(tid).execute(&mut *tx).await?;
                db::record_ticket_event(&mut tx, tid, TicketField::Status, "closed", "open", author, EventSource::Triage).await?;
            }
            (tid, true)
        }
        None => {
            let tid = sqlx::query(
                "INSERT INTO tickets (contact_id, subject, mailbox_id, requester_email, requester_name, priority, category_id, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(contact_id)
            .bind(&mail.subject)
            .bind(mail.mailbox_id)
            .bind(&mail.requester_email)
            .bind(&mail.requester_name)
            .bind(&priority)
            .bind(decision.category_id)
            .bind(&mail.received_at)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
            // Who accepted it: the first line of the ticket's history.
            db::record_ticket_event(&mut tx, tid, TicketField::Status, "", "open", author, EventSource::Triage).await?;
            if priority != "normal" {
                db::record_ticket_event(&mut tx, tid, TicketField::Priority, "normal", &priority, author, EventSource::Triage).await?;
            }
            if let Some(c) = decision.category_id {
                db::record_ticket_event(&mut tx, tid, TicketField::Category, "", &c.to_string(), author, EventSource::Triage).await?;
            }
            (tid, false)
        }
    };
    for mail_id in all_ids(&thread) {
        sqlx::query(
            "INSERT INTO messages (ticket_id, direction, body, body_full, mailbox_id, message_id,
                 in_reply_to, mail_references, from_email, from_name, to_emails, cc_emails, subject,
                 attachments, raw_path, created_at)
             SELECT ?, 'inbound', body, body_full, mailbox_id, message_id, in_reply_to, mail_references,
                 from_email, from_name, to_emails, cc_emails, subject, attachments, raw_path, received_at
             FROM inbox_mails WHERE id = ?",
        )
        .bind(ticket_id)
        .bind(mail_id)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE inbox_mails SET status = 'accepted', ticket_id = ?, joined_existing = ?, contact_action = ?,
             contact_id = ?, category_id = ?, priority = ?, decided_by_user_id = ?, decided_by_label = ?,
             decided_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id IN ({})",
        id_list(&all_ids(&thread))
    )))
    .bind(ticket_id)
    .bind(joined)
    .bind(contact_action)
    .bind(contact_id)
    .bind(if joined { None } else { decision.category_id })
    .bind(if joined { String::new() } else { priority })
    .bind(author.user_id)
    .bind(&author.label)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "inbox.accepted", inbox_id = mail.id, ticket_id, joined_existing = joined,
        contact_action, by = %author.label);
    Ok(ticket_id)
}

/// "Not a ticket", with a reason. The sender becomes a contact only when
/// asked (a supplier's newsletter may still be a contact).
pub async fn dismiss(
    pool: &SqlitePool,
    viewer: &db::Viewer,
    id: i64,
    decision: &DismissInboxMail,
    author: &Author,
) -> Result<(), DecideError> {
    decision.validate()?;
    visible_thread(pool, viewer, id).await?;
    let thread = waiting_thread(pool, id).await?;
    if decision.block_sender && !thread.mail.requester_email.contains('@') {
        return Err(ValidationError::new("inbox-block-no-address").into());
    }
    let mailbox = db::get_mailbox(pool, thread.mail.mailbox_id).await?;
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let still: bool =
        sqlx::query_scalar("SELECT status = 'waiting' FROM inbox_mails WHERE id = ?").bind(thread.mail.id).fetch_one(&mut *tx).await?;
    if !still {
        return Err(DecideError::NotWaiting);
    }
    let choice = if decision.contact.is_empty() { "none" } else { decision.contact.as_str() };
    // "none" here means no new contact; a known sender stays unlinked too.
    let (contact_action, contact_id) = if choice == "none" {
        ("none", None)
    } else {
        resolve_contact(&mut tx, &thread.mail, &mailbox, choice, decision.contact_id, false).await?
    };
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE inbox_mails SET status = 'dismissed', dismiss_reason = ?, contact_action = ?, contact_id = ?,
             decided_by_user_id = ?, decided_by_label = ?, decided_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id IN ({})",
        id_list(&all_ids(&thread))
    )))
    .bind(&decision.reason)
    .bind(contact_action)
    .bind(contact_id)
    .bind(author.user_id)
    .bind(&author.label)
    .execute(&mut *tx)
    .await?;
    // Blocking someone twice keeps the first rule.
    let blocked = decision.block_sender
        && sqlx::query(
            "INSERT INTO inbox_blocked_senders (mailbox_id, email, reason, created_by_user_id, created_by_label)
             VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(mailbox.id)
        .bind(&thread.mail.requester_email)
        .bind(&decision.reason)
        .bind(author.user_id)
        .bind(&author.label)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            > 0;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "inbox.dismissed", inbox_id = thread.mail.id, reason = %decision.reason,
        contact_action, by = %author.label);
    if blocked {
        tracing::info!(target: "audit", log = "audit", event = "inbox.sender_blocked", inbox_id = thread.mail.id, mailbox_id = mailbox.id,
            by = %author.label);
    }
    Ok(())
}

/// Put a dismissed mail back into the inbox (until its text is stripped).
/// A contact created on dismissing stays, and so does a block on the
/// sender (removed with [`unblock`]).
pub async fn undo_dismiss(pool: &SqlitePool, viewer: &db::Viewer, id: i64, author: &Author) -> Result<(), DecideError> {
    let thread = visible_thread(pool, viewer, id).await?;
    if thread.mail.status != "dismissed" || thread.mail.stripped_at.is_some() {
        return Err(DecideError::NotWaiting);
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE inbox_mails SET status = 'waiting', dismiss_reason = '', contact_action = '', contact_id = NULL, by_rule = 0,
             decided_by_user_id = NULL, decided_by_label = '', decided_at = NULL
         WHERE id IN ({})",
        id_list(&all_ids(&thread))
    )))
    .execute(pool)
    .await?;
    tracing::info!(target: "audit", log = "audit", event = "inbox.dismiss_undone", inbox_id = thread.mail.id, by = %author.label);
    Ok(())
}

/// One decision for many mails, each made on its own: what someone else
/// decided meanwhile (or the viewer can't see) is skipped, the rest is
/// decided.
async fn each<F, Fut, T>(ids: &[i64], decide: F) -> Result<InboxBulkResult, DecideError>
where
    F: Fn(i64) -> Fut,
    Fut: std::future::Future<Output = Result<T, DecideError>>,
{
    let mut result = InboxBulkResult::default();
    for &id in ids {
        match decide(id).await {
            Ok(_) => result.decided.push(id),
            Err(DecideError::Db(e)) if !matches!(e, sqlx::Error::RowNotFound) => return Err(e.into()),
            Err(_) => result.skipped.push(id),
        }
    }
    Ok(result)
}

/// Open a ticket for each of these mails.
pub async fn accept_many(
    pool: &SqlitePool,
    viewer: &db::Viewer,
    input: &AcceptInboxMails,
    author: &Author,
) -> Result<InboxBulkResult, DecideError> {
    input.validate()?;
    if !db::usable_category(pool, input.category_id).await? {
        return Err(ValidationError::new("category-invalid").into());
    }
    let decision = AcceptInboxMail { category_id: input.category_id, priority: input.priority.clone(), ..Default::default() };
    each(&input.ids, |id| accept(pool, viewer, id, &decision, author)).await
}

/// Dismiss each of these mails, for the same reason.
pub async fn dismiss_many(
    pool: &SqlitePool,
    viewer: &db::Viewer,
    input: &DismissInboxMails,
    author: &Author,
) -> Result<InboxBulkResult, DecideError> {
    input.validate()?;
    let decision = input.each();
    each(&input.ids, |id| dismiss(pool, viewer, id, &decision, author)).await
}

// ---- Blocked senders ----

/// The reason to dismiss mail from `email` with, if it is blocked in
/// this mailbox (ingest).
pub async fn blocked_reason(pool: &SqlitePool, mailbox_id: i64, email: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT reason FROM inbox_blocked_senders WHERE mailbox_id = ? AND email = ?")
        .bind(mailbox_id)
        .bind(email)
        .fetch_optional(pool)
        .await
}

/// The blocked senders of the mailboxes the viewer may see, by address.
pub async fn list_blocked(pool: &SqlitePool, viewer: &db::Viewer) -> Result<Vec<BlockedSender>, sqlx::Error> {
    let visible: Vec<i64> = db::list_visible_mailboxes(pool, viewer).await?.iter().map(|m| m.id).collect();
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT b.*, mb.name AS mailbox_name FROM inbox_blocked_senders b JOIN mailboxes mb ON mb.id = b.mailbox_id
         WHERE b.mailbox_id IN ({}) ORDER BY b.email, mb.name",
        id_list(&visible)
    )))
    .fetch_all(pool)
    .await
}

/// Let a sender's mail through again. Mail dismissed meanwhile stays
/// dismissed. `RowNotFound` for a rule of a mailbox the viewer can't see.
pub async fn unblock(pool: &SqlitePool, viewer: &db::Viewer, id: i64, author: &Author) -> Result<(), sqlx::Error> {
    let rule = list_blocked(pool, viewer).await?.into_iter().find(|b| b.id == id).ok_or(sqlx::Error::RowNotFound)?;
    sqlx::query("DELETE FROM inbox_blocked_senders WHERE id = ?").bind(id).execute(pool).await?;
    tracing::info!(target: "audit", log = "audit", event = "inbox.sender_unblocked", rule_id = id, mailbox_id = rule.mailbox_id, by = %author.label);
    Ok(())
}

/// Strip dismissed mail older than [`RETENTION_DAYS`]: the text, the
/// raw `.eml` and the sender's address go; the decision, subject,
/// sender domain and Message-ID (so a re-fetch stays a duplicate) stay. Returns how many rows were stripped.
pub async fn strip_expired(pool: &SqlitePool, mail_dir: &std::path::Path) -> Result<u64, sqlx::Error> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, raw_path FROM inbox_mails
         WHERE status = 'dismissed' AND stripped_at IS NULL
           AND decided_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?)",
    )
    .bind(format!("-{RETENTION_DAYS} days"))
    .fetch_all(pool)
    .await?;
    for (id, raw_path) in &rows {
        if !raw_path.is_empty() {
            if let Err(e) = crate::mail::raw::remove(pool, mail_dir, raw_path).await {
                tracing::warn!(target: "mail", log = "mail", event = "inbox.strip_raw_failed", inbox_id = id, error = %e);
                continue;
            }
        }
        sqlx::query(
            "UPDATE inbox_mails SET body = '', body_full = '', raw_path = '', to_emails = '', cc_emails = '',
                 from_name = '', requester_name = '', in_reply_to = '', mail_references = '',
                 from_email = CASE WHEN instr(from_email, '@') > 0 THEN substr(from_email, instr(from_email, '@')) ELSE '' END,
                 requester_email = CASE WHEN instr(requester_email, '@') > 0 THEN substr(requester_email, instr(requester_email, '@')) ELSE '' END,
                 stripped_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?",
        )
        .bind(id)
        .execute(pool)
        .await?;
    }
    if !rows.is_empty() {
        tracing::info!(target: "mail", log = "mail", event = "inbox.stripped", count = rows.len());
    }
    Ok(rows.len() as u64)
}
