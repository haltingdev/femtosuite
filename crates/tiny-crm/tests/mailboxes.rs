//! Mailboxes (email-tickets step 3) against the in-memory FakeBackend:
//! idempotent fetch (re-poll, UIDVALIDITY reset), after-import modes,
//! limits, login failures, secret handling, admin-only access, the
//! OAuth2 connect flow and the startup secret guard. No network except
//! a local fake token endpoint.

use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine;
use sqlx::SqlitePool;
use tiny_crm::mail::fetch::{fetch_mailbox, FetchError};
use tiny_crm::mail::secrets::SecretKey;
use tiny_crm::mail::{mailboxes, oauth_flow, startup_secret_guard, MailSettings};
use tiny_crm_api::{Mailbox, MailboxInput};
use tiny_mail_core::FakeBackend;

const PASSWORD: &str = "correct-horse-battery";

struct Env {
    pool: SqlitePool,
    settings: MailSettings,
    fake: FakeBackend,
    dir: PathBuf,
}

async fn env(name: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("tiny-crm-mailboxes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    let fake = FakeBackend::new();
    fake.add_account("support", PASSWORD);
    // The mailboxes here are on `localhost`, as with a mail server on the same host.
    let settings = MailSettings::for_tests(dir.join("mail"))
        .with_backend(Arc::new(fake.clone()))
        .with_internal_hosts(tiny_core::net::InternalHosts::Allow);
    Env { pool, settings, fake, dir }
}

fn input(after_import: &str) -> MailboxInput {
    MailboxInput {
        name: "Support".into(),
        address: "support@example.com".into(),
        enabled: true,
        auto_create_contacts: true,
        auth_kind: "password".into(),
        imap_host: "localhost".into(),
        imap_port: Some(3143),
        imap_tls: "none".into(),
        imap_user: "support".into(),
        imap_password: Some(PASSWORD.into()),
        imap_folder: "INBOX".into(),
        after_import: after_import.into(),
        move_folder: "Tickets/Imported".into(),
        smtp_host: "localhost".into(),
        smtp_port: Some(3025),
        smtp_tls: "none".into(),
        ..Default::default()
    }
}

impl Env {
    async fn mailbox(&self, after_import: &str) -> Mailbox {
        let i = input(after_import);
        i.validate().unwrap();
        mailboxes::create(&self.pool, self.settings.secret_key.as_ref(), &i).await.unwrap()
    }

    async fn mailbox_row(&self, id: i64) -> Mailbox {
        tiny_crm::db::get_mailbox(&self.pool, id).await.unwrap()
    }

    async fn tickets(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM tickets").fetch_one(&self.pool).await.unwrap()
    }

    async fn messages(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM messages").fetch_one(&self.pool).await.unwrap()
    }
}

fn mail(n: u32, extra: &str) -> Vec<u8> {
    format!(
        "From: Customer {n} <c{n}@customer.test>\r\nTo: support@example.com\r\nSubject: Question {n}\r\n\
         Message-ID: <q{n}@customer.test>\r\n{extra}Date: Tue, 1 Dec 2026 10:00:00 +0000\r\n\r\nHello, question {n}.\r\n"
    )
    .into_bytes()
}

#[tokio::test]
async fn fetch_is_idempotent_across_polls_and_uidvalidity_resets() {
    let e = env("idempotent").await;
    let m = e.mailbox("track").await;
    e.fake.deliver("support", "INBOX", &mail(1, ""));
    e.fake.deliver("support", "INBOX", &mail(2, ""));

    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.appended, r.duplicates), (2, 0, 0));
    assert_eq!(e.tickets().await, 2);

    // Polling again sees nothing new (last_uid advanced).
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.duplicates), (0, 0));
    let stored = tiny_crm::db::get_mailbox(&e.pool, m.id).await.unwrap();
    assert_eq!(stored.last_uid, 2);
    assert!(stored.last_polled_at.is_some());
    assert!(stored.last_error.is_empty());

    // The server renumbers everything: all mails come again, none is
    // imported twice (Message-ID dedup).
    e.fake.reset_uid_validity("support");
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.duplicates), (0, 2));
    assert_eq!(e.tickets().await, 2);
    assert_eq!(e.messages().await, 2);

    // A reply threads into the existing ticket.
    e.fake.deliver("support", "INBOX", &mail(3, "In-Reply-To: <q1@customer.test>\r\nReferences: <q1@customer.test>\r\n"));
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.appended), (0, 1));
    assert_eq!(e.tickets().await, 2);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// Two processes on one database (an update, a second instance) don't
/// fetch a mailbox at the same time (ADR 70).
#[tokio::test]
async fn a_mailbox_another_process_fetches_is_left_alone() {
    let e = env("lease").await;
    let m = e.mailbox("track").await;
    let other = tiny_core::lease::acquire(&e.pool, &format!("mail.fetch:{}", m.id)).await.unwrap().expect("free");
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await;
    assert!(matches!(r, Err(FetchError::Busy)), "{r:?}");
    other.release().await;
    // And a round gives its own lease back: the next one can follow.
    for _ in 0..2 {
        fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    }
}

