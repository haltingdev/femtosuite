//! Replies by email (email-tickets step 4) against the FakeBackend:
//! threading headers, notes on tickets without a mailbox, the outbox
//! with backoff, permanent failures, retry, a refused login that holds
//! the queue, and the copy to the Sent folder.

use std::path::PathBuf;
use std::sync::Arc;

use sqlx::SqlitePool;
use tiny_crm::mail::outbox::{post_message, process_due, retry, Author, MAX_ATTEMPTS};
use tiny_crm::mail::{ingest_mail, mailboxes, Ingested, MailSettings};
use tiny_crm_api::{CreateMessage, Mailbox, MailboxInput, Message};
use tiny_mail_core::{FakeBackend, MailError};

struct Env {
    pool: SqlitePool,
    settings: MailSettings,
    fake: FakeBackend,
    mailbox: Mailbox,
    dir: PathBuf,
}

async fn env(name: &str, append_sent: bool) -> Env {
    let dir = std::env::temp_dir().join(format!("tiny-crm-outbox-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    let fake = FakeBackend::new();
    fake.add_account("support", "pw");
    let settings = MailSettings::for_tests(dir.join("mail")).with_backend(Arc::new(fake.clone()));
    let input = MailboxInput {
        name: "Support".into(),
        address: "support@example.com".into(),
        enabled: true,
        auto_create_contacts: true,
        auth_kind: "password".into(),
        imap_host: "localhost".into(),
        imap_tls: "none".into(),
        imap_user: "support".into(),
        imap_password: Some("pw".into()),
        imap_folder: "INBOX".into(),
        after_import: "track".into(),
        move_folder: "Tickets/Imported".into(),
        append_sent,
        sent_folder: "Sent".into(),
        smtp_host: "localhost".into(),
        smtp_tls: "none".into(),
        ..Default::default()
    };
    input.validate().unwrap();
    let mailbox = mailboxes::create(&pool, settings.secret_key.as_ref(), &input).await.unwrap();
    Env { pool, settings, fake, mailbox, dir }
}

const QUESTION: &str = "From: Ada Customer <ada@customer.test>\r\nTo: support@example.com\r\n\
    Subject: Printer on fire\r\nMessage-ID: <q1@customer.test>\r\nDate: Tue, 1 Dec 2026 10:00:00 +0000\r\n\r\nHelp!\r\n";

impl Env {
    async fn incoming_ticket(&self) -> i64 {
        match ingest_mail(&self.pool, &self.settings, &self.mailbox, QUESTION.as_bytes()).await.unwrap() {
            Ingested::Created { ticket_id, .. } => ticket_id,
            other => panic!("{other:?}"),
        }
    }

    async fn reply(&self, ticket_id: i64, body: &str) -> Message {
        let input = CreateMessage { ticket_id, direction: "outbound".into(), body: body.into() };
        post_message(&self.pool, &self.settings, &input, &Author::named("agent@example.com")).await.unwrap()
    }

    async fn message(&self, id: i64) -> Message {
        sqlx::query_as("SELECT * FROM messages WHERE id = ?").bind(id).fetch_one(&self.pool).await.unwrap()
    }

    /// Make every queued mail due now (skip the backoff wait).
    async fn make_due(&self) {
        sqlx::query("UPDATE messages SET next_attempt_at = '2000-01-01T00:00:00.000Z' WHERE delivery_status = 'queued'")
            .execute(&self.pool)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn reply_goes_out_threaded_and_the_answer_comes_back_in() {
    let e = env("threaded", false).await;
    let ticket_id = e.incoming_ticket().await;

    let queued = e.reply(ticket_id, "We're on it.").await;
    assert_eq!(queued.delivery_status, "queued");
    assert_eq!(queued.author_label, "agent@example.com");
    assert!(e.fake.sent().is_empty(), "queued first, sent by the worker");

    let r = process_due(&e.pool, &e.settings).await.unwrap();
    assert_eq!(r.sent, 1);
    let sent = e.fake.sent();
    assert_eq!(sent.len(), 1);
    let (_, mail) = &sent[0];
    assert_eq!(mail.from, "Support <support@example.com>");
    assert_eq!(mail.to, vec!["ada@customer.test".to_string()]);
    assert_eq!(mail.subject, format!("Re: Printer on fire [#{ticket_id}]"));
    assert_eq!(mail.in_reply_to.as_deref(), Some("q1@customer.test"));
    assert_eq!(mail.references, vec!["q1@customer.test".to_string()]);
    assert_eq!(mail.body, "We're on it.");
    let our_id = mail.message_id.clone().unwrap();
    assert!(our_id.starts_with(&format!("tiny.{ticket_id}.")) && our_id.ends_with("@example.com"), "{our_id}");

    let m = e.message(queued.id).await;
    assert_eq!(m.delivery_status, "sent");
    assert!(m.sent_at.is_some());
    assert_eq!(m.message_id.as_deref(), Some(our_id.as_str()));
    assert!(process_due(&e.pool, &e.settings).await.unwrap() == Default::default(), "sent only once");

    // The customer answers our mail (a client that drops the subject tag):
    // it threads by In-Reply-To into the same ticket.
    let answer = format!(
        "From: ada@customer.test\r\nTo: support@example.com\r\nSubject: Re: Printer on fire\r\n\
         Message-ID: <a2@customer.test>\r\nIn-Reply-To: <{our_id}>\r\nReferences: <q1@customer.test> <{our_id}>\r\n\r\nThanks!\r\n"
    );
    match ingest_mail(&e.pool, &e.settings, &e.mailbox, answer.as_bytes()).await.unwrap() {
        Ingested::Appended { ticket_id: t, .. } => assert_eq!(t, ticket_id),
        other => panic!("{other:?}"),
    }

    // A second reply references the whole thread.
    e.reply(ticket_id, "Fixed.").await;
    process_due(&e.pool, &e.settings).await.unwrap();
    let (_, second) = e.fake.sent().pop().unwrap();
    assert_eq!(second.in_reply_to.as_deref(), Some("a2@customer.test"));
    assert_eq!(second.references, vec!["q1@customer.test".to_string(), our_id, "a2@customer.test".to_string()]);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn tickets_without_a_mailbox_keep_notes() {
    let e = env("notes", false).await;
    sqlx::query("INSERT INTO contacts (name, email) VALUES ('Bob', 'bob@example.com')").execute(&e.pool).await.unwrap();
    let ticket_id = sqlx::query("INSERT INTO tickets (contact_id, subject) VALUES (1, 'Phone call')")
        .execute(&e.pool)
        .await
        .unwrap()
        .last_insert_rowid();
    let m = e.reply(ticket_id, "Called back.").await;
    assert_eq!(m.delivery_status, "none");
    assert_eq!(m.author_label, "agent@example.com");
    process_due(&e.pool, &e.settings).await.unwrap();
    assert!(e.fake.sent().is_empty());

    // The page says which one will happen.
    let auth = tiny_auth_client::AuthClient::disabled();
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), e.settings.clone(), auth).await.unwrap();
    let c = reqwest::Client::new();
    let note_page = c.get(format!("http://{addr}/tickets/{ticket_id}")).send().await.unwrap().text().await.unwrap();
    assert!(note_page.contains("no email is sent"), "{note_page}");
    // On a phone a button at the top leads to the field below the messages.
    assert!(note_page.contains("href=\"#reply\">Write a note") && note_page.contains("id=\"reply\""), "{note_page}");
    let mail_ticket = e.incoming_ticket().await;
    let mail_page = c.get(format!("http://{addr}/tickets/{mail_ticket}")).send().await.unwrap().text().await.unwrap();
    assert!(mail_page.contains("Sends an email to ada@customer.test from Support"));
    assert!(mail_page.contains("href=\"#reply\">Reply"));

    // The web reply form queues; the author is the caller ("dev" here).
    let res = c
        .post(format!("http://{addr}/web/tickets/{mail_ticket}/messages"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("direction=outbound&body=Hello+from+the+web")
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success() || res.status().is_redirection());
    let (status, label): (String, String) =
        sqlx::query_as("SELECT delivery_status, author_label FROM messages WHERE body = 'Hello from the web'")
            .fetch_one(&e.pool)
            .await
            .unwrap();
    assert_eq!((status.as_str(), label.as_str()), ("queued", "dev"));

    // REST outbound messages queue too.
    let res = c
        .post(format!("http://{addr}/api/v1/tickets/{mail_ticket}/messages"))
        .json(&serde_json::json!({"ticket_id": mail_ticket, "direction": "outbound", "body": "Via API"}))
        .send()
        .await
        .unwrap();
    let m: Message = res.json().await.unwrap();
    assert_eq!(m.delivery_status, "queued");
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn outbox_backs_off_then_fails_and_retry_requeues() {
    let e = env("backoff", false).await;
    let ticket_id = e.incoming_ticket().await;
    let m = e.reply(ticket_id, "Try me.").await;
    e.fake.fail_next_sends((0..MAX_ATTEMPTS).map(|_| MailError::Connect("connection refused".into())).collect());

    let r = process_due(&e.pool, &e.settings).await.unwrap();
    assert_eq!(r.retrying, 1);
    let after_first = e.message(m.id).await;
    assert_eq!((after_first.delivery_status.as_str(), after_first.attempts), ("queued", 1));
    assert!(after_first.delivery_error.contains("connection refused"));
    // Not due again right away (backoff).
    assert_eq!(process_due(&e.pool, &e.settings).await.unwrap(), Default::default());

    for _ in 1..MAX_ATTEMPTS {
        e.make_due().await;
        process_due(&e.pool, &e.settings).await.unwrap();
    }
    let failed = e.message(m.id).await;
    assert_eq!((failed.delivery_status.as_str(), failed.attempts), ("failed", MAX_ATTEMPTS));
    assert!(e.fake.sent().is_empty());

    // Retry from the thread: back in the queue, and out it goes.
    let auth = tiny_auth_client::AuthClient::disabled();
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), e.settings.clone(), auth).await.unwrap();
    let page = reqwest::get(format!("http://{addr}/tickets/{ticket_id}")).await.unwrap().text().await.unwrap();
    assert!(page.contains(&format!("/web/messages/{}/retry", m.id)));
    let res = reqwest::Client::new().post(format!("http://{addr}/web/messages/{}/retry", m.id)).send().await.unwrap();
    assert!(res.status().is_success() || res.status().is_redirection());
    assert_eq!(e.message(m.id).await.delivery_status, "queued");
    assert!(!retry(&e.pool, &e.settings, m.id, "test").await.unwrap(), "only failed mails can be retried");
    process_due(&e.pool, &e.settings).await.unwrap();
    assert_eq!(e.message(m.id).await.delivery_status, "sent");
    assert_eq!(e.fake.sent().len(), 1);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn permanent_rejection_fails_at_once() {
    let e = env("rejected", false).await;
    let ticket_id = e.incoming_ticket().await;
    let m = e.reply(ticket_id, "Hi").await;
    e.fake.fail_next_sends(vec![MailError::Rejected("550 mailbox unavailable".into())]);
    let r = process_due(&e.pool, &e.settings).await.unwrap();
    assert_eq!(r.failed, 1);
    let m = e.message(m.id).await;
    assert_eq!((m.delivery_status.as_str(), m.attempts), ("failed", 1));
    assert!(m.delivery_error.contains("550"));
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn refused_login_holds_the_queue_without_using_attempts() {
    let e = env("held", false).await;
    let ticket_id = e.incoming_ticket().await;
    let m = e.reply(ticket_id, "Hi").await;
    e.fake.fail_next_sends(vec![MailError::Auth("535 authentication failed".into())]);
    let r = process_due(&e.pool, &e.settings).await.unwrap();
    assert_eq!(r.held, 1);
    let held = e.message(m.id).await;
    assert_eq!((held.delivery_status.as_str(), held.attempts), ("queued", 0));
    assert!(tiny_crm::db::get_mailbox(&e.pool, e.mailbox.id).await.unwrap().needs_reconnect);

    // Paused: no further send attempts until an admin fixes the login.
    assert_eq!(process_due(&e.pool, &e.settings).await.unwrap().held, 1);
    assert!(e.fake.sent().is_empty());
    let mut input = mailboxes::input_from(&e.mailbox);
    input.imap_password = Some("pw".into());
    mailboxes::update(&e.pool, e.settings.secret_key.as_ref(), e.mailbox.id, &input).await.unwrap();
    assert_eq!(process_due(&e.pool, &e.settings).await.unwrap().sent, 1);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn sent_replies_are_copied_to_the_sent_folder() {
    let e = env("append", true).await;
    let ticket_id = e.incoming_ticket().await;
    e.reply(ticket_id, "Copied.").await;
    process_due(&e.pool, &e.settings).await.unwrap();
    let copies = e.fake.folder_raw("support", "Sent");
    assert_eq!(copies.len(), 1);
    let raw = String::from_utf8_lossy(&copies[0]);
    assert!(raw.contains(&format!("Re: Printer on fire [#{ticket_id}]")), "{raw}");
    assert!(raw.contains("In-Reply-To: <q1@customer.test>"), "{raw}");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// Two workers at once (two processes during a release swap) send each
/// queued mail once: a worker claims a mail before it sends.
#[tokio::test]
async fn two_workers_send_each_mail_once() {
    let e = env("claim", false).await;
    let ticket_id = e.incoming_ticket().await;
    for n in 0..5 {
        e.reply(ticket_id, &format!("Reply {n}")).await;
    }
    let (a, b, c) = tokio::join!(process_due(&e.pool, &e.settings), process_due(&e.pool, &e.settings), process_due(&e.pool, &e.settings));
    let sent = a.unwrap().sent + b.unwrap().sent + c.unwrap().sent;
    let mut bodies: Vec<String> = e.fake.sent().into_iter().map(|(_, m)| m.body).collect();
    bodies.sort();
    assert_eq!(bodies, ["Reply 0", "Reply 1", "Reply 2", "Reply 3", "Reply 4"], "every reply went out once");
    assert_eq!(sent, 5);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE claimed_until IS NOT NULL").fetch_one(&e.pool).await.unwrap();
    assert_eq!(left, 0, "claims are let go with the outcome");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A mail whose worker died mid-send isn't sent again by itself: whether
/// it went out is unknown. It ends as failed, and a person retries.
#[tokio::test]
async fn an_interrupted_send_is_not_repeated() {
    let e = env("interrupted", false).await;
    let ticket_id = e.incoming_ticket().await;
    let m = e.reply(ticket_id, "Half sent?").await;

    // Another process holds the mail right now: hands off.
    sqlx::query("UPDATE messages SET claimed_until = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+10 minutes') WHERE id = ?")
        .bind(m.id)
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(process_due(&e.pool, &e.settings).await.unwrap(), Default::default());
    assert_eq!(e.message(m.id).await.delivery_status, "queued");
    assert!(e.fake.sent().is_empty());

    // Its claim ran out: that process died.
    sqlx::query("UPDATE messages SET claimed_until = '2000-01-01T00:00:00.000Z' WHERE id = ?").bind(m.id).execute(&e.pool).await.unwrap();
    let r = process_due(&e.pool, &e.settings).await.unwrap();
    assert_eq!((r.sent, r.failed), (0, 1));
    assert!(e.fake.sent().is_empty(), "not sent a second time");
    let failed = e.message(m.id).await;
    assert_eq!(failed.delivery_status, "failed");
    assert_eq!(failed.delivery_error, tiny_crm::mail::outbox::INTERRUPTED);

    // The person decides: retry sends it.
    assert!(retry(&e.pool, &e.settings, m.id, "agent").await.unwrap());
    assert_eq!(process_due(&e.pool, &e.settings).await.unwrap().sent, 1);
    assert_eq!(e.fake.sent().len(), 1);
    let _ = std::fs::remove_dir_all(&e.dir);
}
