//! The inbound pipeline: one function, independent of where a mail
//! came from (IMAP poll, dev simulation, a webhook later).
//!
//! parse → (answer to an invitation) → drop noise → deduplicate → thread → (blocked sender) →
//! (triage inbox) → requester/contact → store message (+ raw .eml).
//!
//! With triage on for the mailbox (plan mail-triage.md), a new mail
//! that doesn't continue a ticket waits in `inbox_mails` instead, and no
//! contact is created until someone decides.

use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tiny_crm_api::Mailbox;
use tiny_mail_core::{thread, Addr, ParsedMail};

use super::{raw, MailSettings};

/// What happened to one mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ingested {
    /// A new ticket was opened.
    Created { ticket_id: i64, message_id: i64 },
    /// Added to an existing ticket (`reopened` if it was closed).
    Appended { ticket_id: i64, message_id: i64, reopened: bool },
    /// Already imported (same Message-ID in this mailbox).
    Duplicate { message_id: i64 },
    /// Waits in the triage inbox (`follow_up`: joined a waiting mail).
    Queued { inbox_id: i64, follow_up: bool },
    /// The sender is blocked in this mailbox: stored as dismissed.
    Blocked { inbox_id: i64 },
    /// Already waiting (or decided) in the triage inbox.
    QueuedDuplicate { inbox_id: i64 },
    /// Not a ticket message (auto-reply, bounce, loop, unparseable, or an
    /// answer to an invitation, which tiny-calendar took).
    Dropped { reason: &'static str },
}

