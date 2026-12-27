//! The triage inbox (plan mail-triage.md): which new mail waits, how
//! follow-ups join it, accepting and dismissing, undo, retention and
//! mailbox visibility; plus the REST endpoints and the web pages.

use std::path::PathBuf;

use serde_json::{json, Value};
use sqlx::SqlitePool;
use tiny_crm::db::Viewer;
use tiny_crm::inbox::{self, DecideError};
use tiny_crm::mail::outbox::Author;
use tiny_crm::mail::{ingest_mail, Ingested, MailSettings};
use tiny_crm_api::{AcceptInboxMail, AcceptInboxMails, DismissInboxMail, DismissInboxMails, Mailbox};

struct Env {
    pool: SqlitePool,
    settings: MailSettings,
    mailbox: Mailbox,
    dir: PathBuf,
}

async fn env(name: &str, triage: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("tiny-crm-triage-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    sqlx::query("INSERT INTO mailboxes (name, address, triage) VALUES ('Info', 'info@example.com', ?)")
        .bind(triage)
        .execute(&pool)
        .await
        .unwrap();
    let mailbox = tiny_crm::db::list_mailboxes(&pool).await.unwrap().remove(0);
    let settings = MailSettings::for_tests(dir.join("mail"));
    Env { pool, settings, mailbox, dir }
}

fn mail(from: &str, subject: &str, id: &str, in_reply_to: Option<&str>) -> Vec<u8> {
    let irt = in_reply_to.map(|i| format!("In-Reply-To: <{i}>\r\nReferences: <{i}>\r\n")).unwrap_or_default();
    format!(
        "From: {from}\r\nTo: info@example.com\r\nSubject: {subject}\r\nMessage-ID: <{id}>\r\n{irt}\
         Content-Type: text/plain; charset=utf-8\r\n\r\nHello, please help with {subject}.\r\n"
    )
    .into_bytes()
}

fn who() -> Author {
    Author::named("tester")
}

impl Env {
    async fn ingest(&self, raw: &[u8]) -> Ingested {
        ingest_mail(&self.pool, &self.settings, &self.mailbox, raw).await.unwrap()
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }

    async fn queued(&self, raw: &[u8]) -> i64 {
        match self.ingest(raw).await {
            Ingested::Queued { inbox_id, .. } => inbox_id,
            other => panic!("expected the mail to wait, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn triage_off_keeps_opening_tickets() {
    let e = env("off", "off").await;
    assert!(matches!(e.ingest(&mail("Ann <ann@example.org>", "Printer", "a1@x", None)).await, Ingested::Created { .. }));
    assert_eq!(e.count("SELECT COUNT(*) FROM inbox_mails").await, 0);
}

#[tokio::test]
async fn new_mail_waits_and_follow_ups_join_it() {
    let e = env("wait", "all").await;
    let id = e.queued(&mail("Ann Example <ann@example.org>", "Printer", "a1@x", None)).await;
    assert_eq!(e.count("SELECT COUNT(*) FROM tickets").await, 0);
    assert_eq!(e.count("SELECT COUNT(*) FROM contacts").await, 0, "no contact before a decision");
    // The raw mail is kept for the inbox item.
    let raw: String = sqlx::query_scalar("SELECT raw_path FROM inbox_mails WHERE id = ?").bind(id).fetch_one(&e.pool).await.unwrap();
    assert!(raw.ends_with(&format!("inbox-{id}.eml")), "{raw}");
    assert_eq!(e.count("SELECT COUNT(*) FROM raw_mails").await, 1);

    // Same mail again: a duplicate. A reply and another mail from Ann join.
    assert!(matches!(e.ingest(&mail("Ann <ann@example.org>", "Printer", "a1@x", None)).await, Ingested::QueuedDuplicate { .. }));
    assert!(matches!(
        e.ingest(&mail("Ann <ann@example.org>", "Re: Printer", "a2@x", Some("a1@x"))).await,
        Ingested::Queued { follow_up: true, .. }
    ));
    assert!(matches!(
        e.ingest(&mail("Ann <ann@example.org>", "Also the scanner", "a3@x", None)).await,
        Ingested::Queued { follow_up: true, .. }
    ));
    // Someone else starts their own item.
    e.queued(&mail("Bob <bob@example.org>", "Offer", "b1@x", None)).await;

    let waiting = inbox::list(&e.pool, &[e.mailbox.id], "waiting", 50).await.unwrap();
    assert_eq!(waiting.len(), 2);
    assert_eq!(waiting[0].id, id);
    assert_eq!(waiting[0].follow_ups, 2);
    assert_eq!(inbox::count_waiting(&e.pool, &[e.mailbox.id]).await.unwrap(), 2);
    let thread = inbox::get_thread(&e.pool, id).await.unwrap();
    assert_eq!(thread.follow_ups.len(), 2);
    assert_eq!(thread.mail.requester_email, "ann@example.org");
}

#[tokio::test]
async fn accepting_opens_a_ticket_with_every_mail_and_history() {
    let e = env("accept", "all").await;
    let id = e.queued(&mail("Ann Example <ann@example.org>", "Printer", "a1@x", None)).await;
    e.ingest(&mail("Ann <ann@example.org>", "Re: Printer", "a2@x", Some("a1@x"))).await;
    let cat = sqlx::query("INSERT INTO ticket_categories (name) VALUES ('Hardware')").execute(&e.pool).await.unwrap().last_insert_rowid();

    let decision =
        AcceptInboxMail { category_id: Some(cat), priority: Some("high".into()), contact: "create".into(), ..Default::default() };
    let ticket_id = inbox::accept(&e.pool, &Viewer::All, id, &decision, &who()).await.unwrap();
    let ticket = tiny_crm::db::get_ticket(&e.pool, &Viewer::All, ticket_id).await.unwrap();
    assert_eq!(ticket.subject, "Printer");
    assert_eq!(ticket.priority, "high");
    assert_eq!(ticket.category_id, Some(cat));
    assert_eq!(ticket.requester_email, "ann@example.org");
    let contact = tiny_crm::db::get_contact(&e.pool, ticket.contact_id.expect("contact created")).await.unwrap();
    assert_eq!((contact.name.as_str(), contact.email.as_str()), ("Ann Example", "ann@example.org"));
    let messages = tiny_crm::db::list_messages(&e.pool, ticket_id).await.unwrap();
    assert_eq!(messages.len(), 2, "the follow-up came along");

    let events = tiny_crm::db::list_ticket_events(&e.pool, ticket_id).await.unwrap();
    assert!(events.iter().all(|ev| ev.source == "triage" && ev.actor_label == "tester"));
    assert_eq!(events.iter().map(|ev| ev.field.as_str()).collect::<Vec<_>>(), ["status", "priority", "category"]);

    // The decision stays as training data, on every mail of the item.
    let rows: Vec<(String, String, Option<i64>)> =
        sqlx::query_as("SELECT status, contact_action, ticket_id FROM inbox_mails ORDER BY id").fetch_all(&e.pool).await.unwrap();
    assert!(rows.iter().all(|r| r == &("accepted".to_string(), "created".to_string(), Some(ticket_id))));

    // Deciding twice fails; a reply now threads to the ticket.
    assert!(matches!(inbox::accept(&e.pool, &Viewer::All, id, &decision, &who()).await, Err(DecideError::NotWaiting)));
    assert!(matches!(
        e.ingest(&mail("Ann <ann@example.org>", "Re: Printer", "a3@x", Some("a2@x"))).await,
        Ingested::Appended { ticket_id: t, .. } if t == ticket_id
    ));
}

#[tokio::test]
async fn accepting_into_an_existing_ticket_reopens_it_and_links_the_contact() {
    let e = env("join", "all").await;
    let contact = sqlx::query("INSERT INTO contacts (name, email) VALUES ('Ann', 'ann@example.org')")
        .execute(&e.pool)
        .await
        .unwrap()
        .last_insert_rowid();
    let ticket = sqlx::query("INSERT INTO tickets (subject, status, contact_id) VALUES ('Old', 'closed', ?)")
        .bind(contact)
        .execute(&e.pool)
        .await
        .unwrap()
        .last_insert_rowid();
    let id = e.queued(&mail("Ann <ann@example.org>", "Printer again", "a1@x", None)).await;
    assert_eq!(inbox::get_thread(&e.pool, id).await.unwrap().mail.known_contact_id, Some(contact));

    // A ticket that doesn't exist is a validation error, nothing changes.
    let bad = AcceptInboxMail { ticket_id: Some(999), ..Default::default() };
    assert!(matches!(inbox::accept(&e.pool, &Viewer::All, id, &bad, &who()).await, Err(DecideError::Invalid(_))));

    let join = AcceptInboxMail { ticket_id: Some(ticket), ..Default::default() };
    assert_eq!(inbox::accept(&e.pool, &Viewer::All, id, &join, &who()).await.unwrap(), ticket);
    let t = tiny_crm::db::get_ticket(&e.pool, &Viewer::All, ticket).await.unwrap();
    assert_eq!(t.status, "open");
    let m = inbox::get_thread(&e.pool, id).await.unwrap().mail;
    assert!(m.joined_existing);
    assert_eq!((m.contact_action.as_str(), m.contact_id), ("linked", Some(contact)), "a known sender is linked");
    assert_eq!(e.count("SELECT COUNT(*) FROM contacts").await, 1, "never doubled");
}

#[tokio::test]
async fn unknown_senders_mode_lets_contacts_through() {
    let e = env("unknown", "unknown_senders").await;
    sqlx::query("INSERT INTO contacts (name, email) VALUES ('Ann', 'Ann@Example.org')").execute(&e.pool).await.unwrap();
    assert!(matches!(e.ingest(&mail("Ann <ann@example.org>", "Printer", "a1@x", None)).await, Ingested::Created { .. }));
    e.queued(&mail("Promo <deals@shop.example>", "50% off", "p1@x", None)).await;
}

#[tokio::test]
async fn dismiss_undo_and_retention() {
    let e = env("dismiss", "all").await;
    let id = e.queued(&mail("Promo Team <deals@shop.example>", "50% off", "p1@x", None)).await;
    let bad = DismissInboxMail { reason: "boring".into(), ..Default::default() };
    assert!(matches!(inbox::dismiss(&e.pool, &Viewer::All, id, &bad, &who()).await, Err(DecideError::Invalid(_))));

    let marketing = DismissInboxMail { reason: "marketing".into(), ..Default::default() };
    inbox::dismiss(&e.pool, &Viewer::All, id, &marketing, &who()).await.unwrap();
    assert_eq!(inbox::count_waiting(&e.pool, &[e.mailbox.id]).await.unwrap(), 0);
    assert_eq!(e.count("SELECT COUNT(*) FROM contacts").await, 0);
    assert_eq!(e.count("SELECT COUNT(*) FROM tickets").await, 0);

    inbox::undo_dismiss(&e.pool, &Viewer::All, id, &who()).await.unwrap();
    let m = inbox::get_thread(&e.pool, id).await.unwrap().mail;
    assert_eq!((m.status.as_str(), m.dismiss_reason.as_str()), ("waiting", ""));

    // Dismissed again, with the sender kept as a contact this time.
    let keep = DismissInboxMail { reason: "newsletter".into(), contact: "create".into(), ..Default::default() };
    inbox::dismiss(&e.pool, &Viewer::All, id, &keep, &who()).await.unwrap();
    assert_eq!(e.count("SELECT COUNT(*) FROM contacts WHERE email = 'deals@shop.example'").await, 1);

    // Nothing is stripped before 90 days; afterwards text and address go.
    assert_eq!(inbox::strip_expired(&e.pool, &e.settings.mail_dir).await.unwrap(), 0);
    let raw: String = sqlx::query_scalar("SELECT raw_path FROM inbox_mails WHERE id = ?").bind(id).fetch_one(&e.pool).await.unwrap();
    // A file from before ADR 65 goes too.
    let file = e.settings.mail_dir.join(&raw);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "old copy").unwrap();
    sqlx::query("UPDATE inbox_mails SET decided_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-91 days')").execute(&e.pool).await.unwrap();
    assert_eq!(inbox::strip_expired(&e.pool, &e.settings.mail_dir).await.unwrap(), 1);
    let m = inbox::get_thread(&e.pool, id).await.unwrap().mail;
    assert!(m.stripped_at.is_some());
    assert_eq!(m.body, "");
    assert_eq!(m.requester_email, "@shop.example", "only the domain stays");
    assert_eq!((m.dismiss_reason.as_str(), m.subject.as_str()), ("newsletter", "50% off"));
    assert_eq!(e.count("SELECT COUNT(*) FROM raw_mails").await, 0, "raw mail deleted");
    assert!(!file.exists(), "old file deleted");
    assert!(matches!(inbox::undo_dismiss(&e.pool, &Viewer::All, id, &who()).await, Err(DecideError::NotWaiting)));
    // The same mail fetched again is still recognised.
    assert!(matches!(e.ingest(&mail("Promo <deals@shop.example>", "50% off", "p1@x", None)).await, Ingested::QueuedDuplicate { .. }));
}

#[tokio::test]
async fn hidden_mailboxes_hide_their_inbox() {
    let e = env("hidden", "all").await;
    sqlx::query("UPDATE mailboxes SET visibility = 'members'").execute(&e.pool).await.unwrap();
    let id = e.queued(&mail("Ann <ann@example.org>", "Salary", "s1@x", None)).await;
    let outsider = Viewer::User { id: Some(77), groups: vec![] };
    assert!(inbox::triage_mailboxes(&e.pool, &outsider).await.unwrap().is_empty());
    assert!(inbox::visible_thread(&e.pool, &outsider, id).await.is_err());
    let dismiss = DismissInboxMail { reason: "spam".into(), ..Default::default() };
    assert!(matches!(inbox::dismiss(&e.pool, &outsider, id, &dismiss, &who()).await, Err(DecideError::Db(sqlx::Error::RowNotFound))));
    sqlx::query("INSERT INTO mailbox_members (mailbox_id, user_id) VALUES (?, 77)").bind(e.mailbox.id).execute(&e.pool).await.unwrap();
    assert!(inbox::visible_thread(&e.pool, &outsider, id).await.is_ok());
}

// ---- Over HTTP ----

async fn serve(e: &Env) -> (String, reqwest::Client) {
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_mail(e.pool.clone(), MailSettings::for_tests(e.dir.join("mail"))).await.unwrap();
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    (format!("http://{addr}"), http)
}

fn form(pairs: &[(&str, &str)]) -> String {
    fn enc(s: &str) -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                b' ' => "+".to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect()
    }
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

#[tokio::test]
async fn rest_lists_and_decides() {
    let e = env("rest", "all").await;
    let ann = e.queued(&mail("Ann <ann@example.org>", "Printer", "a1@x", None)).await;
    let promo = e.queued(&mail("Promo <deals@shop.example>", "50% off", "p1@x", None)).await;
    let (url, http) = serve(&e).await;

    let list: Value = http.get(format!("{url}/api/v1/inbox")).send().await.unwrap().json().await.unwrap();
    assert_eq!(list.as_array().unwrap().len(), 2);
    let resp = http.get(format!("{url}/api/v1/inbox?status=nope")).send().await.unwrap();
    assert_eq!(resp.status().as_u16(), 400);

    let resp = http.post(format!("{url}/api/v1/inbox/{promo}/dismiss")).json(&json!({"reason": "spam"})).send().await.unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let resp = http.post(format!("{url}/api/v1/inbox/{promo}/dismiss")).json(&json!({"reason": "spam"})).send().await.unwrap();
    assert_eq!(resp.status().as_u16(), 409, "already decided");

    let resp = http.post(format!("{url}/api/v1/inbox/{ann}/accept")).json(&json!({"priority": "urgent"})).send().await.unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let thread: Value = resp.json().await.unwrap();
    assert_eq!(thread["mail"]["status"], "accepted");
    let ticket_id = thread["mail"]["ticket_id"].as_i64().unwrap();
    let ticket: Value = http.get(format!("{url}/api/v1/tickets/{ticket_id}")).send().await.unwrap().json().await.unwrap();
    assert_eq!(ticket["priority"], "urgent");

    let decided: Value = http.get(format!("{url}/api/v1/inbox?status=dismissed")).send().await.unwrap().json().await.unwrap();
    assert_eq!(decided[0]["dismiss_reason"], "spam");
}

#[tokio::test]
async fn web_pages_decide_without_javascript() {
    let e = env("web", "all").await;
    let ann = e.queued(&mail("Ann <ann@example.org>", "Printer", "a1@x", None)).await;
    let promo = e.queued(&mail("Promo <deals@shop.example>", "50% off", "p1@x", None)).await;
    let (url, http) = serve(&e).await;
    let get = |path: String| {
        let http = http.clone();
        async move {
            let r = http.get(path).header("accept-language", "en").send().await.unwrap();
            assert_eq!(r.status().as_u16(), 200);
            r.text().await.unwrap()
        }
    };

    let nav = get(format!("{url}/web/inbox/nav-item")).await;
    assert!(nav.contains("href=\"/inbox\"") && nav.contains(">2<"), "{nav}");
    let list = get(format!("{url}/inbox")).await;
    assert!(list.contains("Printer") && list.contains("50% off"));
    let detail = get(format!("{url}/inbox/{ann}")).await;
    assert!(detail.contains("Accept as ticket"));

    let post = |path: String, body: String| {
        let http = http.clone();
        async move {
            http.post(path)
                .header("content-type", "application/x-www-form-urlencoded")
                .header("accept-language", "en")
                .body(body)
                .send()
                .await
                .unwrap()
        }
    };
    let r = post(format!("{url}/web/inbox/{promo}/dismiss"), form(&[("reason", "marketing"), ("next", "/inbox")])).await;
    assert_eq!(r.status().as_u16(), 303);
    assert_eq!(r.headers()["location"], "/inbox");

    // Existing ticket chosen but no number: the page comes back with the error.
    let r = post(format!("{url}/web/inbox/{ann}/accept"), form(&[("target", "existing"), ("contact", "none")])).await;
    assert_eq!(r.status().as_u16(), 200);
    assert!(r.text().await.unwrap().contains("no ticket with this number"));

    let r = post(format!("{url}/web/inbox/{ann}/accept"), form(&[("target", "new"), ("priority", "normal"), ("contact", "create")])).await;
    assert_eq!(r.status().as_u16(), 303);
    let to = r.headers()["location"].to_str().unwrap().to_string();
    assert!(to.starts_with("/tickets/"), "{to}");
    let ticket = get(format!("{url}{to}")).await;
    assert!(ticket.contains("from the inbox"), "history marks the triage");

    let nav = get(format!("{url}/web/inbox/nav-item")).await;
    assert!(!nav.contains("tag"), "no count once nothing waits: {nav}");
    let decided = get(format!("{url}/inbox?view=decided")).await;
    assert!(decided.contains("Not a ticket: Marketing") && decided.contains("Undo"));
}

/// The same mail imported twice at once (two processes polling the
/// mailbox during a release swap) waits once.
#[tokio::test]
async fn the_same_mail_at_once_waits_once() {
    let e = env("twice", "all").await;
    let raw = mail("Ann <ann@example.org>", "Printer", "a1@x", None);
    let (a, b, c) = tokio::join!(e.ingest(&raw), e.ingest(&raw), e.ingest(&raw));
    let outcomes = [a, b, c];
    assert_eq!(outcomes.iter().filter(|o| matches!(o, Ingested::Queued { .. })).count(), 1, "{outcomes:?}");
    assert_eq!(outcomes.iter().filter(|o| matches!(o, Ingested::QueuedDuplicate { .. })).count(), 2, "{outcomes:?}");
    assert_eq!(e.count("SELECT COUNT(*) FROM inbox_mails").await, 1);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// Triage turned off while a mail waits: a reply to that mail joins it
/// instead of opening its own ticket. Mail that answers nothing opens a
/// ticket again, also from the same sender.
#[tokio::test]
async fn a_reply_joins_its_waiting_mail_after_triage_was_turned_off() {
    let mut e = env("turned-off", "all").await;
    let id = e.queued(&mail("Ann <ann@example.org>", "Printer", "a1@x", None)).await;
    sqlx::query("UPDATE mailboxes SET triage = 'off'").execute(&e.pool).await.unwrap();
    e.mailbox = tiny_crm::db::get_mailbox(&e.pool, e.mailbox.id).await.unwrap();
    assert_eq!(e.mailbox.triage, "off");

    let reply = e.ingest(&mail("Ann <ann@example.org>", "Re: Printer", "a2@x", Some("a1@x"))).await;
    assert!(matches!(reply, Ingested::Queued { follow_up: true, .. }), "{reply:?}");
    // A reply to the follow-up belongs to the same conversation.
    let reply = e.ingest(&mail("Ann <ann@example.org>", "Re: Printer", "a3@x", Some("a2@x"))).await;
    assert!(matches!(reply, Ingested::Queued { follow_up: true, .. }), "{reply:?}");
    assert_eq!(inbox::get_thread(&e.pool, id).await.unwrap().follow_ups.len(), 2);
    assert_eq!(e.count("SELECT COUNT(*) FROM tickets").await, 0);

    assert!(matches!(e.ingest(&mail("Ann <ann@example.org>", "Scanner", "a4@x", None)).await, Ingested::Created { .. }));

    // Once accepted, a reply goes to the ticket.
    let ticket = inbox::accept(&e.pool, &Viewer::All, id, &AcceptInboxMail::default(), &who()).await.unwrap();
    assert!(matches!(
        e.ingest(&mail("Ann <ann@example.org>", "Re: Printer", "a5@x", Some("a3@x"))).await,
        Ingested::Appended { ticket_id, .. } if ticket_id == ticket
    ));
}

fn block(reason: &str) -> DismissInboxMail {
    DismissInboxMail { reason: reason.into(), block_sender: true, ..Default::default() }
}

/// "Block sender": future mail is dismissed on arrival, whatever the
/// triage setting, until the rule is removed. Replies to tickets and
/// mail a person forwards still arrive.
#[tokio::test]
async fn a_blocked_senders_mail_is_dismissed_on_arrival() {
    let mut e = env("block", "all").await;
    let id = e.queued(&mail("Promo <deals@shop.example>", "50% off", "p1@x", None)).await;
    inbox::dismiss(&e.pool, &Viewer::All, id, &block("marketing"), &who()).await.unwrap();
    let rules = inbox::list_blocked(&e.pool, &Viewer::All).await.unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(
        (rules[0].email.as_str(), rules[0].reason.as_str(), rules[0].created_by_label.as_str()),
        ("deals@shop.example", "marketing", "tester")
    );

    let raw = mail("Promo <Deals@Shop.example>", "70% off", "p2@x", None);
    let Ingested::Blocked { inbox_id } = e.ingest(&raw).await else { panic!("not blocked") };
    let m = inbox::get_thread(&e.pool, inbox_id).await.unwrap().mail;
    assert_eq!((m.status.as_str(), m.dismiss_reason.as_str(), m.by_rule), ("dismissed", "marketing", true));
    assert!(m.decided_at.is_some(), "so it is stripped after 90 days too");
    assert!(matches!(e.ingest(&raw).await, Ingested::QueuedDuplicate { .. }));

    // Triage off: still blocked, and the inbox stays reachable.
    sqlx::query("UPDATE mailboxes SET triage = 'off'").execute(&e.pool).await.unwrap();
    e.mailbox = tiny_crm::db::get_mailbox(&e.pool, e.mailbox.id).await.unwrap();
    assert!(matches!(e.ingest(&mail("Promo <deals@shop.example>", "80% off", "p3@x", None)).await, Ingested::Blocked { .. }));
    assert_eq!(e.count("SELECT COUNT(*) FROM tickets").await, 0);
    assert_eq!(inbox::triage_mailboxes(&e.pool, &Viewer::All).await.unwrap().len(), 1);
    // Someone else's mail is not affected.
    assert!(matches!(e.ingest(&mail("Ann <ann@example.org>", "Printer", "a1@x", None)).await, Ingested::Created { .. }));

    // Put back by hand: it waits, as a normal mail, and can become a
    // ticket; replies to that ticket arrive although the sender is blocked.
    inbox::undo_dismiss(&e.pool, &Viewer::All, inbox_id, &who()).await.unwrap();
    assert!(!inbox::get_thread(&e.pool, inbox_id).await.unwrap().mail.by_rule);
    let ticket = inbox::accept(&e.pool, &Viewer::All, inbox_id, &AcceptInboxMail::default(), &who()).await.unwrap();
    assert!(matches!(
        e.ingest(&mail("Promo <deals@shop.example>", "Re: 70% off", "p4@x", Some("p2@x"))).await,
        Ingested::Appended { ticket_id, .. } if ticket_id == ticket
    ));

    // Blocking again keeps the one rule; removing it lets mail through.
    inbox::undo_dismiss(&e.pool, &Viewer::All, id, &who()).await.unwrap();
    inbox::dismiss(&e.pool, &Viewer::All, id, &block("spam"), &who()).await.unwrap();
    let rules = inbox::list_blocked(&e.pool, &Viewer::All).await.unwrap();
    assert_eq!((rules.len(), rules[0].reason.as_str()), (1, "marketing"));
    inbox::unblock(&e.pool, &Viewer::All, rules[0].id, &who()).await.unwrap();
    assert!(inbox::triage_mailboxes(&e.pool, &Viewer::All).await.unwrap().is_empty());
    assert!(matches!(e.ingest(&mail("Promo <deals@shop.example>", "90% off", "p5@x", None)).await, Ingested::Created { .. }));
}

/// A rule belongs to one mailbox: other mailboxes still get the mail.
#[tokio::test]
async fn blocking_counts_for_one_mailbox() {
    let mut e = env("block-one", "all").await;
    let id = e.queued(&mail("Promo <deals@shop.example>", "50% off", "p1@x", None)).await;
    inbox::dismiss(&e.pool, &Viewer::All, id, &block("spam"), &who()).await.unwrap();
    sqlx::query("INSERT INTO mailboxes (name, address, triage) VALUES ('Sales', 'sales@example.com', 'all')")
        .execute(&e.pool)
        .await
        .unwrap();
    e.mailbox = tiny_crm::db::list_mailboxes(&e.pool).await.unwrap().into_iter().find(|m| m.name == "Sales").unwrap();
    e.queued(&mail("Promo <deals@shop.example>", "50% off", "p2@x", None)).await;
}

#[tokio::test]
async fn bulk_decisions_skip_what_is_decided() {
    let e = env("bulk", "all").await;
    let mut ids = Vec::new();
    for n in 1..=4 {
        ids.push(e.queued(&mail(&format!("S{n} <s{n}@example.org>"), &format!("Mail {n}"), &format!("m{n}@x"), None)).await);
    }
    let spam = DismissInboxMail { reason: "spam".into(), ..Default::default() };
    inbox::dismiss(&e.pool, &Viewer::All, ids[0], &spam, &who()).await.unwrap();

    let two = DismissInboxMails { ids: vec![ids[0], ids[1], 9999], reason: "newsletter".into(), block_sender: true };
    let done = inbox::dismiss_many(&e.pool, &Viewer::All, &two, &who()).await.unwrap();
    assert_eq!((done.decided, done.skipped), (vec![ids[1]], vec![ids[0], 9999]));
    let blocked = inbox::list_blocked(&e.pool, &Viewer::All).await.unwrap();
    assert_eq!(blocked.iter().map(|b| b.email.as_str()).collect::<Vec<_>>(), ["s2@example.org"], "skipped mail blocks no one");
    assert_eq!(inbox::get_thread(&e.pool, ids[0]).await.unwrap().mail.dismiss_reason, "spam", "the first decision stays");

    let rest = AcceptInboxMails { ids: vec![ids[2], ids[3]], priority: Some("high".into()), ..Default::default() };
    let done = inbox::accept_many(&e.pool, &Viewer::All, &rest, &who()).await.unwrap();
    assert_eq!(done.decided.len(), 2);
    assert_eq!(e.count("SELECT COUNT(*) FROM tickets WHERE priority = 'high'").await, 2);

    let nothing = AcceptInboxMails::default();
    assert!(matches!(inbox::accept_many(&e.pool, &Viewer::All, &nothing, &who()).await, Err(DecideError::Invalid(_))));
    let bad = AcceptInboxMails { ids: vec![ids[2]], category_id: Some(77), ..Default::default() };
    assert!(matches!(inbox::accept_many(&e.pool, &Viewer::All, &bad, &who()).await, Err(DecideError::Invalid(_))));
}

/// Someone who can't see a mailbox sees none of its waiting mail, finds
/// none of it, decides none of it, and neither sees nor lifts its blocks.
#[tokio::test]
async fn hidden_mailboxes_hide_search_bulk_and_blocks() {
    let e = env("hidden-more", "all").await;
    sqlx::query("UPDATE mailboxes SET visibility = 'members'").execute(&e.pool).await.unwrap();
    let id = e.queued(&mail("Ann <ann@example.org>", "Salary", "s1@x", None)).await;
    let promo = e.queued(&mail("Promo <deals@shop.example>", "50% off", "p1@x", None)).await;
    inbox::dismiss(&e.pool, &Viewer::All, promo, &block("spam"), &who()).await.unwrap();
    let rule = inbox::list_blocked(&e.pool, &Viewer::All).await.unwrap()[0].id;
    let user = Viewer::User { id: Some(77), groups: vec![] };
    let find = |viewer: Viewer| {
        let pool = e.pool.clone();
        async move {
            let q = tiny_core::search::SearchParams { q: "salary".into(), ..Default::default() };
            tiny_crm::api::search_records(&pool, &viewer, &q).await.unwrap().hits
        }
    };

    assert!(find(user.clone()).await.is_empty());
    assert!(find(Viewer::User { id: None, groups: vec![] }).await.is_empty());
    assert!(inbox::list_blocked(&e.pool, &user).await.unwrap().is_empty());
    assert!(matches!(inbox::unblock(&e.pool, &user, rule, &who()).await, Err(sqlx::Error::RowNotFound)));
    let all = DismissInboxMails { ids: vec![id], reason: "spam".into(), block_sender: true };
    let done = inbox::dismiss_many(&e.pool, &user, &all, &who()).await.unwrap();
    assert_eq!((done.decided, done.skipped), (vec![], vec![id]));
    let accept = AcceptInboxMails { ids: vec![id], ..Default::default() };
    assert!(inbox::accept_many(&e.pool, &user, &accept, &who()).await.unwrap().decided.is_empty());
    assert_eq!(inbox::list_blocked(&e.pool, &Viewer::All).await.unwrap().len(), 1);
    assert_eq!(inbox::get_thread(&e.pool, id).await.unwrap().mail.status, "waiting");

    // The same person as a member of the mailbox.
    sqlx::query("INSERT INTO mailbox_members (mailbox_id, user_id) VALUES (?, 77)").bind(e.mailbox.id).execute(&e.pool).await.unwrap();
    let hits = find(user.clone()).await;
    assert_eq!((hits[0].kind.as_str(), hits[0].path.clone()), ("inbox", format!("/inbox/{id}")));
    inbox::unblock(&e.pool, &user, rule, &who()).await.unwrap();
}

/// Waiting mail is found by its text and sender, as its conversation;
/// decided mail is not (an accepted one is found as its ticket).
#[tokio::test]
async fn search_finds_waiting_mail() {
    let e = env("search", "all").await;
    let id = e.queued(&mail("Ann Example <ann@example.org>", "Printer", "a1@x", None)).await;
    e.ingest(&mail("Ann <ann@example.org>", "Toner", "a2@x", Some("a1@x"))).await;
    let find = |q: &str| {
        let (pool, q) = (e.pool.clone(), tiny_core::search::SearchParams { q: q.into(), ..Default::default() });
        async move {
            let r = tiny_crm::api::search_records(&pool, &Viewer::All, &q).await.unwrap();
            r.hits.into_iter().map(|h| (h.kind, h.id)).collect::<Vec<_>>()
        }
    };
    let waiting = vec![("inbox".to_string(), id)];
    assert_eq!(find("printer").await, waiting);
    assert_eq!(find("toner").await, waiting, "a follow-up shows as its conversation");
    assert_eq!(find("ann@example.org").await, waiting, "one hit for both mails");

    let spam = DismissInboxMail { reason: "spam".into(), ..Default::default() };
    inbox::dismiss(&e.pool, &Viewer::All, id, &spam, &who()).await.unwrap();
    assert!(find("printer").await.is_empty());
    inbox::undo_dismiss(&e.pool, &Viewer::All, id, &who()).await.unwrap();
    assert_eq!(find("toner").await, waiting);
    let ticket = inbox::accept(&e.pool, &Viewer::All, id, &AcceptInboxMail::default(), &who()).await.unwrap();
    assert_eq!(find("toner").await, vec![("ticket".to_string(), ticket)]);
}

#[tokio::test]
async fn blocking_and_bulk_over_http() {
    let e = env("http-more", "all").await;
    let ann = e.queued(&mail("Ann <ann@example.org>", "Printer", "a1@x", None)).await;
    let bob = e.queued(&mail("Bob <bob@example.org>", "Scanner", "b1@x", None)).await;
    let promo = e.queued(&mail("Promo <deals@shop.example>", "50% off", "p1@x", None)).await;
    let news = e.queued(&mail("News <news@shop.example>", "Weekly", "n1@x", None)).await;
    let (url, http) = serve(&e).await;
    let get = |path: &str| {
        let req = http.get(format!("{url}{path}")).header("accept-language", "en");
        async move { req.send().await.unwrap().text().await.unwrap() }
    };
    let post = |path: &str, fields: &[(&str, &str)]| {
        let req = http
            .post(format!("{url}{path}"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("accept-language", "en")
            .body(form(fields));
        async move {
            let r = req.send().await.unwrap();
            (r.status().as_u16(), r.headers().get("location").map(|l| l.to_str().unwrap().to_string()).unwrap_or_default())
        }
    };

    // The web: tick two, accept; block on the detail page's dismiss form.
    let list = get("/inbox").await;
    assert!(list.contains("form=\"inbox-bulk\"") && list.contains("Accept as tickets"));
    let (ann_id, bob_id) = (ann.to_string(), bob.to_string());
    let (s, to) = post("/web/inbox/bulk", &[("action", "accept"), ("ids", &ann_id), ("ids", &bob_id)]).await;
    assert_eq!((s, to.as_str()), (303, "/inbox?done=accepted&n=2&skipped=0"));
    assert!(get(&to).await.contains("2 tickets opened."));
    let (_, to) = post("/web/inbox/bulk", &[("action", "accept"), ("ids", &ann_id)]).await;
    assert!(get(&to).await.contains("1 was skipped"));
    let (_, to) = post("/web/inbox/bulk", &[("action", "dismiss"), ("reason", "spam")]).await;
    assert!(get(&to).await.contains("Select at least one mail first."));

    assert!(get(&format!("/inbox/{promo}")).await.contains("Block deals@shop.example"));
    post(&format!("/web/inbox/{promo}/dismiss"), &[("reason", "marketing"), ("block_sender", "1")]).await;
    assert!(get("/inbox?view=blocked").await.contains("deals@shop.example"));
    assert!(get(&format!("/inbox/{promo}")).await.contains("Blocked sender"));

    // REST: bulk dismiss with blocking, list and lift.
    let bulk = json!({"ids": [news], "reason": "newsletter", "block_sender": true});
    let r: Value = http.post(format!("{url}/api/v1/inbox/bulk/dismiss")).json(&bulk).send().await.unwrap().json().await.unwrap();
    assert_eq!(r, json!({"decided": [news], "skipped": []}));
    let r = http.post(format!("{url}/api/v1/inbox/bulk/accept")).json(&json!({"ids": []})).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400);
    let rules: Value = http.get(format!("{url}/api/v1/inbox/blocked-senders")).send().await.unwrap().json().await.unwrap();
    assert_eq!(rules.as_array().unwrap().len(), 2);
    let rule = &rules[1];
    assert_eq!((rule["email"].as_str(), rule["mailbox_name"].as_str()), (Some("news@shop.example"), Some("Info")));
    let one = format!("{url}/api/v1/inbox/blocked-senders/{}", rule["id"]);
    assert_eq!(http.delete(&one).send().await.unwrap().status().as_u16(), 204);
    assert_eq!(http.delete(&one).send().await.unwrap().status().as_u16(), 404);
    let (s, to) = post(&format!("/web/inbox/blocked/{}/delete", rules[0]["id"]), &[]).await;
    assert_eq!((s, to.as_str()), (303, "/inbox?view=blocked"));
    assert!(get(&to).await.contains("No sender is blocked."));
}

/// A ticket that came through the inbox: deleting it deletes the
/// original mail and the inbox's copy of the text. The decision stays,
/// and with it the Message-ID that keeps a re-fetch a duplicate.
#[tokio::test]
async fn deleting_an_accepted_ticket_deletes_its_mail_in_the_inbox_too() {
    let e = env("delete-accepted", "all").await;
    let first = e.queued(&mail("Ann <ann@customer.test>", "Printer", "a1@customer.test", None)).await;
    e.queued(&mail("Ann <ann@customer.test>", "Printer again", "a2@customer.test", Some("a1@customer.test"))).await;
    let other = e.queued(&mail("Bob <bob@customer.test>", "Scanner", "b1@customer.test", None)).await;
    let ticket = inbox::accept(&e.pool, &Viewer::All, first, &AcceptInboxMail::default(), &who()).await.unwrap();
    assert_eq!(e.count("SELECT COUNT(*) FROM raw_mails").await, 3);

    tiny_crm::db::delete_ticket(&e.pool, &e.settings.mail_dir, ticket).await.unwrap();
    assert_eq!(e.count("SELECT COUNT(*) FROM raw_mails").await, 1, "only the waiting mail's original is left");
    let rows: Vec<(String, String, String, String, bool)> = sqlx::query_as(
        "SELECT status, body || body_full || raw_path, from_email, message_id, stripped_at IS NOT NULL
         FROM inbox_mails WHERE id <> ? ORDER BY id",
    )
    .bind(other)
    .fetch_all(&e.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    for (status, text, from, message_id, stripped) in &rows {
        assert_eq!((status.as_str(), text.as_str(), from.as_str(), *stripped), ("accepted", "", "@customer.test", true));
        assert!(message_id.ends_with("@customer.test"));
    }
    assert!(matches!(
        e.ingest(&mail("Ann <ann@customer.test>", "Printer", "a1@customer.test", None)).await,
        Ingested::QueuedDuplicate { .. }
    ));

    // Deleting the mailbox takes its inbox along, originals included.
    tiny_crm::mail::mailboxes::delete(&e.pool, &e.settings.mail_dir, e.mailbox.id).await.unwrap();
    assert_eq!(e.count("SELECT COUNT(*) FROM inbox_mails").await, 0);
    assert_eq!(e.count("SELECT COUNT(*) FROM raw_mails").await, 0);
    let _ = std::fs::remove_dir_all(&e.dir);
}