#[tokio::test]
async fn after_import_track_move_and_flag() {
    let e = env("after-import").await;
    let m = e.mailbox("track").await;
    e.fake.deliver("support", "INBOX", &mail(1, ""));
    fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(e.fake.folder("support", "INBOX"), vec![(1, false)], "track leaves the mail untouched");

    let mut i = input("flag");
    i.imap_password = None; // keep the stored password
    mailboxes::update(&e.pool, e.settings.secret_key.as_ref(), m.id, &i).await.unwrap();
    e.fake.deliver("support", "INBOX", &mail(2, ""));
    fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(e.fake.folder("support", "INBOX"), vec![(1, false), (2, true)], "flag marks it read");

    i.after_import = "move".into();
    mailboxes::update(&e.pool, e.settings.secret_key.as_ref(), m.id, &i).await.unwrap();
    e.fake.deliver("support", "INBOX", &mail(3, ""));
    fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(e.fake.folder("support", "INBOX").len(), 2, "move takes it out of INBOX");
    assert_eq!(e.fake.folder_raw("support", "Tickets/Imported").len(), 1);
    assert_eq!(e.tickets().await, 3);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn per_poll_limit_and_size_limit() {
    let mut e = env("limits").await;
    e.settings.max_per_poll = 2;
    let m = e.mailbox("track").await;
    for n in 1..=3 {
        e.fake.deliver("support", "INBOX", &mail(n, ""));
    }
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(r.created, 2);
    assert!(r.more, "the rest waits for the next round");
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(r.created, 1);
    assert!(!r.more);

    e.settings.max_message_bytes = 100;
    e.fake.deliver("support", "INBOX", &mail(4, ""));
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.skipped_too_large), (0, 1));
    // Skipped for good: the next poll doesn't retry it forever.
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(r.skipped_too_large, 0);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A mail whose import fails for good doesn't hold up the mailbox: it is
/// tried on three polls, then skipped with a record, and the mail after
/// it comes in. A fault that passes costs nothing.
#[tokio::test]
async fn a_mail_that_cannot_be_imported_is_skipped_after_three_polls() {
    let e = env("poison").await;
    let m = e.mailbox("flag").await;
    // Stands in for whatever makes one mail fail every time: mails
    // with a subject listed in `poison` can't be stored.
    sqlx::query("CREATE TABLE poison (subject TEXT PRIMARY KEY)").execute(&e.pool).await.unwrap();
    sqlx::query(
        "CREATE TRIGGER poisoned BEFORE INSERT ON messages WHEN NEW.subject IN (SELECT subject FROM poison)
         BEGIN SELECT RAISE(ABORT, 'this mail cannot be stored'); END",
    )
    .execute(&e.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO poison VALUES ('Question 2')").execute(&e.pool).await.unwrap();
    for n in 1..=3 {
        e.fake.deliver("support", "INBOX", &mail(n, ""));
    }
    let failures = || async {
        sqlx::query_as::<_, (i64, i64, bool, String)>(
            "SELECT uid, attempts, skipped_at IS NOT NULL, error FROM mail_ingest_failures WHERE mailbox_id = ? ORDER BY uid",
        )
        .bind(m.id)
        .fetch_all(&e.pool)
        .await
        .unwrap()
    };

    // Polls 1 and 2: mail 1 comes in, mail 2 fails and ends the round.
    for attempt in 1..=2 {
        let err = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap_err();
        assert!(matches!(err, FetchError::Other(_)) && err.to_string().contains("cannot be stored"), "{err}");
        assert_eq!(e.tickets().await, 1);
        let f = failures().await;
        assert_eq!((f.len(), f[0].0, f[0].1, f[0].2), (1, 2, attempt, false), "{f:?}");
    }
    assert!(e.mailbox_row(m.id).await.last_error.contains("cannot be stored"), "the mailbox row says why");

    // Poll 3: mail 2 is skipped, mail 3 comes in.
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.failed), (1, 1));
    assert_eq!(e.tickets().await, 2);
    let f = failures().await;
    assert_eq!((f[0].0, f[0].1, f[0].2), (2, 3, true), "{f:?}");
    assert!(f[0].3.contains("cannot be stored"));
    // The skipped mail stays on the server as it was (not flagged seen).
    assert_eq!(e.fake.folder("support", "INBOX"), vec![(1, true), (2, false), (3, true)]);
    // And it is over: the next polls are clean.
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(r, Default::default());
    assert_eq!(e.mailbox_row(m.id).await.last_error, "");

    // A fault that passes: the mail fails once, then comes in, and the
    // record of the failure goes.
    sqlx::query("INSERT INTO poison VALUES ('Question 4')").execute(&e.pool).await.unwrap();
    e.fake.deliver("support", "INBOX", &mail(4, ""));
    assert!(fetch_mailbox(&e.pool, &e.settings, m.id).await.is_err());
    sqlx::query("DELETE FROM poison").execute(&e.pool).await.unwrap();
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.failed), (1, 0));
    assert_eq!(failures().await.len(), 1, "only the skipped mail is on record");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A mail may name any number of earlier mails; only the nearest 100
/// are looked up, so a huge `References` header can't break the import
/// (SQLite refuses a statement with too many parameters).
#[tokio::test]
async fn a_huge_references_header_is_imported() {
    let e = env("references").await;
    let m = e.mailbox("track").await;
    e.fake.deliver("support", "INBOX", &mail(1, ""));
    fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();

    // 40 000 ids nobody knows, then the mail it really answers.
    let mut references = String::from("References:");
    for n in 0..40_000 {
        references.push_str(&format!(" <old{n}@x.test>\r\n"));
    }
    references.push_str(" <q1@customer.test>\r\n");
    e.fake.deliver("support", "INBOX", &mail(2, &references));
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.appended, r.created, r.failed), (1, 0, 0), "threaded by the nearest reference");
    assert_eq!(e.tickets().await, 1);

    // The other way round: the known id is far back, beyond the 100.
    let mut references = String::from("References: <q1@customer.test>\r\n");
    for n in 0..tiny_crm::mail::ingest::MAX_THREAD_IDS {
        references.push_str(&format!(" <newer{n}@x.test>\r\n"));
    }
    e.fake.deliver("support", "INBOX", &mail(3, &references));
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.appended, r.created), (0, 1), "too far back to thread: a new ticket");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A backend that panics while opening one account's mailbox.
struct PanickyBackend(FakeBackend);

impl tiny_mail_core::MailBackend for PanickyBackend {
    fn open_imap<'a>(&'a self, config: &'a tiny_mail_core::ImapConfig) -> tiny_mail_core::BoxFut<'a, Box<dyn tiny_mail_core::ImapSession>> {
        if config.host == "panics.test" {
            panic!("a bug in fetching this mailbox");
        }
        self.0.open_imap(config)
    }
    fn send<'a>(
        &'a self,
        config: &'a tiny_mail_core::SmtpConfig,
        mail: &'a tiny_mail_core::OutgoingMail,
    ) -> tiny_mail_core::BoxFut<'a, ()> {
        self.0.send(config, mail)
    }
    fn check_smtp<'a>(&'a self, config: &'a tiny_mail_core::SmtpConfig) -> tiny_mail_core::BoxFut<'a, ()> {
        self.0.check_smtp(config)
    }
}