/// Import one raw mail that arrived in `mailbox`.
pub async fn ingest_mail(pool: &SqlitePool, settings: &MailSettings, mailbox: &Mailbox, raw_mail: &[u8]) -> anyhow::Result<Ingested> {
    let Some(mail) = tiny_mail_core::parse(raw_mail) else {
        return Ok(dropped(mailbox, "unparseable", None, ""));
    };

    // 1a. An answer to an invitation is tiny-calendar's. Before the noise,
    // since programs answer with the marks of automatic mail.
    if super::calendar::take_reply(settings, mailbox, &mail).await {
        return Ok(dropped(mailbox, "calendar-reply", mail.from.as_ref(), &mail.subject));
    }

    // 2. Noise: never a ticket, never a contact.
    let own: Vec<String> = sqlx::query_scalar("SELECT lower(address) FROM mailboxes").fetch_all(pool).await?;
    if let Some(reason) = tiny_mail_core::classify(&mail, &own) {
        return Ok(dropped(mailbox, reason.as_str(), mail.from.as_ref(), &mail.subject));
    }
    let from = mail.from.clone().expect("classify drops mail without a sender");

    // 3. Deduplicate per mailbox on Message-ID (or a hash of the bytes).
    let key = dedup_key(&mail, raw_mail);
    if let Some(existing) = sqlx::query_scalar::<_, i64>("SELECT id FROM messages WHERE mailbox_id = ? AND message_id = ?")
        .bind(mailbox.id)
        .bind(&key)
        .fetch_optional(pool)
        .await?
    {
        return Ok(Ingested::Duplicate { message_id: existing });
    }
    if let Some(inbox_id) = sqlx::query_scalar::<_, i64>("SELECT id FROM inbox_mails WHERE mailbox_id = ? AND message_id = ?")
        .bind(mailbox.id)
        .bind(&key)
        .fetch_optional(pool)
        .await?
    {
        return Ok(Ingested::QueuedDuplicate { inbox_id });
    }
    // Imported before and deleted since (with its ticket or alone): a
    // mailbox read from the start again must not bring it back.
    if raw::was_deleted(pool, mailbox.id, &key).await? {
        return Ok(dropped(mailbox, "deleted", mail.from.as_ref(), &mail.subject));
    }

    // A team member's address in `From` counts only when the receiving
    // server vouches for it (see `sender`); else the mail is an outside
    // sender's.
    let staff = super::sender::is_staff_mail(settings, mailbox, &mail);

    // 5 (first half). A stack user forwarding by hand: the requester is
    // the forwarded message's sender.
    let requester: Addr = match &mail.forwarded_from {
        Some(orig) if staff => orig.clone(),
        _ => from.clone(),
    };

    // 4. Thread.
    let existing_ticket = find_thread(pool, mailbox.id, &mail, &requester, staff).await?;

    // 4a. A blocked sender's mail is dismissed on arrival, whatever the
    // triage setting. A mail someone forwards by hand is meant to arrive.
    if existing_ticket.is_none() && requester.email == from.email {
        if let Some(reason) = crate::inbox::blocked_reason(pool, mailbox.id, &from.email).await? {
            return queue(pool, mailbox, &mail, &key, &from, &requester, None, Some(&reason), raw_mail).await;
        }
    }

    // 4b. Triage inbox: a new conversation waits for a decision, and a
    // reply to a waiting mail joins it, also once triage was turned off.
    if existing_ticket.is_none() {
        let triage = mailbox.triage != "off";
        let parent = find_waiting(pool, mailbox.id, &mail, &requester, triage).await?;
        let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM contacts WHERE lower(trim(email)) = ?)")
            .bind(&requester.email)
            .fetch_one(pool)
            .await?;
        if parent.is_some() || mailbox.triage == "all" || (triage && !known) {
            return queue(pool, mailbox, &mail, &key, &from, &requester, parent, None, raw_mail).await;
        }
    }

    let mut tx = tiny_core::db::begin_write(pool).await?;
    let (ticket_id, created, reopened) = match existing_ticket {
        Some((ticket_id, status)) => {
            let reopened = status == "closed";
            if reopened {
                sqlx::query("UPDATE tickets SET status = 'open' WHERE id = ?").bind(ticket_id).execute(&mut *tx).await?;
                let author = crate::mail::outbox::Author::named(&requester.email);
                crate::db::record_ticket_event(
                    &mut tx,
                    ticket_id,
                    crate::db::TicketField::Status,
                    "closed",
                    "open",
                    &author,
                    crate::db::EventSource::Mail,
                )
                .await?;
            }
            (ticket_id, false, reopened)
        }
        None => {
            // 5. Requester → contact (matched case-insensitively; unknown
            // senders become contacts unless the mailbox says otherwise).
            let contact_id = match sqlx::query_scalar::<_, i64>("SELECT id FROM contacts WHERE lower(trim(email)) = ? ORDER BY id LIMIT 1")
                .bind(&requester.email)
                .fetch_optional(&mut *tx)
                .await?
            {
                Some(id) => Some(id),
                None if mailbox.auto_create_contacts => {
                    let name = requester.name.clone().unwrap_or_else(|| requester.email.clone());
                    let id = sqlx::query(
                        "INSERT INTO contacts (name, email, source, source_mailbox_id)
                         VALUES (?, ?, 'email', ?)",
                    )
                    .bind(&name)
                    .bind(&requester.email)
                    .bind(mailbox.id)
                    .execute(&mut *tx)
                    .await?
                    .last_insert_rowid();
                    tracing::info!(target: "audit", log = "audit", event = "contact.created_from_mail",
                        contact_id = id, mailbox_id = mailbox.id);
                    Some(id)
                }
                None => None,
            };
            let ticket_id = sqlx::query(
                "INSERT INTO tickets (contact_id, subject, mailbox_id, requester_email, requester_name)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(contact_id)
            .bind(&mail.subject)
            .bind(mailbox.id)
            .bind(&requester.email)
            .bind(requester.name.clone().unwrap_or_default())
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
            (ticket_id, true, false)
        }
    };

    // 6. Store the message: cleaned body, the full text, mail metadata.
    let join = |a: &[Addr]| a.iter().map(|x| x.email.as_str()).collect::<Vec<_>>().join(", ");
    let message_id = sqlx::query(
        "INSERT INTO messages (ticket_id, direction, body, body_full, mailbox_id, message_id,
             in_reply_to, mail_references, from_email, from_name, to_emails, cc_emails, subject,
             attachments)
         VALUES (?, 'inbound', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(ticket_id)
    .bind(thread::strip_quotes(&mail.text))
    .bind(&mail.text)
    .bind(mailbox.id)
    .bind(&key)
    .bind(mail.in_reply_to.first().cloned().unwrap_or_default())
    .bind(mail.references.join(" "))
    .bind(&from.email)
    .bind(from.name.clone().unwrap_or_default())
    .bind(join(&mail.to))
    .bind(join(&mail.cc))
    .bind(&mail.subject)
    .bind(mail.attachments as i64)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();

    // 7. The raw mail, in the same transaction.
    let path = raw::message_path(mailbox.id, current_year(), message_id);
    raw::store(&mut tx, &path, raw_mail).await?;
    sqlx::query("UPDATE messages SET raw_path = ? WHERE id = ?").bind(&path).bind(message_id).execute(&mut *tx).await?;
    super::usage::record(&mut tx, mailbox.id, raw_mail.len()).await?;
    tx.commit().await?;

    if created {
        tracing::info!(target: "audit", log = "audit", event = "ticket.created_from_mail",
            ticket_id, message_id, mailbox_id = mailbox.id);
        Ok(Ingested::Created { ticket_id, message_id })
    } else {
        tracing::info!(target: "audit", log = "audit", event = "ticket.mail_received",
            ticket_id, message_id, mailbox_id = mailbox.id, reopened);
        Ok(Ingested::Appended { ticket_id, message_id, reopened })
    }
}

/// Store a mail in the triage inbox: waiting (a follow-up when `parent`
/// is set), or dismissed right away with the reason in `blocked`.
#[allow(clippy::too_many_arguments, reason = "everything known about one mail")]
async fn queue(
    pool: &SqlitePool,
    mailbox: &Mailbox,
    mail: &ParsedMail,
    key: &str,
    from: &Addr,
    requester: &Addr,
    parent: Option<i64>,
    blocked: Option<&str>,
    raw_mail: &[u8],
) -> anyhow::Result<Ingested> {
    let join = |a: &[Addr]| a.iter().map(|x| x.email.as_str()).collect::<Vec<_>>().join(", ");
    let mut tx = tiny_core::db::begin_write(pool).await?;
    // One row per mail and mailbox, also when two processes import the
    // same mail at once: the insert itself checks, under the write lock.
    // (Not a unique index: rows stored before this could break it.)
    let inserted = sqlx::query(
        "INSERT INTO inbox_mails (mailbox_id, parent_id, message_id, in_reply_to, mail_references,
             from_email, from_name, requester_email, requester_name, to_emails, cc_emails,
             subject, body, body_full, attachments, status, dismiss_reason, contact_action, by_rule, decided_at)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
             CASE WHEN ?16 IS NULL THEN 'waiting' ELSE 'dismissed' END, COALESCE(?16, ''),
             CASE WHEN ?16 IS NULL THEN '' ELSE 'none' END, ?16 IS NOT NULL,
             CASE WHEN ?16 IS NULL THEN NULL ELSE strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END
         WHERE NOT EXISTS (SELECT 1 FROM inbox_mails WHERE mailbox_id = ?1 AND message_id = ?3)",
    )
    .bind(mailbox.id)
    .bind(parent)
    .bind(key)
    .bind(mail.in_reply_to.first().cloned().unwrap_or_default())
    .bind(mail.references.join(" "))
    .bind(&from.email)
    .bind(from.name.clone().unwrap_or_default())
    .bind(&requester.email)
    .bind(requester.name.clone().unwrap_or_default())
    .bind(join(&mail.to))
    .bind(join(&mail.cc))
    .bind(&mail.subject)
    .bind(thread::strip_quotes(&mail.text))
    .bind(&mail.text)
    .bind(mail.attachments as i64)
    .bind(blocked)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        drop(tx);
        let inbox_id: i64 = sqlx::query_scalar("SELECT id FROM inbox_mails WHERE mailbox_id = ? AND message_id = ? ORDER BY id LIMIT 1")
            .bind(mailbox.id)
            .bind(key)
            .fetch_one(pool)
            .await?;
        return Ok(Ingested::QueuedDuplicate { inbox_id });
    }
    let inbox_id = inserted.last_insert_rowid();
    let path = raw::inbox_path(mailbox.id, current_year(), inbox_id);
    raw::store(&mut tx, &path, raw_mail).await?;
    sqlx::query("UPDATE inbox_mails SET raw_path = ? WHERE id = ?").bind(&path).bind(inbox_id).execute(&mut *tx).await?;
    super::usage::record(&mut tx, mailbox.id, raw_mail.len()).await?;
    tx.commit().await?;
    if let Some(reason) = blocked {
        tracing::info!(target: "audit", log = "audit", event = "inbox.dismissed_by_rule", inbox_id, mailbox_id = mailbox.id, reason);
        return Ok(Ingested::Blocked { inbox_id });
    }
    tracing::info!(target: "audit", log = "audit", event = "inbox.mail_queued", inbox_id, mailbox_id = mailbox.id,
        follow_up = parent.is_some());
    Ok(Ingested::Queued { inbox_id, follow_up: parent.is_some() })
}

