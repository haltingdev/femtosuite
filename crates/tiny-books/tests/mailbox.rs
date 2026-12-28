//! Receipts by mail (ADR 104) with a fake mail server and a real
//! tiny-files. What matters most: no mail is lost, none counts twice, and
//! a stranger who knows the address gets nowhere.

use axum::http::{HeaderMap, StatusCode};
use serde_json::{json, Value};
use tiny_books::mailbox::{self, Round};
use tiny_books::reading::Reading;
use tiny_books::AppState;
use tiny_books_client::api::*;
use tiny_books_client::TinyBooksClient;
use tiny_mail_core::FakeBackend;

/// Holds `books.receipts.manage`.
const MARA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const STACK: &str = "test-stack-secret-0123456789-0123456789";
const SECRET: &str = "0123456789abcdef0123456789abcdef-test";
const BOX: &str = "receipts@example.com";
const PASSWORD: &str = "made-up-password-1";

async fn listen() -> (tokio::net::TcpListener, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (listener, url)
}

async fn fake_auth() -> String {
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, caps) = match token {
            MARA => (2, vec!["books.receipts.manage"]),
            OLE => (3, vec![]),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"), "role": "member",
            "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let (listener, url) = listen().await;
    let app = axum::Router::new().route("/api/v1/session", axum::routing::get(session));
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

async fn pool(name: &str, app: &str, migrator: sqlx::migrate::Migrator) -> sqlx::SqlitePool {
    let db = std::env::temp_dir().join(format!("tiny-books-mailbox-{name}-{app}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), migrator).await.unwrap()
}

struct World {
    base: String,
    http: reqwest::Client,
    state: AppState,
    mail: FakeBackend,
}

impl World {
    async fn start(name: &str) -> World {
        let auth_url = fake_auth().await;
        let auth = || tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK);
        let (books, base) = listen().await;
        let blobs = std::env::temp_dir().join(format!("tiny-books-mailbox-{name}-{}-blobs", std::process::id()));
        let _ = std::fs::remove_dir_all(&blobs);
        let store = tiny_files::BlobStore::local(&blobs).unwrap();
        let files_pool = pool(name, "files", tiny_files::migrator()).await;
        let mut files = tiny_files::AppState::new(files_pool, store, tiny_files::Limits::with_max_bytes(1_000_000));
        files.records = tiny_files::access::Records::default().with_app("books", &base);
        let (addr, _) = tiny_files::spawn_ephemeral_with_auth(files, auth()).await.unwrap();
        let mail = FakeBackend::new();
        mail.add_account(BOX, PASSWORD);
        let books_pool = pool(name, "books", tiny_books::migrator()).await;
        let state = AppState::new(books_pool, &format!("http://{addr}"), "http://127.0.0.1:9", Some(STACK.to_string()))
            .with_reading(Reading::for_tests(SECRET, "http://127.0.0.1:9").unwrap())
            .with_mail(std::sync::Arc::new(mail.clone()));
        tiny_books::serve_on(books, tiny_books::app_with_auth(state.clone(), auth())).unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        World { base, http, state, mail }
    }

    async fn ready(name: &str) -> World {
        let w = World::start(name).await;
        assert_eq!(w.set_up(&[]).await.0, 303);
        w
    }

    /// The same data, but nothing can be stored in tiny-files.
    fn without_files(&self) -> AppState {
        AppState::new(self.state.pool.clone(), "http://127.0.0.1:9", "http://127.0.0.1:9", Some(STACK.to_string()))
            .with_reading(Reading::for_tests(SECRET, "http://127.0.0.1:9").unwrap())
            .with_mail(std::sync::Arc::new(self.mail.clone()))
    }

    fn api(&self, token: &str) -> TinyBooksClient {
        TinyBooksClient::new(&self.base).with_token(token)
    }

    async fn page(&self, token: &str, path: &str) -> String {
        let r = self.http.get(format!("{}{path}", self.base)).bearer_auth(token).header("accept-language", "en").send().await.unwrap();
        assert_eq!(r.status(), 200, "{path}");
        r.text().await.unwrap()
    }

    async fn post(&self, token: &str, path: &str, form: &[(&str, &str)]) -> (u16, String) {
        let r = self.http.post(format!("{}{path}", self.base)).bearer_auth(token).header("accept-language", "en").form(form);
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn set_up(&self, fields: &[(&str, &str)]) -> (u16, String) {
        let mut form = vec![("address", BOX), ("host", "127.0.0.1"), ("tls", "tls"), ("password", PASSWORD)];
        form.retain(|(k, _)| !fields.iter().any(|(f, _)| f == k));
        form.extend_from_slice(fields);
        self.post(MARA, "/settings/mailbox", &form).await
    }

    fn deliver(&self, raw: &[u8]) {
        self.mail.deliver(BOX, "INBOX", raw);
    }

    /// How many receipts a round brought, or why it didn't work.
    async fn fetch(&self) -> Result<Round, String> {
        fetch(&self.state).await
    }

    async fn receipts(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM receipts").fetch_one(&self.state.pool).await.unwrap()
    }

    async fn sql(&self, sql: &'static str) {
        sqlx::query(sql).execute(&self.state.pool).await.unwrap();
    }
}

async fn fetch(state: &AppState) -> Result<Round, String> {
    mailbox::fetch(state).await.map_err(|e| match e {
        tiny_core::error::AppError::ConflictCode { code, .. } => code,
        other => panic!("{other:?}"),
    })
}

fn receipts(receipts: usize, mails: usize) -> Result<Round, String> {
    Ok(Round { receipts, mails, more: false })
}

/// A PDF unlike the others; what is in it doesn't matter here.
fn pdf(n: u32) -> Vec<u8> {
    format!("%PDF-1.4\n% {n}\n").into_bytes()
}

fn mail(subject: &str, date: &str, files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    use base64::Engine;
    let mut out = format!(
        "From: \"Shop\" <billing@shop.example>\r\nTo: {BOX}\r\nSubject: {subject}\r\nDate: {date}\r\nMessage-ID: <always@shop.example>\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHello.\r\n"
    );
    for (name, content) in files {
        let content = base64::engine::general_purpose::STANDARD.encode(content);
        out.push_str(&format!(
            "--b\r\nContent-Type: application/octet-stream; name=\"{name}\"\r\nContent-Disposition: attachment\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n{content}\r\n"
        ));
    }
    out.push_str("--b--\r\n");
    out.into_bytes()
}

const LATER: &str = "Thu, 01 Jan 2099 10:00:00 +0000";
const BEFORE: &str = "Mon, 05 Jan 2026 10:00:00 +0000";

#[tokio::test]
async fn attachments_become_receipts_of_nobody() {
    let w = World::start("become").await;
    w.deliver(&mail("Old", BEFORE, &[("old.pdf", pdf(0))]));
    assert_eq!(w.set_up(&[]).await.0, 303);
    assert_eq!(w.fetch().await, receipts(0, 0), "what was there before stays there");

    let invoice = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/standard.pdf")).unwrap();
    // The same Message-ID twice, as some shops do.
    w.deliver(&mail("Your <b>invoice</b>", LATER, &[("invoice.pdf", invoice), ("terms.docx", b"PK\x03\x04".to_vec())]));
    w.deliver(&mail("Two more", LATER, &[("a.pdf", pdf(1)), ("b.pdf", pdf(2))]));
    w.deliver(&mail("Newsletter", LATER, &[]));
    assert_eq!(w.fetch().await, receipts(3, 3));
    assert_eq!(w.fetch().await, receipts(0, 0));
    assert_eq!(w.receipts().await, 3);
    assert!(w.mail.folder(BOX, "INBOX").iter().skip(1).all(|(_, seen)| *seen));

    let id: i64 = sqlx::query_scalar("SELECT id FROM receipts WHERE file_name = 'invoice.pdf'").fetch_one(&w.state.pool).await.unwrap();
    let r = w.api(MARA).get(id).await.unwrap();
    assert_eq!(
        (r.uploaded_by.as_str(), r.uploaded_by_id, r.source.as_str(), r.state.as_str()),
        ("billing@shop.example", None, "mail", STATE_INBOX)
    );
    assert!(r.total_cents.is_some(), "the app reads an e-invoice itself");
    let html = w.page(MARA, &format!("/receipts/{id}")).await;
    assert!(html.contains("nobody has verified the sender") && html.contains("Your &lt;b&gt;invoice"), "{html}");
    let file = w.http.get(format!("{}/receipts/{id}/file", w.base)).bearer_auth(MARA).send().await.unwrap();
    assert_eq!(file.status(), 200);

    // Not for people who only see their own.
    let get = async |path: String| w.http.get(format!("{}{path}", w.base)).bearer_auth(OLE).send().await.unwrap().status().as_u16();
    assert_eq!(get(format!("/receipts/{id}")).await, 404);
    assert_eq!(get(format!("/receipts/{id}/file")).await, 404);
    assert_eq!(get("/settings/mailbox".into()).await, 403);
    assert!(!w.page(OLE, "/").await.contains(BOX));
    assert!(w.page(MARA, "/").await.contains(BOX));

    let html = w.page(MARA, "/settings/mailbox").await;
    assert!(html.contains("No receipt attached") && html.contains("Newsletter") && html.contains("2 receipts"), "{html}");
}

#[tokio::test]
async fn the_setup_is_tried_and_the_password_stays_where_it_belongs() {
    let w = World::start("setup").await;
    for (field, says) in [
        (("password", "wrong"), "doesn&#x27;t accept the user name"),
        (("folder", "Nowhere"), "folder"),
        (("address", "nobody"), "valid mail address"),
        (("port", "0"), "between 1 and 65535"),
        (("host", "a/b"), "belong there"),
        (("tls", "ssl3"), "belong there"),
        (("password", ""), "enter the password"),
    ] {
        let (status, html) = w.set_up(&[field]).await;
        assert!(status == 422 && html.contains(says), "{field:?} {status} {html}");
        assert!(!html.contains(PASSWORD));
    }
    for path in ["/settings/mailbox", "/settings/mailbox/switch", "/settings/mailbox/fetch", "/settings/mailbox/remove"] {
        assert_eq!(w.post(OLE, path, &[("enabled", "true"), ("address", BOX)]).await.0, 403, "{path}");
    }
    assert_eq!(w.set_up(&[]).await.0, 303);
    assert!(!w.page(MARA, "/settings/mailbox").await.contains(PASSWORD));
    let sealed: String = sqlx::query_scalar("SELECT password_sealed FROM mailbox").fetch_one(&w.state.pool).await.unwrap();
    assert!(!sealed.contains(PASSWORD));

    // Kept for the same login, but never sent to another server, nor
    // without encryption.
    assert_eq!(w.set_up(&[("password", ""), ("address", "bills@example.com"), ("username", BOX)]).await.0, 303);
    for elsewhere in [("host", "127.0.0.2"), ("tls", "none"), ("username", "other"), ("port", "1993")] {
        let (status, html) = w.set_up(&[("password", ""), elsewhere]).await;
        assert!(status == 422 && html.contains("enter the password"), "{elsewhere:?}");
    }

    // Another secret can't open it, and the app says so when it starts.
    mailbox::startup_check(&w.state).await.unwrap();
    let other = w.state.clone().with_reading(Reading::for_tests("another-secret-0123456789abcdef0123", "http://127.0.0.1:9").unwrap());
    assert!(mailbox::startup_check(&other).await.unwrap_err().contains("TINY_BOOKS_SECRET_KEY"));

    assert_eq!(w.post(MARA, "/settings/mailbox/remove", &[]).await.0, 303);
    assert_eq!(w.fetch().await, Err("mail-off".into()));
}

/// While something is in the way, mail waits and nothing doubles.
#[tokio::test]
async fn nothing_is_lost_or_doubled() {
    let w = World::ready("safe").await;
    w.deliver(&mail("One", LATER, &[("a.pdf", pdf(1)), ("b.pdf", pdf(2))]));
    assert_eq!(fetch(&w.without_files()).await, Err("mail-problem-files".into()));
    assert!(w.page(MARA, "/settings/mailbox").await.contains("file storage can&#x27;t be reached"));
    assert_eq!(w.receipts().await, 0);
    assert_eq!(w.fetch().await, receipts(2, 1));
    assert!(!w.page(MARA, "/settings/mailbox").await.contains("can&#x27;t be reached"));

    // The process ended in the middle of the mail.
    w.sql("DELETE FROM receipts WHERE file_name = 'b.pdf'").await;
    w.sql("UPDATE mails SET outcome = 'open'").await;
    w.sql("UPDATE mailbox SET last_uid = 0").await;
    assert_eq!(w.fetch().await, receipts(2, 1));
    assert_eq!(w.receipts().await, 2);

    // Paused: it waits.
    assert_eq!(w.post(MARA, "/settings/mailbox/switch", &[("enabled", "false")]).await.0, 303);
    w.deliver(&mail("Two", LATER, &[("c.pdf", pdf(3))]));
    assert_eq!(w.fetch().await, Err("mail-off".into()));
    assert!(!w.page(MARA, "/").await.contains(BOX));
    assert_eq!(w.post(MARA, "/settings/mailbox/switch", &[("enabled", "true")]).await.0, 303);
    let (status, _) = w.post(MARA, "/settings/mailbox/fetch", &[]).await;
    assert_eq!((status, w.receipts().await), (303, 3));
}

/// After the server renumbered its mails, the date tells what is old.
#[tokio::test]
async fn a_renumbered_mailbox_brings_nothing_back() {
    let w = World::start("renumbered").await;
    w.deliver(&mail("Old", BEFORE, &[("old.pdf", pdf(0))]));
    assert_eq!(w.set_up(&[]).await.0, 303);
    w.deliver(&mail("One", LATER, &[("a.pdf", pdf(1))]));
    assert_eq!(w.fetch().await, receipts(1, 1));
    w.deliver(&mail("Two", LATER, &[("b.pdf", pdf(2))]));
    w.mail.reset_uid_validity(BOX);
    assert_eq!(w.fetch().await, receipts(1, 1));
    // From now on a wrong date doesn't matter again.
    w.deliver(&mail("Three", BEFORE, &[("c.pdf", pdf(3))]));
    assert_eq!(w.fetch().await, receipts(1, 1));
    assert_eq!(w.receipts().await, 3);
}

#[tokio::test]
async fn a_refused_password_is_tried_once() {
    let w = World::ready("refused").await;
    w.mail.add_account(BOX, "changed");
    assert_eq!(w.fetch().await, Err("mail-problem-login".into()));
    let logins = w.mail.logins();
    assert_eq!(w.fetch().await, Err("mail-problem-login".into()));
    assert_eq!(w.mail.logins(), logins);
    assert!(w.page(MARA, "/settings/mailbox").await.contains("Nothing more is fetched"));
    assert_eq!(w.set_up(&[("password", "changed")]).await.0, 303);
    w.deliver(&mail("One", LATER, &[("a.pdf", pdf(1))]));
    assert_eq!(w.fetch().await, receipts(1, 1));
}

/// Someone floods the address: the rest waits until the next day.
#[tokio::test]
async fn a_flood_stops_at_the_limit_of_the_day() {
    let w = World::ready("flood").await;
    w.sql(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 199)
         INSERT INTO receipts (file_name, content_type, currency, uploaded_by, source) SELECT 'x', 'application/pdf', 'EUR', 'x', 'mail' FROM n",
    )
    .await;
    // One mail doesn't bring any number of files either.
    let many: Vec<_> = (0..30).map(|n| ("x.pdf", pdf(n))).collect();
    w.deliver(&mail("Many", LATER, &many));
    w.deliver(&mail("One more", LATER, &[("a.pdf", pdf(100))]));
    assert_eq!(w.fetch().await, receipts(20, 1));
    assert!(w.page(MARA, "/settings/mailbox").await.contains("misusing the address"));
    assert_eq!(w.fetch().await, Err("mail-limit".into()));
    w.sql("UPDATE receipts SET created_at = '2026-01-01T00:00:00.000Z'").await;
    assert_eq!(w.fetch().await, receipts(1, 1));
}

/// One file that never works doesn't hold up the others for good.
#[tokio::test]
async fn a_file_that_never_works_is_given_up() {
    let w = World::ready("stuck").await;
    let too_large = [pdf(1), vec![b' '; 1_100_000]].concat();
    w.deliver(&mail("Stuck", LATER, &[("a.pdf", pdf(2)), ("large.pdf", too_large), ("b.pdf", pdf(3))]));
    w.deliver(&mail("Next", LATER, &[("c.pdf", pdf(4))]));
    for _ in 0..2 {
        assert_eq!(w.fetch().await, Err("mail-problem-mail".into()));
    }
    assert_eq!(w.fetch().await, receipts(3, 2));
    assert_eq!(w.receipts().await, 3);
    assert!(w.page(MARA, "/settings/mailbox").await.contains("Not everything could be taken in"));
}