/// Each mailbox is polled on its own: a panic or an error in one
/// doesn't stop the round for the others, or the rounds after.
#[tokio::test]
async fn one_broken_mailbox_does_not_stop_the_others() {
    let mut e = env("isolated").await;
    e.settings = e.settings.clone().with_backend(Arc::new(PanickyBackend(e.fake.clone())));
    let mut broken = input("track");
    broken.name = "Broken".into();
    broken.address = "broken@example.com".into();
    broken.imap_host = "panics.test".into();
    broken.imap_tls = "tls".into();
    broken.validate().unwrap();
    let broken = mailboxes::create(&e.pool, e.settings.secret_key.as_ref(), &broken).await.unwrap();
    let mut refused = input("track");
    refused.name = "Refused".into();
    refused.address = "refused@example.com".into();
    refused.imap_user = "nobody".into();
    mailboxes::create(&e.pool, e.settings.secret_key.as_ref(), &refused).await.unwrap();
    let good = e.mailbox("track").await;
    assert!(broken.id < good.id, "the broken mailbox comes first");

    for n in 1..=2 {
        e.fake.deliver("support", "INBOX", &mail(n, ""));
        tiny_crm::mail::fetch::poll_all(&e.pool, &e.settings).await;
        let why = e.mailbox_row(good.id).await.last_error;
        assert_eq!(e.tickets().await, n as i64, "the good mailbox is fetched in round {n}: {why}");
    }
    assert!(e.settings.busy.lock().unwrap().is_empty(), "no mailbox is left marked busy");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A backend whose IMAP server stops answering while `stalled` is set:
/// SELECT ends the way tiny-mail-core ends a command that ran out of time.
struct StallingBackend {
    inner: FakeBackend,
    stalled: Arc<std::sync::atomic::AtomicBool>,
}

struct StallingSession {
    inner: Box<dyn tiny_mail_core::ImapSession>,
    stalled: Arc<std::sync::atomic::AtomicBool>,
}

impl tiny_mail_core::MailBackend for StallingBackend {
    fn open_imap<'a>(&'a self, config: &'a tiny_mail_core::ImapConfig) -> tiny_mail_core::BoxFut<'a, Box<dyn tiny_mail_core::ImapSession>> {
        Box::pin(async move {
            let inner = self.inner.open_imap(config).await?;
            Ok(Box::new(StallingSession { inner, stalled: self.stalled.clone() }) as Box<dyn tiny_mail_core::ImapSession>)
        })
    }
    fn send<'a>(
        &'a self,
        config: &'a tiny_mail_core::SmtpConfig,
        mail: &'a tiny_mail_core::OutgoingMail,
    ) -> tiny_mail_core::BoxFut<'a, ()> {
        self.inner.send(config, mail)
    }
    fn check_smtp<'a>(&'a self, config: &'a tiny_mail_core::SmtpConfig) -> tiny_mail_core::BoxFut<'a, ()> {
        self.inner.check_smtp(config)
    }
}

impl tiny_mail_core::ImapSession for StallingSession {
    fn select<'a>(&'a mut self, folder: &'a str) -> tiny_mail_core::BoxFut<'a, tiny_mail_core::backend::FolderState> {
        if self.stalled.load(std::sync::atomic::Ordering::SeqCst) {
            return Box::pin(async { Err(tiny_mail_core::MailError::Connect("imap: SELECT timed out after 60 s".into())) });
        }
        self.inner.select(folder)
    }
    fn list_after<'a>(&'a mut self, after_uid: u32) -> tiny_mail_core::BoxFut<'a, Vec<tiny_mail_core::backend::RemoteMessage>> {
        self.inner.list_after(after_uid)
    }
    fn fetch<'a>(&'a mut self, uid: u32) -> tiny_mail_core::BoxFut<'a, Vec<u8>> {
        self.inner.fetch(uid)
    }
    fn mark_seen<'a>(&'a mut self, uid: u32) -> tiny_mail_core::BoxFut<'a, ()> {
        self.inner.mark_seen(uid)
    }
    fn move_to<'a>(&'a mut self, uid: u32, folder: &'a str) -> tiny_mail_core::BoxFut<'a, ()> {
        self.inner.move_to(uid, folder)
    }
    fn append<'a>(&'a mut self, folder: &'a str, raw: &'a [u8]) -> tiny_mail_core::BoxFut<'a, ()> {
        self.inner.append(folder, raw)
    }
    fn logout<'a>(&'a mut self) -> tiny_mail_core::BoxFut<'a, ()> {
        self.inner.logout()
    }
}

/// A server that stops answering fails the poll like any other error:
/// on the mailbox row, not a reason to pause the mailbox, and the next
/// poll tries again.
#[tokio::test]
async fn a_timed_out_poll_fails_and_the_next_one_tries_again() {
    let mut e = env("timeout").await;
    let stalled = Arc::new(std::sync::atomic::AtomicBool::new(true));
    e.settings = e.settings.clone().with_backend(Arc::new(StallingBackend { inner: e.fake.clone(), stalled: stalled.clone() }));
    let m = e.mailbox("track").await;
    e.fake.deliver("support", "INBOX", &mail(1, ""));

    let err = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap_err();
    assert!(matches!(err, FetchError::Mail(_)) && err.to_string().contains("timed out"), "{err}");
    let row = e.mailbox_row(m.id).await;
    assert!(row.last_error.contains("timed out"), "{}", row.last_error);
    assert!(!row.needs_reconnect, "a timeout is no refused login");
    assert!(e.settings.busy.lock().unwrap().is_empty(), "the mailbox is free for the next poll");
    assert_eq!(e.tickets().await, 0);

    stalled.store(false, std::sync::atomic::Ordering::SeqCst);
    tiny_crm::mail::fetch::poll_all(&e.pool, &e.settings).await;
    assert_eq!(e.tickets().await, 1, "the poller comes back to it");
    assert_eq!(e.mailbox_row(m.id).await.last_error, "");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// At its daily limit a mailbox stops fetching until the next day. The
/// mail it didn't take stays on the server, untouched, and comes in then.
#[tokio::test]
async fn the_daily_limit_pauses_a_mailbox_without_losing_mail() {
    let mut e = env("daily-limit").await;
    e.settings.daily_max_mails = 2;
    let m = e.mailbox("flag").await;
    for n in 1..=5 {
        e.fake.deliver("support", "INBOX", &mail(n, ""));
    }
    let usage = || async {
        sqlx::query_as::<_, (i64, i64, bool)>("SELECT mails, bytes, capped_at IS NOT NULL FROM mailbox_daily_usage WHERE mailbox_id = ?")
            .bind(m.id)
            .fetch_all(&e.pool)
            .await
            .unwrap()
    };
    let last_uid = || async {
        sqlx::query_scalar::<_, i64>("SELECT last_uid FROM mailboxes WHERE id = ?").bind(m.id).fetch_one(&e.pool).await.unwrap()
    };

    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.paused, r.more), (2, true, false));
    // The rest is where it was: not fetched past, not flagged.
    assert_eq!(e.fake.folder("support", "INBOX"), vec![(1, true), (2, true), (3, false), (4, false), (5, false)]);
    assert_eq!(last_uid().await, 2);
    let bytes = (mail(1, "").len() + mail(2, "").len()) as i64;
    assert_eq!(usage().await, vec![(2, bytes, true)]);
    assert!(tiny_crm::mail::usage::paused_today(&e.pool, &e.settings).await.unwrap().contains(&m.id));

    // Paused: the poller doesn't even log in, and doesn't spin.
    let logins = e.fake.logins();
    tiny_crm::mail::fetch::poll_all(&e.pool, &e.settings).await;
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.paused, r.more), (0, true, false));
    assert_eq!(e.fake.logins(), logins);
    assert_eq!((e.tickets().await, last_uid().await), (2, 2));
    assert_eq!(e.mailbox_row(m.id).await.last_error, "", "a pause is no error");

    // The mailboxes page says so, in both languages.
    let auth = tiny_auth_client::AuthClient::disabled();
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), e.settings.clone(), auth).await.unwrap();
    let c = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    for (lang, text) in [("en", "daily limit reached"), ("de", "Tageslimit erreicht")] {
        let page = c.get(format!("http://{addr}/mailboxes")).header("accept-language", lang).send().await.unwrap().text().await.unwrap();
        assert!(page.contains(text), "{lang}: {page}");
    }
    let r = c.post(format!("http://{addr}/mailboxes/{}/fetch", m.id)).send().await.unwrap();
    let to = r.headers().get("location").or(r.headers().get("hx-redirect")).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    assert!(to.contains("failed=mailbox-daily-limit-reached"), "{to}");

    // The next day (the count is per UTC day) the rest comes in.
    sqlx::query("UPDATE mailbox_daily_usage SET day = '2000-01-01'").execute(&e.pool).await.unwrap();
    assert!(tiny_crm::mail::usage::paused_today(&e.pool, &e.settings).await.unwrap().is_empty());
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.paused), (2, true), "the fifth waits for the day after");
    assert_eq!(e.fake.folder("support", "INBOX")[4], (5, false));

    // The limit by size, and 0 for none.
    sqlx::query("DELETE FROM mailbox_daily_usage").execute(&e.pool).await.unwrap();
    e.settings.daily_max_mails = 0;
    e.settings.daily_max_bytes = 1;
    e.fake.deliver("support", "INBOX", &mail(6, ""));
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.paused), (1, true), "one mail is past a limit of one byte");
    e.settings.daily_max_bytes = 0;
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.paused), (1, false));
    assert_eq!(e.tickets().await, 6, "every mail came in");
    assert_eq!(e.fake.folder("support", "INBOX").iter().filter(|(_, seen)| !seen).count(), 0);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// Deleting a ticket or a message deletes the original mail, and the