/// A waiting mail this one continues: by `In-Reply-To`/`References`, else
/// (with `by_sender`: triage is on) the same requester's waiting mail in
/// this mailbox. Returns the first mail of that conversation.
async fn find_waiting(
    pool: &SqlitePool,
    mailbox_id: i64,
    mail: &ParsedMail,
    requester: &Addr,
    by_sender: bool,
) -> anyhow::Result<Option<i64>> {
    let ids = thread_ids(mail);
    if !ids.is_empty() {
        let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT COALESCE(parent_id, id) FROM inbox_mails
             WHERE mailbox_id = ? AND status = 'waiting' AND message_id IN ({placeholders})
             ORDER BY id LIMIT 1"
        );
        let mut q = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql)).bind(mailbox_id);
        for id in &ids {
            q = q.bind(id.as_str());
        }
        if let Some(found) = q.fetch_optional(pool).await? {
            return Ok(Some(found));
        }
    }
    if !by_sender {
        return Ok(None);
    }
    Ok(sqlx::query_scalar(
        "SELECT id FROM inbox_mails
         WHERE mailbox_id = ? AND status = 'waiting' AND parent_id IS NULL AND requester_email = ?
         ORDER BY id LIMIT 1",
    )
    .bind(mailbox_id)
    .bind(&requester.email)
    .fetch_optional(pool)
    .await?)
}

