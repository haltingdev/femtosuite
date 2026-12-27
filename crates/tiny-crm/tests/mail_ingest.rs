//! The inbound pipeline (`ingest_mail`) against real `.eml` fixtures:
//! new tickets, threading, idempotent re-import, noise, contacts,
//! forwards and raw-mail storage. No mail server involved.

use std::path::PathBuf;

use sqlx::SqlitePool;
use tiny_crm::mail::{ingest_mail, Ingested, MailSettings};
use tiny_crm_api::Mailbox;

struct Env {
    pool: SqlitePool,
    settings: MailSettings,
    mailbox: Mailbox,
    dir: PathBuf,
}

async fn env(name: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("tiny-crm-ingest-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    sqlx::query("INSERT INTO mailboxes (name, address) VALUES ('Support', 'support@example.com')").execute(&pool).await.unwrap();
    let mailbox = tiny_crm::db::list_mailboxes(&pool).await.unwrap().remove(0);
    let mut settings = MailSettings::for_tests(dir.join("mail"));
    // The receiving server of these mailboxes signs its findings as `mx.example.com`.
    settings.authserv = tiny_crm::mail::sender::AuthServers::parse("mx.example.com");
    Env { pool, settings, mailbox, dir }
}

/// `raw` as the receiving server delivers a mail it found to be from
/// `example.com`: with its `Authentication-Results` on top.
fn vouched(raw: &[u8]) -> Vec<u8> {
    with_results("dmarc=pass (p=REJECT) header.from=example.com", raw)
}

/// `raw` with the receiving server's `Received` and
/// `Authentication-Results` lines on top.
fn with_results(results: &str, raw: &[u8]) -> Vec<u8> {
    let mut mail = format!(
        "Authentication-Results: mx.example.com; spf=pass smtp.mailfrom=example.com; {results}\r\n\
         Received: from out.example.net by mx.example.com; Mon, 14 Dec 2026 10:00:00 +0000\r\n"
    )
    .into_bytes();
    mail.extend_from_slice(raw);
    mail
}

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/../tiny-mail-core/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

impl Env {
    async fn ingest(&self, raw: &[u8]) -> Ingested {
        ingest_mail(&self.pool, &self.settings, &self.mailbox, raw).await.unwrap()
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
}

/// A reply to `message_id` from `from`, optionally with a subject tag.
fn reply(from: &str, in_reply_to: Option<&str>, subject: &str, id: &str) -> Vec<u8> {
    let irt = in_reply_to.map(|i| format!("In-Reply-To: <{i}>\r\nReferences: <{i}>\r\n")).unwrap_or_default();
    format!(
        "From: {from}\r\nTo: support@example.com\r\nSubject: {subject}\r\nMessage-ID: <{id}>\r\n{irt}\r\nThanks!\r\n\r\nOn Mon, 14 Dec 2026, Support <support@example.com> wrote:\r\n> earlier text\r\n"
    )
    .into_bytes()
}

#[tokio::test]
async fn new_mail_opens_a_ticket_with_an_auto_created_contact() {
    let e = env("new").await;
    let Ingested::Created { ticket_id, message_id } = e.ingest(&fixture("en_new.eml")).await else {
        panic!("expected a new ticket");
    };
    let ticket = tiny_crm::db::get_ticket(&e.pool, &tiny_crm::db::Viewer::All, ticket_id).await.unwrap();
    assert_eq!(ticket.subject, "Printer does not print");
    assert_eq!(ticket.status, "open");
    assert_eq!(ticket.mailbox_id, Some(e.mailbox.id));
    assert_eq!(ticket.mailbox_name.as_deref(), Some("Support"));
    assert_eq!(ticket.requester_email, "ann@example.org");
    assert_eq!(ticket.requester_name, "Ann Example");
    let contact = tiny_crm::db::get_contact(&e.pool, ticket.contact_id.expect("contact linked")).await.unwrap();
    assert_eq!(contact.email, "ann@example.org");
    assert_eq!(contact.name, "Ann Example");
    assert_eq!(contact.source, "email");
    assert_eq!(contact.source_mailbox_id, Some(e.mailbox.id));

    let messages = tiny_crm::db::list_messages(&e.pool, ticket_id).await.unwrap();
    assert_eq!(messages.len(), 1);
    let m = &messages[0];
    assert_eq!(m.id, message_id);
    assert_eq!(m.direction, "inbound");
    assert_eq!(m.message_id.as_deref(), Some("first.1@mail.example.org"));
    assert_eq!(m.from_email, "ann@example.org");
    assert!(m.body.contains("prints nothing"));

    // Raw mail stored in the database as <mailbox>/<yyyy>/<id>.eml, not as a file.
    let rel = tiny_crm::db::message_raw_path(&e.pool, message_id).await.unwrap();
    assert!(rel.starts_with(&format!("{}/", e.mailbox.id)) && rel.ends_with(&format!("/{message_id}.eml")), "{rel}");
    let stored: Vec<u8> = sqlx::query_scalar("SELECT content FROM raw_mails WHERE path = ?").bind(&rel).fetch_one(&e.pool).await.unwrap();
    assert_eq!(stored, fixture("en_new.eml"));
    assert!(!e.settings.mail_dir.exists(), "nothing outside the database");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A copy of the database is all a move to another machine takes along
/// (ADR 65): the original mail comes with it.
#[tokio::test]
async fn a_copy_of_the_database_has_the_raw_mail() {
    let e = env("move").await;
    let Ingested::Created { message_id, .. } = e.ingest(&fixture("en_new.eml")).await else { panic!() };
    let copy = e.dir.join("copy.db");
    sqlx::query("VACUUM INTO ?").bind(copy.display().to_string()).execute(&e.pool).await.unwrap();

    let moved = tiny_core::db::init_pool(&format!("sqlite:{}", copy.display()), tiny_crm::migrator()).await.unwrap();
    let settings = MailSettings::for_tests(e.dir.join("no-such-dir"));
    let (addr, _server) = tiny_crm::spawn_ephemeral_with_mail(moved, settings).await.unwrap();
    let res = reqwest::get(format!("http://{addr}/web/messages/{message_id}/raw")).await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.bytes().await.unwrap(), fixture("en_new.eml"));
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// Mails stored as files before ADR 65: readable at once, then imported.
#[tokio::test]
async fn raw_mail_files_are_imported_into_the_database() {
    use tiny_crm::mail::raw::{self, ImportReport};
    let e = env("import").await;
    let Ingested::Created { message_id, .. } = e.ingest(&fixture("en_new.eml")).await else { panic!() };
    let Ingested::Created { message_id: lost, .. } = e.ingest(&fixture("de_html.eml")).await else { panic!() };
    // As an older version left them: one file, and one that is gone.
    sqlx::query("DELETE FROM raw_mails").execute(&e.pool).await.unwrap();
    let path = tiny_crm::db::message_raw_path(&e.pool, message_id).await.unwrap();
    let file = e.settings.mail_dir.join(&path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, fixture("en_new.eml")).unwrap();
    let dir = &e.settings.mail_dir;
    assert_eq!(raw::read(&e.pool, dir, &path).await.unwrap(), Some(fixture("en_new.eml")), "before the import");

    assert_eq!(raw::import_files(&e.pool, dir).await.unwrap(), ImportReport { imported: 1, missing: 1 });
    assert_eq!(raw::import_files(&e.pool, dir).await.unwrap(), ImportReport { imported: 0, missing: 1 }, "repeatable");
    assert!(file.exists(), "the file stays for a rollback");
    std::fs::remove_file(&file).unwrap();
    assert_eq!(raw::read(&e.pool, dir, &path).await.unwrap(), Some(fixture("en_new.eml")), "from the database");
    let gone = tiny_crm::db::message_raw_path(&e.pool, lost).await.unwrap();
    assert_eq!(raw::read(&e.pool, dir, &gone).await.unwrap(), None);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn importing_the_same_mail_twice_is_a_no_op() {
    let e = env("dedup").await;
    let first = e.ingest(&fixture("en_new.eml")).await;
    let Ingested::Created { message_id, .. } = first else { panic!("{first:?}") };
    assert_eq!(e.ingest(&fixture("en_new.eml")).await, Ingested::Duplicate { message_id });
    // Without a Message-ID the raw bytes' hash deduplicates.
    assert!(matches!(e.ingest(&fixture("no_message_id.eml")).await, Ingested::Created { .. }));
    assert!(matches!(e.ingest(&fixture("no_message_id.eml")).await, Ingested::Duplicate { .. }));
    assert_eq!(e.count("SELECT COUNT(*) FROM tickets").await, 2);
    assert_eq!(e.count("SELECT COUNT(*) FROM messages").await, 2);
    assert_eq!(e.count("SELECT COUNT(*) FROM contacts").await, 2);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn replies_thread_by_headers_and_reopen_closed_tickets() {
    let e = env("thread").await;
    let Ingested::Created { ticket_id, .. } = e.ingest(&fixture("en_new.eml")).await else { panic!() };
    tiny_crm::db::set_ticket_status(&e.pool, ticket_id, "closed", &tiny_crm::mail::outbox::Author::named("test")).await.unwrap();

    // In-Reply-To names the first mail: same ticket, reopened, quotes cut.
    let r = e.ingest(&reply("Ann <ann@example.org>", Some("first.1@mail.example.org"), "Re: Printer", "r1@x")).await;
    let Ingested::Appended { ticket_id: t, reopened, .. } = r else { panic!("{r:?}") };
    assert_eq!((t, reopened), (ticket_id, true));
    assert_eq!(tiny_crm::db::get_ticket(&e.pool, &tiny_crm::db::Viewer::All, ticket_id).await.unwrap().status, "open");
    // The history has the manual close and the reopen by mail.
    let events = tiny_crm::db::list_ticket_events(&e.pool, ticket_id).await.unwrap();
    let seen: Vec<_> = events.iter().map(|e| (e.new_value.as_str(), e.source.as_str())).collect();
    assert_eq!(seen, [("closed", "manual"), ("open", "mail")]);
    assert_eq!(events[1].actor_label, "ann@example.org");
    let messages = tiny_crm::db::list_messages(&e.pool, ticket_id).await.unwrap();
    assert_eq!(messages[1].body, "Thanks!");
    assert!(messages[1].body_full.contains("> earlier text"), "full text kept");

    // A reference to one of OUR outbound Message-IDs threads too.
    sqlx::query(
        "INSERT INTO messages (ticket_id, direction, body, mailbox_id, message_id) VALUES (?, 'outbound', 'x', ?, 'tiny.1.ab@example.com')",
    )
    .bind(ticket_id)
    .bind(e.mailbox.id)
    .execute(&e.pool)
    .await
    .unwrap();
    let r = e.ingest(&reply("someone@else.example", Some("tiny.1.ab@example.com"), "Re: x", "r2@x")).await;
    assert!(matches!(r, Ingested::Appended { ticket_id: t, reopened: false, .. } if t == ticket_id), "{r:?}");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A Message-ID alone doesn't let a mail to one mailbox into a ticket
/// of another (ADR 68).
#[tokio::test]
async fn replies_thread_across_mailboxes_for_participants_only() {
    let e = env("thread-mailboxes").await;
    let Ingested::Created { ticket_id, .. } = e.ingest(&fixture("en_new.eml")).await else { panic!() };
    sqlx::query("UPDATE messages SET cc_emails = 'carl@example.org, Dora@example.org' WHERE ticket_id = ?")
        .bind(ticket_id)
        .execute(&e.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO mailboxes (name, address) VALUES ('Sales', 'sales@example.com')").execute(&e.pool).await.unwrap();
    let sales = tiny_crm::db::list_mailboxes(&e.pool).await.unwrap().into_iter().find(|m| m.name == "Sales").unwrap();
    e.settings.staff.set(["agent@example.com".to_string()]);
    let to_sales = |from: &'static str, id: &'static str| {
        let raw = vouched(&reply(from, Some("first.1@mail.example.org"), "Re: Printer", id));
        let (pool, settings, sales) = (&e.pool, &e.settings, &sales);
        async move { ingest_mail(pool, settings, sales, &raw).await.unwrap() }
    };

    let r = to_sales("mallory@evil.example", "m1@x").await;
    let Ingested::Created { ticket_id: other, .. } = r else { panic!("{r:?}") };
    assert_ne!(other, ticket_id);
    // Part of an address is not the address.
    let r = to_sales("arl@example.org", "m2@x").await;
    assert!(!matches!(r, Ingested::Appended { ticket_id: t, .. } if t == ticket_id), "{r:?}");
    for (from, id) in [("Ann@example.org", "m3@x"), ("dora@example.org", "m4@x"), ("agent@example.com", "m5@x")] {
        let r = to_sales(from, id).await;
        assert!(matches!(r, Ingested::Appended { ticket_id: t, .. } if t == ticket_id), "{from}: {r:?}");
    }
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn subject_tags_only_thread_for_the_requester() {
    let e = env("tag").await;
    let Ingested::Created { ticket_id, .. } = e.ingest(&fixture("en_new.eml")).await else { panic!() };
    let subject = format!("Re: Printer [#{ticket_id}]");

    // The requester (case differs) without threading headers: by tag.
    let r = e.ingest(&reply("ANN@example.org", None, &subject, "t1@x")).await;
    assert!(matches!(r, Ingested::Appended { ticket_id: t, .. } if t == ticket_id), "{r:?}");

    // Someone else guessing the tag gets their own ticket.
    let r = e.ingest(&reply("mallory@evil.example", None, &subject, "t2@x")).await;
    let Ingested::Created { ticket_id: other, .. } = r else { panic!("{r:?}") };
    assert_ne!(other, ticket_id);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn noise_creates_neither_tickets_nor_contacts() {
    let e = env("noise").await;
    for (name, reason) in [("auto_reply.eml", "auto_reply"), ("bounce.eml", "bounce"), ("bulk.eml", "bulk")] {
        assert_eq!(e.ingest(&fixture(name)).await, Ingested::Dropped { reason }, "{name}");
    }
    // Mail from our own mailbox address (a loop).
    let own = reply("support@example.com", None, "loop", "l1@x");
    assert_eq!(e.ingest(&own).await, Ingested::Dropped { reason: "own_address" });
    assert_eq!(e.ingest(b"").await, Ingested::Dropped { reason: "unparseable" });
    assert_eq!(e.count("SELECT COUNT(*) FROM tickets").await, 0);
    assert_eq!(e.count("SELECT COUNT(*) FROM contacts").await, 0);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn known_contacts_are_matched_and_auto_create_can_be_off() {
    let mut e = env("contacts").await;
    sqlx::query("INSERT INTO contacts (name, email) VALUES ('Ann (known)', ' Ann@Example.org ')").execute(&e.pool).await.unwrap();
    let Ingested::Created { ticket_id, .. } = e.ingest(&fixture("en_new.eml")).await else { panic!() };
    let t = tiny_crm::db::get_ticket(&e.pool, &tiny_crm::db::Viewer::All, ticket_id).await.unwrap();
    assert_eq!(t.contact_name.as_deref(), Some("Ann (known)"));

    sqlx::query("UPDATE mailboxes SET auto_create_contacts = 0").execute(&e.pool).await.unwrap();
    e.mailbox = tiny_crm::db::get_mailbox(&e.pool, e.mailbox.id).await.unwrap();
    let Ingested::Created { ticket_id, .. } = e.ingest(&fixture("de_html.eml")).await else { panic!() };
    let t = tiny_crm::db::get_ticket(&e.pool, &tiny_crm::db::Viewer::All, ticket_id).await.unwrap();
    assert_eq!(t.contact_id, None);
    assert_eq!(t.requester_email, "juergen@beispiel.de");
    assert_eq!(t.requester_name, "Jürgen Müller");
    assert_eq!(e.count("SELECT COUNT(*) FROM contacts").await, 1);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn manual_forwards_by_staff_use_the_original_sender() {
    let e = env("forward").await;
    // Not staff: the forwarder is the requester.
    let Ingested::Created { ticket_id, .. } = e.ingest(&fixture("fwd_attached.eml")).await else { panic!() };
    assert_eq!(tiny_crm::db::get_ticket(&e.pool, &tiny_crm::db::Viewer::All, ticket_id).await.unwrap().requester_email, "kim@example.com");

    // Staff (a tiny-auth user): the forwarded message's sender.
    e.settings.staff.set(["Kim@Example.com".to_string()]);
    let Ingested::Created { ticket_id, .. } = e.ingest(&vouched(&fixture("fwd_inline_de.eml"))).await else { panic!() };
    let t = tiny_crm::db::get_ticket(&e.pool, &tiny_crm::db::Viewer::All, ticket_id).await.unwrap();
    assert_eq!(t.requester_email, "dora@kunde.example");
    assert_eq!(t.contact_name.as_deref(), Some("Dora Kundin"));
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A team member's address in `From` is not enough (it is trivial to
/// forge): without the receiving server's `dmarc=pass` for it, the mail
/// is an outside sender's.
#[tokio::test]
async fn a_staff_address_without_the_servers_word_has_no_staff_rights() {
    let mut e = env("forged-staff").await;
    e.settings.staff.set(["kim@example.com".to_string(), "agent@example.com".to_string()]);
    let requester = |ticket_id: i64| {
        let pool = e.pool.clone();
        async move { tiny_crm::db::get_ticket(&pool, &tiny_crm::db::Viewer::All, ticket_id).await.unwrap().requester_email }
    };
    // The same forward under another Message-ID (a second mail, not a re-import).
    let forward = |id: &str| String::from_utf8(fixture("fwd_inline_de.eml")).unwrap().replace("fwd.6@example.com", id).into_bytes();

    // Forwarding on a customer's behalf is not honoured: the ticket is
    // the forwarder's, as for anyone outside the team.
    let forged_header = {
        // What a sender can do: write the header into the mail. It then
        // sits below what the server added, and the server's says fail.
        let mut mail = b"Authentication-Results: mx.example.com; dmarc=pass header.from=example.com\r\n".to_vec();
        mail.extend_from_slice(&forward("f3@x"));
        with_results("dmarc=fail (p=REJECT) header.from=example.com", &mail)
    };
    for (what, raw) in [
        ("no header", forward("f1@x")),
        ("dmarc=fail", with_results("dmarc=fail header.from=example.com", &forward("f2@x"))),
        ("a header the sender wrote", forged_header),
        ("a pass for another domain", with_results("dmarc=pass header.from=evil.example", &forward("f4@x"))),
        ("no dmarc result", with_results("dkim=pass header.d=example.com", &forward("f5@x"))),
    ] {
        let r = e.ingest(&raw).await;
        let Ingested::Created { ticket_id, .. } = r else { panic!("{what}: {r:?}") };
        assert_eq!(requester(ticket_id).await, "kim@example.com", "{what}");
    }
    assert_eq!(e.count("SELECT COUNT(*) FROM contacts WHERE email = 'dora@kunde.example'").await, 0, "no contact from a forged forward");

    // Posting into a thread of another mailbox is not possible either.
    let Ingested::Created { ticket_id, .. } = e.ingest(&fixture("en_new.eml")).await else { panic!() };
    sqlx::query("INSERT INTO mailboxes (name, address) VALUES ('Sales', 'sales@example.com')").execute(&e.pool).await.unwrap();
    let sales = tiny_crm::db::list_mailboxes(&e.pool).await.unwrap().into_iter().find(|m| m.name == "Sales").unwrap();
    let into_thread = |id: &str| reply("agent@example.com", Some("first.1@mail.example.org"), "Re: Printer", id);
    let forged_header = {
        let mut mail = b"Authentication-Results: mx.example.com; dmarc=pass header.from=example.com\r\n".to_vec();
        mail.extend_from_slice(&into_thread("a2@x"));
        with_results("dmarc=fail header.from=example.com", &mail)
    };
    for (what, raw) in [
        ("no header", into_thread("a1@x")),
        ("a header the sender wrote", forged_header),
        ("dmarc=fail", with_results("dmarc=fail header.from=example.com", &into_thread("a3@x"))),
        ("a pass for another domain", with_results("dmarc=pass header.from=example.org", &into_thread("a4@x"))),
    ] {
        let r = ingest_mail(&e.pool, &e.settings, &sales, &raw).await.unwrap();
        assert!(matches!(r, Ingested::Created { ticket_id: t, .. } if t != ticket_id), "{what}: {r:?}");
    }

    // With the server's word both work.
    let r = ingest_mail(&e.pool, &e.settings, &sales, &vouched(&into_thread("a5@x"))).await.unwrap();
    assert!(matches!(r, Ingested::Appended { ticket_id: t, .. } if t == ticket_id), "{r:?}");
    let Ingested::Created { ticket_id, .. } = e.ingest(&vouched(&forward("f6@x"))).await else { panic!() };
    assert_eq!(requester(ticket_id).await, "dora@kunde.example");

    // A server nobody named is not believed, whatever it says.
    e.settings.authserv = tiny_crm::mail::sender::AuthServers::default();
    let Ingested::Created { ticket_id, .. } = e.ingest(&vouched(&forward("f7@x"))).await else { panic!() };
    assert_eq!(requester(ticket_id).await, "kim@example.com");
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn ticket_page_shows_mail_details_and_dev_simulation_works() {
    let e = env("web").await;
    let mut settings = e.settings.clone();
    settings.dev = true;
    let (addr, _server) = tiny_crm::spawn_ephemeral_with_mail(e.pool.clone(), settings).await.unwrap();
    let base = format!("http://{addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();

    // Simulate a new mail, then a reply to it.
    let res = http
        .post(format!("{base}/dev/mail"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form(&[("from_email", "ann@example.org"), ("from_name", "Ann Example"), ("subject", "Hello"), ("body", "First mail")]))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 303);
    let location = res.headers()["location"].to_str().unwrap().to_string();
    let ticket_id: i64 = location.trim_start_matches("/tickets/").parse().unwrap();
    let res = http
        .post(format!("{base}/dev/mail"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form(&[
            ("from_email", "ann@example.org"),
            ("reply_to_ticket", &ticket_id.to_string()),
            ("body", "Second\n\nOn Mon, Support wrote:\n> old"),
        ]))
        .send()
        .await
        .unwrap();
    assert_eq!(res.headers()["location"].to_str().unwrap(), location, "reply threaded");

    let page = http.get(format!("{base}{location}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Ann Example &lt;ann@example.org&gt;") || page.contains("Ann Example &#60;ann@example.org&#62;"), "sender shown");
    assert!(page.contains("Mailbox: Support"), "mailbox shown");
    assert!(page.contains("<details"), "quoted-history toggle");

    // The original .eml can be downloaded.
    let messages = tiny_crm::db::list_messages(&e.pool, ticket_id).await.unwrap();
    let raw = http.get(format!("{base}/web/messages/{}/raw", messages[0].id)).send().await.unwrap();
    assert_eq!(raw.status(), 200);
    assert_eq!(raw.headers()["content-type"], "message/rfc822");
    assert!(raw.text().await.unwrap().contains("First mail"));

    // Without dev mode the simulation does not exist.
    let (addr, _s2) = tiny_crm::spawn_ephemeral_with_mail(e.pool.clone(), e.settings.clone()).await.unwrap();
    let res = http.get(format!("http://{addr}/dev/mail")).send().await.unwrap();
    assert_eq!(res.status(), 404);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// `application/x-www-form-urlencoded` body.
fn form(pairs: &[(&str, &str)]) -> String {
    let enc = |v: &str| {
        v.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                b' ' => "+".to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

/// The dev form stands in for the receiving server: a simulated mail
/// from a team member has a team member's rights. Its word counts in
/// dev mode only.
#[tokio::test]
async fn the_dev_form_vouches_for_its_sender_in_dev_mode_only() {
    let e = env("dev-staff").await;
    e.settings.staff.set(["kim@example.com".to_string()]);
    let mut settings = e.settings.clone();
    settings.dev = true;
    let (addr, _server) = tiny_crm::spawn_ephemeral_with_mail(e.pool.clone(), settings).await.unwrap();
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let forward = "Please look.\n\n-------- Forwarded Message --------\nFrom: Dora Kundin <dora@kunde.example>\n\nWhere is my parcel?";
    let res = http
        .post(format!("http://{addr}/dev/mail"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form(&[("from_email", "kim@example.com"), ("subject", "Fwd: Parcel"), ("body", forward)]))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 303);
    let requesters: Vec<String> = sqlx::query_scalar("SELECT requester_email FROM tickets ORDER BY id").fetch_all(&e.pool).await.unwrap();
    assert_eq!(requesters, ["dora@kunde.example"]);

    // The same header in a mail that arrives outside dev mode is anyone's.
    let raw = format!(
        "Authentication-Results: {}; dmarc=pass header.from=example.com\r\n{}",
        tiny_crm::mail::sender::DEV_AUTHSERV_ID,
        String::from_utf8(fixture("fwd_inline_de.eml")).unwrap()
    );
    let Ingested::Created { ticket_id, .. } = e.ingest(raw.as_bytes()).await else { panic!() };
    assert_eq!(tiny_crm::db::get_ticket(&e.pool, &tiny_crm::db::Viewer::All, ticket_id).await.unwrap().requester_email, "kim@example.com");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A tiny-calendar that knows the invitation `u1`, and what it was asked.
async fn fake_calendar() -> (String, std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>) {
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = asked.clone();
    let reply = move |axum::Json(reply): axum::Json<serde_json::Value>| {
        let seen = seen.clone();
        async move {
            let taken = reply["calendar"].as_str().unwrap().contains("UID:u1");
            seen.lock().unwrap().push(reply);
            axum::Json(serde_json::json!({ "taken": taken }))
        }
    };
    let app = axum::Router::new().route("/api/v1/invitations/reply", axum::routing::post(reply));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (url, asked)
}

/// An answer to an invitation is tiny-calendar's (ADR 93), and a ticket
/// where tiny-calendar doesn't take it or nobody vouches for the sender.
#[tokio::test]
async fn an_answer_to_an_invitation_is_no_ticket() {
    let mut e = env("calendar-reply").await;
    let answer = |uid: &str, method: &str, id: &str| {
        format!(
            "From: Anna <anna@example.com>\r\nTo: support@example.com\r\nSubject: Accepted: Talk\r\nMessage-ID: <{id}>\r\n\
             MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n\
             --b\r\nContent-Type: text/plain\r\n\r\nAnna accepted.\r\n\
             --b\r\nContent-Type: text/calendar; method={method}; charset=utf-8\r\n\r\n\
             BEGIN:VCALENDAR\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
             ATTENDEE;PARTSTAT=ACCEPTED:mailto:anna@example.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n--b--\r\n"
        )
        .into_bytes()
    };
    let is_ticket = |i: &Ingested| matches!(i, Ingested::Created { .. });
    // Without a calendar it is a mail like any other.
    assert!(is_ticket(&e.ingest(&answer("u1", "REPLY", "a0@x")).await));
    let (url, asked) = fake_calendar().await;
    e.settings.calendar = Some(tiny_calendar_client::TinyCalendarClient::new(url));
    let taken = e.ingest(&vouched(&answer("u1", "REPLY", "a1@x"))).await;
    assert!(matches!(taken, Ingested::Dropped { reason: "calendar-reply" }), "{taken:?}");
    assert_eq!(asked.lock().unwrap()[0]["from"], "anna@example.com");
    assert!(is_ticket(&e.ingest(&vouched(&answer("u2", "REPLY", "a2@x"))).await), "not ours");
    assert!(is_ticket(&e.ingest(&vouched(&answer("u1", "REQUEST", "a3@x"))).await), "their own invitation");
    let forged = with_results("dmarc=fail (p=NONE) header.from=example.com", &answer("u1", "REPLY", "a4@x"));
    assert!(is_ticket(&e.ingest(&forged).await));
    assert_eq!(asked.lock().unwrap().len(), 2);
    // tiny-calendar is down: nothing is lost.
    e.settings.calendar = Some(tiny_calendar_client::TinyCalendarClient::new("http://127.0.0.1:1"));
    assert!(is_ticket(&e.ingest(&vouched(&answer("u1", "REPLY", "a5@x"))).await));
}