/// mail doesn't come back when the mailbox is read from the start.
#[tokio::test]
async fn deleted_mail_is_gone_and_stays_gone() {
    let e = env("deleted").await;
    let m = e.mailbox("track").await;
    e.fake.deliver("support", "INBOX", &mail(1, ""));
    e.fake.deliver("support", "INBOX", &mail(2, "In-Reply-To: <q1@customer.test>\r\n"));
    e.fake.deliver("support", "INBOX", &mail(3, ""));
    e.fake.deliver("support", "INBOX", &mail(4, "In-Reply-To: <q3@customer.test>\r\n"));
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.appended), (2, 2));
    let raw_mails =
        || async { sqlx::query_scalar::<_, String>("SELECT path FROM raw_mails ORDER BY path").fetch_all(&e.pool).await.unwrap() };
    let pool = &e.pool;
    let raw_path = |subject: &'static str| async move {
        sqlx::query_scalar::<_, String>("SELECT raw_path FROM messages WHERE subject = ?").bind(subject).fetch_one(pool).await.unwrap()
    };
    let (p1, p2, p3, p4) =
        (raw_path("Question 1").await, raw_path("Question 2").await, raw_path("Question 3").await, raw_path("Question 4").await);
    assert_eq!(raw_mails().await.len(), 4);
    // A mail from before ADR 65 may still be a file as well.
    let file = e.dir.join("mail").join(&p1);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, mail(1, "")).unwrap();

    // The ticket with mails 1 and 2.
    let ticket: i64 = sqlx::query_scalar("SELECT ticket_id FROM messages WHERE subject = 'Question 1'").fetch_one(&e.pool).await.unwrap();
    tiny_crm::db::delete_ticket(&e.pool, &e.settings.mail_dir, ticket).await.unwrap();
    let mut left = vec![p3.clone(), p4.clone()];
    left.sort();
    assert_eq!(raw_mails().await, left, "{p1} and {p2} went with the ticket");
    assert!(!file.exists());

    // One message of the other ticket.
    let message: i64 = sqlx::query_scalar("SELECT id FROM messages WHERE subject = 'Question 4'").fetch_one(&e.pool).await.unwrap();
    tiny_crm::db::delete_message(&e.pool, &e.settings.mail_dir, message).await.unwrap();
    assert_eq!(raw_mails().await, vec![p3]);
    assert_eq!((e.tickets().await, e.messages().await), (1, 1));

    // What stays of the deleted mails says nothing about them.
    let kept: Vec<String> = sqlx::query_scalar("SELECT key_hash FROM deleted_mails").fetch_all(&e.pool).await.unwrap();
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().all(|k| k.len() == 64 && !k.contains("customer")), "{kept:?}");

    // The server renumbers: everything is read again, nothing comes back.
    e.fake.reset_uid_validity("support");
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!((r.created, r.appended, r.duplicates, r.dropped), (0, 0, 1, 3));
    assert_eq!((e.tickets().await, e.messages().await), (1, 1));
    assert_eq!(raw_mails().await.len(), 1);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn refused_login_pauses_the_mailbox_until_fixed() {
    let e = env("reconnect").await;
    let mut i = input("track");
    i.imap_password = Some("wrong".into());
    let m = mailboxes::create(&e.pool, e.settings.secret_key.as_ref(), &i).await.unwrap();
    e.fake.deliver("support", "INBOX", &mail(1, ""));

    assert!(fetch_mailbox(&e.pool, &e.settings, m.id).await.is_err());
    let stored = tiny_crm::db::get_mailbox(&e.pool, m.id).await.unwrap();
    assert!(stored.needs_reconnect);
    assert!(!stored.last_error.is_empty());
    assert!(!stored.last_error.contains("wrong"), "the error never echoes the password");

    // Paused: no more login attempts (no lockout at the provider).
    let logins = e.fake.logins();
    assert!(matches!(fetch_mailbox(&e.pool, &e.settings, m.id).await, Err(FetchError::NeedsReconnect)));
    assert_eq!(e.fake.logins(), logins);

    // Saving the right password clears the flag and fetching works.
    i.imap_password = Some(PASSWORD.into());
    mailboxes::update(&e.pool, e.settings.secret_key.as_ref(), m.id, &i).await.unwrap();
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(r.created, 1);
    assert!(!tiny_crm::db::get_mailbox(&e.pool, m.id).await.unwrap().needs_reconnect);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn secrets_are_encrypted_and_never_shown() {
    let e = env("secrets").await;
    let m = e.mailbox("track").await;
    let enc: String =
        sqlx::query_scalar("SELECT imap_password_enc FROM mailboxes WHERE id = ?").bind(m.id).fetch_one(&e.pool).await.unwrap();
    assert!(enc.starts_with("v1:"), "{enc}");
    assert!(!enc.contains(PASSWORD));
    assert!(m.has_imap_password && !m.has_smtp_password);

    // A blank secret on update keeps the stored one.
    let mut i = input("track");
    i.imap_password = None;
    mailboxes::update(&e.pool, e.settings.secret_key.as_ref(), m.id, &i).await.unwrap();
    let after: String =
        sqlx::query_scalar("SELECT imap_password_enc FROM mailboxes WHERE id = ?").bind(m.id).fetch_one(&e.pool).await.unwrap();
    assert_eq!(after, enc);

    // Neither the API nor the web UI ever shows it.
    let auth = tiny_auth_client::AuthClient::disabled();
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), e.settings.clone(), auth).await.unwrap();
    let base = format!("http://{addr}");
    let c = reqwest::Client::new();
    for path in ["/api/v1/mailboxes", &format!("/api/v1/mailboxes/{}", m.id), "/mailboxes", &format!("/mailboxes/{}/edit", m.id)] {
        let res = c.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(res.status(), 200, "{path}");
        let body = res.text().await.unwrap();
        assert!(!body.contains(PASSWORD), "{path} leaks the password");
        assert!(!body.contains(&enc), "{path} leaks the ciphertext");
    }
    let json: serde_json::Value = c.get(format!("{base}/api/v1/mailboxes/{}", m.id)).send().await.unwrap().json().await.unwrap();
    assert_eq!(json["has_imap_password"], true);
    assert!(json.get("imap_password").is_none());
    assert!(json.get("imap_password_enc").is_none());

    // Without a key, nothing secret can be saved.
    let mut i = input("track");
    i.address = "other@example.com".into();
    assert!(matches!(mailboxes::create(&e.pool, None, &i).await, Err(mailboxes::SaveError::NoKey)));
    let _ = std::fs::remove_dir_all(&e.dir);
}