fn dropped(mailbox: &Mailbox, reason: &'static str, from: Option<&Addr>, subject: &str) -> Ingested {
    tracing::info!(target: "mail", log = "mail", event = "mail.dropped", mailbox_id = mailbox.id, reason,
        from = from.map(|a| a.email.as_str()).unwrap_or(""), subject);
    Ingested::Dropped { reason }
}

/// Message-ID, or `sha256:<hex>` of the raw bytes for mail without one.
pub fn dedup_key(mail: &ParsedMail, raw_mail: &[u8]) -> String {
    match &mail.message_id {
        Some(id) => id.clone(),
        None => {
            let digest = Sha256::digest(raw_mail);
            let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            format!("sha256:{hex}")
        }
    }
}

/// At most this many Message-IDs of a mail are looked up for threading.
/// A mail can carry any number in `References`; each is a bound
/// parameter, and SQLite refuses a statement with too many.
pub const MAX_THREAD_IDS: usize = 100;

/// The Message-IDs a mail answers, the nearest first: `In-Reply-To`,
/// then `References` from the newest back, at most `MAX_THREAD_IDS`.
fn thread_ids(mail: &ParsedMail) -> Vec<&String> {
    mail.in_reply_to.iter().chain(mail.references.iter().rev()).take(MAX_THREAD_IDS).collect()
}

/// The ticket a mail belongs to: by `In-Reply-To`/`References` against
/// stored Message-IDs (ours included), else by a `[#id]` subject tag
/// when the sender is that ticket's requester. Returns (id, status).
///
/// A Message-ID names a conversation, it doesn't prove being part of
/// it. In the mailbox it went through, a reply from a new address is
/// everyday business (a colleague who was forwarded the mail). A ticket
/// of another mailbox, which other people may read, takes the mail only
/// from staff or from an address already in that conversation (ADR 68).
async fn find_thread(
    pool: &SqlitePool,
    mailbox_id: i64,
    mail: &ParsedMail,
    requester: &Addr,
    staff: bool,
) -> anyhow::Result<Option<(i64, String)>> {
    let ids = thread_ids(mail);
    if !ids.is_empty() {
        // Numbered: sqlx counts plain `?` apart from numbered ones.
        let placeholders = (4..).take(ids.len()).map(|n| format!("?{n}")).collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT t.id, t.status FROM messages m JOIN tickets t ON t.id = m.ticket_id
             LEFT JOIN contacts c ON c.id = t.contact_id
             WHERE (?1 IN (m.mailbox_id, t.mailbox_id) OR ?2
                    OR ?3 IN (lower(t.requester_email), lower(trim(c.email)))
                    OR EXISTS (SELECT 1 FROM messages p WHERE p.ticket_id = t.id
                               AND (lower(p.from_email) = ?3
                                    OR instr(', ' || lower(p.to_emails) || ', ' || lower(p.cc_emails) || ', ', ', ' || ?3 || ', '))))
               AND m.message_id IN ({placeholders})
             ORDER BY m.id DESC LIMIT 1"
        );
        let mut q =
            sqlx::query_as::<_, (i64, String)>(sqlx::AssertSqlSafe(sql)).bind(mailbox_id).bind(staff).bind(requester.email.to_lowercase());
        for id in &ids {
            q = q.bind(id.as_str());
        }
        if let Some(found) = q.fetch_optional(pool).await? {
            return Ok(Some(found));
        }
    }
    if let Some(tag) = thread::ticket_tag(&mail.subject) {
        // Only the ticket's own requester may continue it by tag, so
        // guessing tags can't open someone else's ticket.
        let found = sqlx::query_as::<_, (i64, String)>(
            "SELECT t.id, t.status FROM tickets t LEFT JOIN contacts c ON c.id = t.contact_id
             WHERE t.id = ?1
               AND (lower(t.requester_email) = ?2 OR lower(trim(c.email)) = ?2)",
        )
        .bind(tag)
        .bind(&requester.email)
        .fetch_optional(pool)
        .await?;
        return Ok(found);
    }
    Ok(None)
}

fn current_year() -> i16 {
    jiff::tz::TimeZone::UTC.to_datetime(jiff::Timestamp::now()).year()
}