impl Env {
    /// The sealed value of a secret column, empty when there is none.
    async fn sealed(&self, id: i64, column: &str) -> String {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT {column} FROM mailboxes WHERE id = ?")))
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn update(&self, id: i64, i: &MailboxInput) -> Mailbox {
        mailboxes::update(&self.pool, self.settings.secret_key.as_ref(), id, i).await.unwrap()
    }
}

/// `input` without a password: what an edit that leaves it blank sends.
fn blank(change: impl FnOnce(&mut MailboxInput)) -> MailboxInput {
    let mut i = input("track");
    i.imap_password = None;
    change(&mut i);
    i
}

/// Whoever may edit a mailbox must not get its password by pointing it
/// at a server of their own (ADR 68, as for order sources).
#[tokio::test]
async fn a_stored_password_stays_with_its_server() {
    let e = env("password-server").await;
    let m = e.mailbox("track").await;
    let enc = e.sealed(m.id, "imap_password_enc").await;

    // The same server, also with another user or folder: kept.
    let after = e.update(m.id, &blank(|i| i.imap_user = "other".into())).await;
    assert_eq!(e.sealed(m.id, "imap_password_enc").await, enc);
    assert!(!after.needs_reconnect);
    e.update(m.id, &blank(|_| {})).await;

    // Another host without a new password: removed, and nothing logs in.
    let after = e.update(m.id, &blank(|i| i.imap_host = "127.0.0.1".into())).await;
    assert!(!after.has_imap_password);
    assert!(after.needs_reconnect && !after.last_error.is_empty());
    let logins = e.fake.logins();
    assert!(matches!(fetch_mailbox(&e.pool, &e.settings, m.id).await, Err(FetchError::NeedsReconnect)));
    assert_eq!(e.fake.logins(), logins);

    // Another host with a new password: the new one is stored.
    let mut moved = input("track");
    moved.imap_host = "127.0.0.2".into();
    let after = e.update(m.id, &moved).await;
    assert!(after.has_imap_password && !after.needs_reconnect);
    assert_eq!(after.imap_host, "127.0.0.2");

    // Another port or TLS mode is another server too.
    for change in [(|i: &mut MailboxInput| i.imap_port = Some(3144)) as fn(&mut MailboxInput), |i| i.imap_tls = "starttls".into()] {
        e.update(m.id, &input("track")).await;
        assert!(!e.update(m.id, &blank(change)).await.has_imap_password);
    }
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// SMTP logs in with the IMAP password while it has none of its own,
/// so the SMTP server counts as well.
#[tokio::test]
async fn the_smtp_server_gets_no_stored_password_either() {
    let e = env("password-smtp").await;
    let m = e.mailbox("track").await;

    // Another SMTP host would get the IMAP password.
    let after = e.update(m.id, &blank(|i| i.smtp_host = "127.0.0.1".into())).await;
    assert!(!after.has_imap_password && after.needs_reconnect);

    // A stored SMTP password is removed with its server, and the IMAP
    // one with it: SMTP would fall back to it.
    let mut both = input("track");
    both.smtp_password = Some("smtp-secret".into());
    e.update(m.id, &both).await;
    let kept = e.update(m.id, &blank(|_| {})).await;
    assert!(kept.has_imap_password && kept.has_smtp_password);
    let after = e.update(m.id, &blank(|i| i.smtp_port = Some(3026))).await;
    assert!(!after.has_smtp_password && !after.has_imap_password);

    // In two steps: a new SMTP server with its own password leaves the
    // IMAP password alone...
    e.update(m.id, &both).await;
    let after = e
        .update(
            m.id,
            &blank(|i| {
                i.smtp_host = "127.0.0.1".into();
                i.smtp_password = Some("theirs".into());
            }),
        )
        .await;
    assert!(after.has_imap_password && after.has_smtp_password && !after.needs_reconnect);
    // ...but dropping that password must not hand the IMAP one over.
    let after = e
        .update(
            m.id,
            &blank(|i| {
                i.smtp_host = "127.0.0.1".into();
                i.smtp_password = Some(String::new());
            }),
        )
        .await;
    assert!(!after.has_imap_password);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A password that was parked behind an OAuth login does not come back
/// at whatever server was set meanwhile.
#[tokio::test]
async fn a_password_does_not_survive_a_detour_over_oauth() {
    let e = env("password-detour").await;
    let m = e.mailbox("track").await;
    let oauth = blank(|i| {
        i.auth_kind = "oauth_google".into();
        i.oauth_client_id = "client-123".into();
        i.imap_host = "127.0.0.1".into();
    });
    assert!(e.update(m.id, &oauth).await.has_imap_password, "not sent anywhere, so it may stay");
    let after = e.update(m.id, &blank(|i| i.imap_host = "127.0.0.1".into())).await;
    assert!(!after.has_imap_password);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// An OAuth mailbox for `oauth_changes_need_a_new_connection`, connected.
async fn connected_oauth_mailbox(e: &Env) -> Mailbox {
    let i = MailboxInput {
        name: "Google".into(),
        address: "helpdesk@customer-org.test".into(),
        enabled: true,
        auth_kind: "oauth_google".into(),
        imap_tls: "tls".into(),
        imap_folder: "INBOX".into(),
        after_import: "track".into(),
        move_folder: "Tickets/Imported".into(),
        smtp_tls: "starttls".into(),
        oauth_client_id: "client-123".into(),
        oauth_client_secret: Some("client-secret-xyz".into()),
        ..Default::default()
    };
    let m = mailboxes::create(&e.pool, e.settings.secret_key.as_ref(), &i).await.unwrap();
    e.connect(&m).await
}

impl Env {
    async fn connect(&self, m: &Mailbox) -> Mailbox {
        let url = oauth_flow::start(&self.settings, m, "admin@example.com").unwrap();
        let state = url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
        oauth_flow::finish(&self.pool, &self.settings, &state, "code", "admin@example.com").await.unwrap();
        let m = self.mailbox_row(m.id).await;
        assert!(m.oauth_connected);
        m
    }
}

/// The OAuth connection belongs to the provider's servers and to one
/// app: with other servers the access token would go to them.
#[tokio::test]
async fn oauth_changes_need_a_new_connection() {
    let mut e = env("oauth-server").await;
    let token_url = fake_token_endpoint().await;
    e.settings.oauth_endpoints = Some(("https://accounts.example.test/authorize".into(), token_url));
    let m = connected_oauth_mailbox(&e).await;

    // Saving without a change keeps the connection.
    let same = mailboxes::input_from(&m);
    let after = e.update(m.id, &same).await;
    assert!(after.oauth_connected && !after.needs_reconnect);
    assert_eq!(after.oauth_account, "helpdesk@customer-org.test");

    // Another IMAP host: disconnected, and the access token that is
    // still in memory is not used either.
    let mut moved = same.clone();
    moved.imap_host = "imap.evil.example".into();
    let after = e.update(m.id, &moved).await;
    assert!(!after.oauth_connected && after.needs_reconnect);
    assert_eq!(after.oauth_account, "");
    assert!(after.has_oauth_client_secret, "the token endpoint is the same");
    let login = tiny_crm::mail::logins::login_for(&e.pool, &e.settings, &after).await;
    assert!(matches!(login, Err(tiny_crm::mail::logins::LoginError::NotConnected)));

    // The same for the SMTP host, the client id and the tenant.
    let changes: [fn(&mut MailboxInput); 3] =
        [|i| i.smtp_host = "smtp.evil.example".into(), |i| i.oauth_client_id = "client-456".into(), |i| i.oauth_tenant = "other".into()];
    for change in changes {
        let m = e.connect(&e.update(m.id, &same).await).await;
        let mut changed = same.clone();
        change(&mut changed);
        assert!(!e.update(m.id, &changed).await.oauth_connected);
    }

    // Another provider has another token endpoint: the client secret
    // goes too, unless a new one comes along.
    let m = e.connect(&e.update(m.id, &same).await).await;
    let mut other = same.clone();
    other.auth_kind = "oauth_microsoft".into();
    other.oauth_client_secret = Some("their-secret".into());
    let after = e.update(m.id, &other).await;
    assert!(!after.oauth_connected && after.has_oauth_client_secret);
    let after = e.update(m.id, &same).await;
    assert!(!after.has_oauth_client_secret);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn mailbox_admin_is_admin_only() {
    let e = env("admin-only").await;
    let m = e.mailbox("track").await;
    // Auth enabled; the stack secret is trusted for data, not an admin.
    let auth = tiny_auth_client::AuthClient::new("http://127.0.0.1:1", "http://127.0.0.1:1").with_stack_secret("stack-secret-for-tests");
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), e.settings.clone(), auth).await.unwrap();
    let base = format!("http://{addr}");
    let c = reqwest::Client::new();
    let bearer = "Bearer stack-secret-for-tests";
    for path in ["/api/v1/mailboxes".to_string(), format!("/api/v1/mailboxes/{}", m.id), "/mailboxes".to_string()] {
        let res = c.get(format!("{base}{path}")).header("authorization", bearer).send().await.unwrap();
        assert_eq!(res.status(), 403, "{path}");
    }
    for path in [format!("/api/v1/mailboxes/{}/fetch", m.id), format!("/mailboxes/{}/fetch", m.id), format!("/mailboxes/{}/delete", m.id)] {
        let res = c.post(format!("{base}{path}")).header("authorization", bearer).send().await.unwrap();
        assert_eq!(res.status(), 403, "{path}");
    }
    // Reading tickets stays allowed for the stack.
    let res = c.get(format!("{base}/api/v1/tickets")).header("authorization", bearer).send().await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(tiny_crm::db::list_mailboxes(&e.pool).await.unwrap().len(), 1, "nothing was deleted");
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn api_creates_validates_fetches_and_filters() {
    let e = env("api").await;
    let auth = tiny_auth_client::AuthClient::disabled();
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), e.settings.clone(), auth).await.unwrap();
    let base = format!("http://{addr}");
    let c = reqwest::Client::new();

    // Plaintext to a remote host is refused with a code.
    let mut bad = serde_json::to_value(input("track")).unwrap();
    bad["imap_host"] = "imap.example.com".into();
    let res = c.post(format!("{base}/api/v1/mailboxes")).json(&bad).send().await.unwrap();
    assert_eq!(res.status(), 400);
    let err: serde_json::Value = res.json().await.unwrap();
    assert_eq!(err["code"], "mailbox-plaintext-remote");

    let res = c.post(format!("{base}/api/v1/mailboxes")).json(&input("track")).send().await.unwrap();
    assert_eq!(res.status(), 200);
    let m: Mailbox = res.json().await.unwrap();
    let dup = c.post(format!("{base}/api/v1/mailboxes")).json(&input("track")).send().await.unwrap();
    let err: serde_json::Value = dup.json().await.unwrap();
    assert_eq!(err["code"], "mailbox-address-taken");

    e.fake.deliver("support", "INBOX", &mail(1, ""));
    let r: serde_json::Value = c.post(format!("{base}/api/v1/mailboxes/{}/fetch", m.id)).send().await.unwrap().json().await.unwrap();
    assert_eq!(r["created"], 1);
    let t: serde_json::Value = c.post(format!("{base}/api/v1/mailboxes/{}/test", m.id)).send().await.unwrap().json().await.unwrap();
    assert_eq!(t["imap_ok"], true);
    assert_eq!(t["imap_messages"], 1);

    // A manual ticket has no mailbox; the filter tells them apart.
    sqlx::query("INSERT INTO contacts (name, email) VALUES ('Manual', 'manual@example.com')").execute(&e.pool).await.unwrap();
    sqlx::query(
        "INSERT INTO tickets (contact_id, subject) VALUES ((SELECT id FROM contacts WHERE email = 'manual@example.com'), 'Phone call')",
    )
    .execute(&e.pool)
    .await
    .unwrap();
    let count = |q: &str| {
        let url = format!("{base}/api/v1/tickets{q}");
        let c = c.clone();
        async move { c.get(url).send().await.unwrap().json::<Vec<serde_json::Value>>().await.unwrap().len() }
    };
    assert_eq!(count("").await, 2);
    assert_eq!(count(&format!("?mailbox={}", m.id)).await, 1);
    assert_eq!(count("?mailbox=none").await, 1);
    let res = c.get(format!("{base}/api/v1/tickets?mailbox=abc")).send().await.unwrap();
    assert_eq!(res.status(), 400);

    // The web list shows the tabs and filters the same way.
    let html = c.get(format!("{base}/tickets?mailbox=none")).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("suite-filter"));
    assert!(html.contains("Phone call") && !html.contains("Question 1"));

    let res = c.delete(format!("{base}/api/v1/mailboxes/{}", m.id)).send().await.unwrap();
    assert_eq!(res.status(), 204);
    assert_eq!(e.tickets().await, 2, "tickets stay when their mailbox goes");
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A local stand-in for the provider's token endpoint.
async fn fake_token_endpoint() -> String {
    use axum::routing::post;
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"email":"Helpdesk@Customer-Org.test"}"#);
    let body = serde_json::json!({
        "access_token": "access-token-1",
        "refresh_token": "refresh-token-1",
        "expires_in": 3600,
        "id_token": format!("e30.{claims}.sig"),
    });
    let app = axum::Router::new().route("/token", post(move || async move { axum::Json(body) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}/token")
}

#[tokio::test]
async fn oauth_connect_flow_stores_a_sealed_refresh_token() {
    let mut e = env("oauth").await;
    let token_url = fake_token_endpoint().await;
    e.settings.oauth_endpoints = Some(("https://accounts.example.test/authorize".into(), token_url));
    e.fake.add_account("helpdesk@customer-org.test", "access-token-1");

    let i = MailboxInput {
        name: "Google".into(),
        address: "helpdesk@customer-org.test".into(),
        enabled: true,
        auto_create_contacts: true,
        auth_kind: "oauth_google".into(),
        imap_tls: "tls".into(),
        imap_folder: "INBOX".into(),
        after_import: "track".into(),
        move_folder: "Tickets/Imported".into(),
        smtp_tls: "starttls".into(),
        oauth_client_id: "client-123".into(),
        oauth_client_secret: Some("client-secret-xyz".into()),
        ..Default::default()
    };
    i.validate().unwrap();
    let m = mailboxes::create(&e.pool, e.settings.secret_key.as_ref(), &i).await.unwrap();
    assert_eq!(m.imap_host, "imap.gmail.com", "provider presets fill empty hosts");
    assert!(!m.oauth_connected);

    let url = oauth_flow::start(&e.settings, &m, "admin@example.com").unwrap();
    assert!(url.starts_with("https://accounts.example.test/authorize?"));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("client_id=client-123"));
    assert!(!url.contains("client-secret-xyz"));
    let state = url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();

    // A different admin can't finish someone else's flow.
    assert!(oauth_flow::finish(&e.pool, &e.settings, &state, "code", "intruder@example.com").await.is_err());
    // ...and the state was used up by that attempt.
    assert!(oauth_flow::finish(&e.pool, &e.settings, &state, "code", "admin@example.com").await.is_err());

    let url = oauth_flow::start(&e.settings, &m, "admin@example.com").unwrap();
    let state = url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
    oauth_flow::finish(&e.pool, &e.settings, &state, "code", "admin@example.com").await.unwrap();
    assert!(oauth_flow::finish(&e.pool, &e.settings, &state, "code", "admin@example.com").await.is_err(), "single use");

    let m = tiny_crm::db::get_mailbox(&e.pool, m.id).await.unwrap();
    assert!(m.oauth_connected);
    assert_eq!(m.oauth_account, "helpdesk@customer-org.test");
    let enc: String =
        sqlx::query_scalar("SELECT oauth_refresh_token_enc FROM mailboxes WHERE id = ?").bind(m.id).fetch_one(&e.pool).await.unwrap();
    assert!(enc.starts_with("v1:") && !enc.contains("refresh-token-1"));

    // Fetching logs in with XOAUTH2 as the connected account.
    e.fake.deliver("helpdesk@customer-org.test", "INBOX", &mail(1, ""));
    let r = fetch_mailbox(&e.pool, &e.settings, m.id).await.unwrap();
    assert_eq!(r.created, 1);
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn startup_guard_refuses_a_missing_or_wrong_key() {
    let e = env("guard").await;
    assert!(startup_secret_guard(&e.pool, None).await.is_ok(), "nothing stored yet");
    e.mailbox("track").await;
    let key = e.settings.secret_key.as_ref();
    assert!(startup_secret_guard(&e.pool, key).await.is_ok());
    assert!(startup_secret_guard(&e.pool, None).await.is_err());
    let other = SecretKey::from_config("another-key-0123456789abcdef01234567").unwrap();
    assert!(startup_secret_guard(&e.pool, Some(&other)).await.is_err());
    let _ = std::fs::remove_dir_all(&e.dir);
}

#[tokio::test]
async fn mailbox_form_is_a_wizard_that_reopens_at_the_failing_step() {
    let e = env("wizard").await;
    let m = e.mailbox("track").await;
    let auth = tiny_auth_client::AuthClient::disabled();
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), e.settings.clone(), auth).await.unwrap();
    let base = format!("http://{addr}");
    let c = reqwest::Client::new();

    // New: a guided wizard (no free navigation), every step present,
    // the OAuth step only for OAuth logins.
    let body = c.get(format!("{base}/mailboxes/new")).send().await.unwrap().text().await.unwrap();
    assert!(body.contains("data-wizard "), "{body}");
    assert!(!body.contains("data-wizard-free"));
    for step in ["basics", "oauth", "imap", "smtp", "access"] {
        assert!(body.contains(&format!("id=\"mb-step-{step}\"")), "step {step}");
    }
    assert!(body.contains("data-wizard-if=\"auth_kind!=password\""));
    assert!(body.contains("data-wizard-next") && body.contains("data-wizard-submit"));

    // Edit: every step reachable.
    let body = c.get(format!("{base}/mailboxes/{}/edit", m.id)).send().await.unwrap().text().await.unwrap();
    assert!(body.contains("data-wizard-free"));

    // A server-side error reopens the wizard at the step it is about.
    let res = c
        .post(format!("{base}/mailboxes/new"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("name=Sales&address=sales%40example.com&auth_kind=password&imap_port=abc")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let body = res.text().await.unwrap();
    assert!(body.contains("data-wizard-free"));
    assert!(body.contains("data-wizard-start=\"mb-step-imap\""), "{body}");
    // …keeping what was typed, so the OAuth step doesn't vanish.
    let res = c
        .post(format!("{base}/mailboxes/new"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("name=Sales&address=sales%40example.com&auth_kind=oauth_google&imap_port=abc&imap_folder=Support")
        .send()
        .await
        .unwrap();
    let body = res.text().await.unwrap();
    assert!(body.contains("value=\"oauth_google\" selected"), "{body}");
    assert!(body.contains("value=\"Support\""));
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// A mailbox's servers are entered by people: an address inside the
/// server's own network is refused when saving, with a message, unless
/// the operator allows such addresses (`TINY_ALLOW_INTERNAL_HOSTS`).
#[tokio::test]
async fn servers_inside_the_own_network_are_refused_unless_allowed() {
    use tiny_core::net::InternalHosts;
    let e = env("internal-hosts").await;
    let auth = tiny_auth_client::AuthClient::disabled;
    let refusing = e.settings.clone().with_internal_hosts(InternalHosts::Refuse);
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), refusing, auth()).await.unwrap();
    let (allowing, _h) = tiny_crm::spawn_ephemeral_with_auth(e.pool.clone(), e.settings.clone(), auth()).await.unwrap();
    let c = reqwest::Client::new();
    // TLS, so that the rule about plaintext to remote hosts is not what answers.
    let with_hosts = |imap: &str, smtp: &str, address: &str| {
        let mut i = input("track");
        i.address = address.into();
        (i.imap_host, i.imap_tls) = (imap.into(), "tls".into());
        (i.smtp_host, i.smtp_tls) = (smtp.into(), "tls".into());
        i
    };

    // `localhost` is a name that resolves to loopback.
    for (n, host) in ["127.0.0.1", "10.0.0.5", "[::1]", "169.254.169.254", "localhost"].into_iter().enumerate() {
        for (imap, smtp) in [(host, "203.0.113.7"), ("203.0.113.7", host)] {
            let i = with_hosts(imap, smtp, "refused@example.com");
            let res = c.post(format!("http://{addr}/api/v1/mailboxes")).json(&i).send().await.unwrap();
            assert_eq!(res.status(), 400, "{imap} / {smtp}");
            let err: serde_json::Value = res.json().await.unwrap();
            assert_eq!(err["code"], "mailbox-host-internal", "{imap} / {smtp}");
            assert!(err["error"].as_str().unwrap_or_default().contains("inside the server's own network"), "{err}");
        }
        let i = with_hosts(host, host, &format!("allowed{n}@example.com"));
        let res = c.post(format!("http://{allowing}/api/v1/mailboxes")).json(&i).send().await.unwrap();
        assert_eq!(res.status(), 200, "{host} with the switch");
    }
    assert_eq!(e.tickets().await, 0);
    let saved = tiny_crm::db::list_mailboxes(&e.pool).await.unwrap();
    assert_eq!(saved.len(), 5, "only what the allowing instance took");

    // An existing mailbox can't be moved there either, and the form says why (here in German).
    let res = c.put(format!("http://{addr}/api/v1/mailboxes/{}", saved[0].id)).json(&with_hosts("10.0.0.5", "10.0.0.5", "x@example.com"));
    assert_eq!(res.send().await.unwrap().status(), 400);
    let page = c
        .post(format!("http://{addr}/mailboxes/new"))
        .header("accept-language", "de")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(
            "name=Intern&address=intern%40example.com&auth_kind=password&imap_host=169.254.169.254&imap_tls=tls\
             &imap_user=u&imap_password=p&smtp_host=169.254.169.254&smtp_tls=tls&imap_folder=INBOX\
             &after_import=track&move_folder=Tickets%2FImported&visibility=everyone&enabled=1",
        )
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(page.contains("169.254.169.254 ist eine Adresse im eigenen Netz des Servers"), "{page}");
    assert_eq!(tiny_crm::db::list_mailboxes(&e.pool).await.unwrap().len(), 5);

    // A server on the internet is fine without the switch.
    let res = c.post(format!("http://{addr}/api/v1/mailboxes")).json(&with_hosts("203.0.113.7", "203.0.113.7", "public@example.com"));
    assert_eq!(res.send().await.unwrap().status(), 200);
    let _ = std::fs::remove_dir_all(&e.dir);
}

/// The rule holds when connecting, whatever is stored: a mailbox saved
/// before the rule (or with the switch on) that points into the
/// server's own network is not connected to, and says why.
#[tokio::test]
async fn a_stored_internal_server_is_not_connected_to() {
    use tiny_core::net::InternalHosts;
    let e = env("internal-connect").await;
    // Something to reach: a connection here would be the failure.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let reached = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = reached.clone();
    tokio::spawn(async move {
        while listener.accept().await.is_ok() {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    });
    let mut i = input("track");
    (i.imap_port, i.smtp_port) = (Some(port as i64), Some(port as i64));
    let m = mailboxes::create(&e.pool, e.settings.secret_key.as_ref(), &i).await.unwrap();

    let settings = e.settings.clone().with_backend(tiny_crm::mail::real_backend(InternalHosts::Refuse));
    let err = fetch_mailbox(&e.pool, &settings, m.id).await.expect_err("localhost is refused");
    assert!(matches!(&err, FetchError::Mail(tiny_mail_core::MailError::Connect(_))), "{err:?}");
    assert!(err.to_string().contains("localhost is an address inside the server's own network"), "{err}");
    assert!(e.mailbox_row(m.id).await.last_error.contains("TINY_ALLOW_INTERNAL_HOSTS"), "the mailbox page shows it");
    // Sending is refused the same way.
    let smtp = tiny_mail_core::SmtpConfig {
        host: "127.0.0.1".into(),
        port,
        tls: tiny_mail_core::SmtpTls::None,
        auth: tiny_mail_core::SmtpAuth::None,
    };
    let err = settings.backend.check_smtp(&smtp).await.expect_err("127.0.0.1 is refused");
    assert!(err.to_string().contains("inside the server's own network"), "{err}");
    assert!(!reached.load(std::sync::atomic::Ordering::SeqCst), "no connection was made");

    // With the switch the connection is made (and fails later: nothing speaks IMAP there).
    let settings = e.settings.clone().with_backend(tiny_crm::mail::real_backend(InternalHosts::Allow));
    let err = fetch_mailbox(&e.pool, &settings, m.id).await.expect_err("no IMAP server there");
    assert!(!err.to_string().contains("own network"), "{err}");
    assert!(reached.load(std::sync::atomic::Ordering::SeqCst));
    let _ = std::fs::remove_dir_all(&e.dir);
}
