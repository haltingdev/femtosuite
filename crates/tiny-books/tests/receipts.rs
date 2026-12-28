//! Receipts end to end (ADR 85, ADR 86), with a real tiny-files next to
//! tiny-books: the two ask each other, one to store and lock originals,
//! the other for who may see them. Only tiny-auth is a fake.

use axum::http::{HeaderMap, StatusCode};
use serde_json::{json, Value};
use tiny_books::AppState;
use tiny_books_client::api::*;
use tiny_books_client::TinyBooksClient;
use tiny_core::http::ApiError;
use tiny_files::access::Records;
use tiny_files::{BlobStore, Limits};
use tiny_files_client::TinyFilesClient;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Holds `books.receipts.manage` through a group.
const MARA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const IDA: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
/// A guest in the group "Tax adviser" (7), which the settings can let in.
const ADVISER: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
const STACK: &str = "test-stack-secret-0123456789-0123456789";

async fn listen() -> (tokio::net::TcpListener, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    (listener, url)
}

async fn fake_auth() -> String {
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, caps) = match token {
            ADMIN => (1, "admin", vec![]),
            MARA => (2, "member", vec!["books.receipts.manage"]),
            OLE => (3, "member", vec![]),
            GUEST => (4, "guest", vec![]),
            IDA => (5, "member", vec![]),
            ADVISER => (6, "guest", vec![]),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        let groups = if token == ADVISER { json!([7]) } else { json!([]) };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"), "role": role,
            "created_at": "2026-01-01T00:00:00Z", "groups": groups, "capabilities": caps}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    async fn groups() -> axum::Json<Value> {
        axum::Json(json!([{"id": 7, "name": "Tax adviser"}, {"id": 8, "name": "Customers"}]))
    }
    let (listener, url) = listen().await;
    let app = axum::Router::new().route("/api/v1/session", axum::routing::get(session)).route("/api/v1/groups", axum::routing::get(groups));
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

struct World {
    base: String,
    files_url: String,
    files: Option<tokio::task::JoinHandle<()>>,
    http: reqwest::Client,
    state: AppState,
}

async fn pool(name: &str, app: &str, migrator: sqlx::migrate::Migrator) -> sqlx::SqlitePool {
    let db = std::env::temp_dir().join(format!("tiny-books-{name}-{app}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), migrator).await.unwrap()
}

impl World {
    async fn start(name: &str) -> World {
        let auth_url = fake_auth().await;
        let auth = || tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK);
        let (books_listener, base) = listen().await;

        let blobs = std::env::temp_dir().join(format!("tiny-books-{name}-{}-blobs", std::process::id()));
        let _ = std::fs::remove_dir_all(&blobs);
        let files_pool = pool(name, "files", tiny_files::migrator()).await;
        let mut files = tiny_files::AppState::new(files_pool, BlobStore::local(&blobs).unwrap(), Limits::with_max_bytes(1_000_000));
        files.records = Records::default().with_app("books", &base);
        let (addr, handle) = tiny_files::spawn_ephemeral_with_auth(files, auth()).await.unwrap();
        let files_url = format!("http://{addr}");

        // Nobody listens on port 9: no tiny-projects here.
        let state =
            AppState::new(pool(name, "books", tiny_books::migrator()).await, &files_url, "http://127.0.0.1:9", Some(STACK.to_string()));
        tiny_books::serve_on(books_listener, tiny_books::app_with_auth(state.clone(), auth())).unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        World { base, files_url, files: Some(handle), http, state }
    }

    fn api(&self, token: &str) -> TinyBooksClient {
        TinyBooksClient::new(&self.base).with_token(token)
    }

    fn files(&self, token: &str) -> TinyFilesClient {
        TinyFilesClient::new(&self.files_url).with_token(token)
    }

    async fn stop_files(&mut self) {
        let handle = self.files.take().unwrap();
        handle.abort();
        let _ = handle.await;
    }

    async fn hand_in(&self, token: &str, name: &str, content: &str) -> Receipt {
        let up = self.api(token).upload(vec![(name.into(), content.into())]).await.unwrap();
        assert!(up.refused.is_empty());
        up.receipts.into_iter().next().unwrap()
    }

    /// Handed in by Ole, typed in and checked by Mara.
    async fn checked(&self, name: &str, supplier: &str, date: &str) -> Receipt {
        let r = self.hand_in(OLE, name, &pdf(name)).await;
        let input = ReceiptInput { receipt_date: Some(date.into()), ..details(&r, supplier, name) };
        let r = self.api(MARA).update(r.id, &input).await.unwrap();
        self.api(MARA).check(r.id, r.revision).await.unwrap()
    }

    /// The names in a handover's ZIP, and its lists.
    async fn zip(&self, token: &str, id: i64) -> (Vec<String>, std::collections::HashMap<String, String>) {
        use std::io::Read;
        let bytes = self.api(token).handover_zip(id).await.unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let (mut names, mut texts) = (Vec::new(), std::collections::HashMap::new());
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut content = Vec::new();
            f.read_to_end(&mut content).unwrap();
            names.push(f.name().unwrap().to_string());
            texts.insert(f.name().unwrap().to_string(), String::from_utf8_lossy(&content).into_owned());
        }
        (names, texts)
    }

    async fn page(&self, token: &str, path: &str, lang: &str) -> (u16, String) {
        let req = self.http.get(format!("{}{path}", self.base)).bearer_auth(token).header("accept-language", lang);
        let r = req.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// Status, where it leads, and the page.
    async fn post(&self, token: &str, path: &str, form: &[(&str, &str)]) -> (u16, String, String) {
        let req = self.http.post(format!("{}{path}", self.base)).bearer_auth(token).header("accept-language", "de").form(form);
        let r = req.send().await.unwrap();
        let to = r.headers().get("location").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        (r.status().as_u16(), to, r.text().await.unwrap())
    }

    async fn mcp(&self, token: &str, tool: &str, args: Value) -> String {
        let url = format!("{}/mcp", self.base);
        let post = |body: Value, session: Option<String>| {
            let mut req = self.http.post(&url).bearer_auth(token).header("accept", "application/json, text/event-stream").json(&body);
            if let Some(s) = session {
                req = req.header("mcp-session-id", s);
            }
            req.send()
        };
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "receipts-test", "version": "1"}}});
        let init = post(init, None).await.unwrap();
        assert!(init.status().is_success(), "initialize: {}", init.status());
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        let _ = init.text().await;
        let _ = post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await.unwrap();
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args}});
        post(call, session).await.unwrap().text().await.unwrap()
    }
}

fn pdf(text: &str) -> String {
    format!("%PDF-1.4\n{text}")
}

/// 119.00 at 19 %, complete.
fn details(r: &Receipt, supplier: &str, number: &str) -> ReceiptInput {
    ReceiptInput {
        revision: r.revision,
        supplier: supplier.into(),
        number: number.into(),
        receipt_date: Some("2027-03-01".into()),
        currency: "EUR".into(),
        total_cents: Some(11_900),
        tax_case: "standard".into(),
        taxes: vec![TaxLine { rate_bp: 1900, net_cents: 10_000, tax_cents: 1900, gross_cents: 11_900 }],
        ..Default::default()
    }
}

/// The status and code of a refusal.
fn refused<T: std::fmt::Debug>(r: Result<T, ApiError>) -> (u16, String) {
    match r.unwrap_err() {
        ApiError::Status { status, body } => {
            let body: Value = serde_json::from_str(&body).unwrap_or_default();
            (status, body["code"].as_str().unwrap_or_default().to_string())
        }
        other => panic!("{other:?}"),
    }
}

fn no(status: u16, code: &str) -> (u16, String) {
    (status, code.to_string())
}

#[tokio::test]
async fn members_see_only_what_they_handed_in() {
    let w = World::start("own").await;
    let mine = w.hand_in(OLE, "taxi.pdf", &pdf("taxi")).await;
    let r = w.api(OLE).update(mine.id, &details(&mine, "Geheimtaxi", "T-1")).await.unwrap();
    let (id, file) = (r.id, r.file_id.unwrap());

    for (token, sees) in [(OLE, true), (MARA, true), (ADMIN, true), (IDA, false)] {
        let api = w.api(token);
        assert_eq!(api.list(&ListParams::default()).await.unwrap().total, sees as i64);
        assert_eq!(api.get(id).await.is_ok(), sees);
        assert_eq!(api.download(id).await.is_ok(), sees);
        assert_eq!(api.events(id).await.is_ok(), sees);
        let search = tiny_core::search::SearchParams { q: "geheimtaxi".into(), ..Default::default() };
        assert_eq!(api.search(&search).await.unwrap().hits.len(), sees as usize);
        assert_eq!(w.mcp(token, "list_receipts", json!({})).await.contains("Geheimtaxi"), sees);
        assert_eq!(w.mcp(token, "get_receipt", json!({"id": id})).await.contains("Geheimtaxi"), sees);
        // The original, asked for in tiny-files itself.
        assert_eq!(w.files(token).get(file).await.is_ok(), sees);
        assert_eq!(w.files(token).download(file).await.is_ok(), sees);
        for path in ["/".to_string(), format!("/receipts/{id}")] {
            assert_eq!(w.page(token, &path, "en").await.1.contains("Geheimtaxi"), sees, "{path}");
        }
        assert_eq!(w.page(token, &format!("/receipts/{id}/file"), "en").await.0 == 200, sees);
    }

    // For someone else it isn't there, whatever they try.
    let ida = w.api(IDA);
    assert_eq!(refused(ida.update(id, &details(&r, "x", "x")).await).0, 404);
    assert_eq!(refused(ida.delete(id).await).0, 404);
    assert_eq!(refused(ida.add_payment(id, &NewPayment { paid_on: "2027-03-01".into(), amount_cents: 1 }).await).0, 404);
    assert_eq!(w.post(IDA, &format!("/receipts/{id}/delete"), &[]).await.0, 404);
    // A suspected duplicate would tell her about it too.
    let same = w.hand_in(IDA, "taxi.pdf", &pdf("taxi")).await;
    assert!(same.duplicates.is_empty());
    assert_eq!(w.api(MARA).get(same.id).await.unwrap().duplicates.len(), 1);

    // Checking, setting aside, reopening and categories are for managers.
    let ole = w.api(OLE);
    for result in [ole.check(id, r.revision).await, ole.set_aside(id, r.revision).await, ole.reopen(id, r.revision).await] {
        assert_eq!(refused(result).0, 403);
    }
    assert_eq!(refused(ole.create_category(&CategoryInput { name: "x".into(), archived: false }).await).0, 403);
    assert_eq!(w.page(OLE, "/settings", "en").await.0, 403);

    // Nobody else: guests, other apps, strangers.
    for (token, status) in [(GUEST, 403), (STACK, 403), ("wrong", 401)] {
        assert_eq!(refused(w.api(token).list(&ListParams::default()).await).0, status, "{token}");
        assert_eq!(refused(w.api(token).get(id).await).0, status, "{token}");
        assert_eq!(refused(w.api(token).upload(vec![("a.pdf".into(), pdf("a").into())]).await).0, status, "{token}");
    }
}

#[tokio::test]
async fn checking_locks_the_original_for_good() {
    let w = World::start("check").await;
    let mara = w.api(MARA);
    let r = w.hand_in(OLE, "invoice.pdf", &pdf("first")).await;
    let (id, file) = (r.id, r.file_id.unwrap());
    assert_eq!((r.state.as_str(), r.file_locked, r.uploaded_by_id), (STATE_INBOX, false, Some(3)));
    assert_eq!(refused(mara.check(id, r.revision).await), no(400, "supplier-required"));

    let r = w.api(OLE).update(id, &details(&r, "Müller", "RE-1")).await.unwrap();
    // Someone replaces the file after it was looked at.
    w.files(OLE).upload_version(file, pdf("second").into()).await.unwrap();
    assert_eq!(refused(mara.check(id, r.revision).await), no(409, "file-changed"));
    let now = mara.get(id).await.unwrap();
    assert!(now.sha256 != r.sha256 && now.revision > r.revision && now.state == STATE_INBOX);
    assert_eq!(refused(mara.check(id, r.revision).await), no(409, "receipt-changed"));

    let done = mara.check(id, now.revision).await.unwrap();
    assert_eq!((done.state.as_str(), done.file_locked), (STATE_CHECKED, true));
    assert_eq!(done.checked_by, "u2@example.com");
    let stays = |token: &'static str| {
        let files = w.files(token);
        async move {
            assert_eq!(refused(files.delete(file).await), no(409, "file-locked"));
            assert_eq!(refused(files.upload_version(file, b"x".to_vec()).await), no(409, "file-locked"));
        }
    };
    for token in [OLE, MARA, ADMIN] {
        stays(token).await;
        assert_eq!(refused(w.api(token).update(id, &details(&done, "Other", "RE-1")).await), no(409, "receipt-closed"));
        assert_eq!(refused(w.api(token).delete(id).await), no(409, "receipt-stays"));
    }

    // Reopened: the manager corrects it, the one who handed it in doesn't,
    // and neither it nor its original can go.
    let open = mara.reopen(id, done.revision).await.unwrap();
    assert_eq!((open.state.as_str(), open.file_locked, open.checked_at.is_none()), (STATE_INBOX, true, true));
    for token in [OLE, MARA, ADMIN] {
        stays(token).await;
        assert_eq!(refused(w.api(token).delete(id).await), no(409, "receipt-stays"));
    }
    assert_eq!(refused(w.api(OLE).update(id, &details(&open, "Other", "RE-1")).await), no(409, "receipt-closed"));
    let fixed = mara.update(id, &details(&open, "Müller GmbH", "RE-1")).await.unwrap();
    let again = mara.check(id, fixed.revision).await.unwrap();
    assert_eq!(again.state, STATE_CHECKED);

    let kinds: Vec<String> = mara.events(id).await.unwrap().into_iter().map(|e| e.kind).collect();
    assert_eq!(kinds, ["handed_in", "changed", "file_replaced", "checked", "reopened", "changed", "checked"]);

    // The database holds to it as well.
    let pool = &w.state.pool;
    for sql in [
        "DELETE FROM receipts",
        "UPDATE receipts SET file_locked_at = NULL",
        "UPDATE receipts SET sha256 = 'x'",
        "UPDATE receipt_events SET by = 'x'",
        "DELETE FROM receipt_events",
    ] {
        assert!(sqlx::query(sql).execute(pool).await.is_err(), "{sql}");
    }
}

#[tokio::test]
async fn what_was_never_checked_can_go() {
    let w = World::start("delete").await;
    let r = w.hand_in(OLE, "private.pdf", &pdf("private")).await;
    w.api(OLE).delete(r.id).await.unwrap();
    assert_eq!(refused(w.api(OLE).get(r.id).await).0, 404);
    assert_eq!(refused(w.files(OLE).download(r.file_id.unwrap()).await).0, 404);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM receipt_events").fetch_one(&w.state.pool).await.unwrap();
    assert_eq!(left, 0);

    // Set aside by a manager: theirs to delete, no longer the member's.
    let r = w.hand_in(OLE, "menu.pdf", &pdf("menu")).await;
    let aside = w.api(MARA).set_aside(r.id, r.revision).await.unwrap();
    assert_eq!(refused(w.api(OLE).delete(r.id).await), no(409, "receipt-closed"));
    assert_eq!(refused(w.api(MARA).check(r.id, aside.revision).await), no(409, "receipt-closed"));
    w.api(MARA).delete(r.id).await.unwrap();
}

#[tokio::test]
async fn every_file_is_taken_or_refused_on_its_own() {
    let w = World::start("upload").await;
    let files = vec![
        ("a.pdf".to_string(), pdf("a").into_bytes()),
        ("page.pdf".to_string(), b"<html><script>alert(1)</script>".to_vec()),
        ("empty.pdf".to_string(), Vec::new()),
        ("big.pdf".to_string(), [b"%PDF-".to_vec(), vec![b'x'; 1_000_001]].concat()),
        ("photo.png".to_string(), b"\x89PNG\r\n\x1a\n....".to_vec()),
        ("e.xml".to_string(), b"<?xml version=\"1.0\"?><Invoice/>".to_vec()),
    ];
    let up = w.api(OLE).upload(files).await.unwrap();
    let names: Vec<&str> = up.receipts.iter().map(|r| r.file_name.as_str()).collect();
    assert_eq!(names, ["a.pdf", "photo.png", "e.xml"]);
    let codes: Vec<(&str, &str)> = up.refused.iter().map(|r| (r.file_name.as_str(), r.code.as_str())).collect();
    // tiny-files takes at most 1 MB here, and its answer comes through.
    assert_eq!(codes, [("page.pdf", "file-type"), ("empty.pdf", "file-empty"), ("big.pdf", "file-too-large")]);
    assert_eq!(w.api(OLE).list(&ListParams::default()).await.unwrap().total, 3, "nothing half stored");
    assert_eq!(refused(w.api(OLE).upload(vec![("x.pdf".into(), b"no".to_vec())]).await), no(400, "file-type"));
    let form = reqwest::multipart::Form::new().text("other", "x");
    let r = w.http.post(format!("{}/api/v1/receipts", w.base)).bearer_auth(OLE).multipart(form).send().await.unwrap();
    assert!(r.status() == 400 && r.text().await.unwrap().contains("upload-no-file"));

    // How the originals come back: nothing in them runs, only we frame them.
    let get = |id: i64| w.http.get(format!("{}/receipts/{id}/file", w.base)).bearer_auth(OLE).send();
    let h = |r: &reqwest::Response, name: &str| r.headers().get(name).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
    let shown = get(up.receipts[0].id).await.unwrap();
    assert_eq!(h(&shown, "content-type"), "application/pdf");
    assert!(h(&shown, "content-security-policy").contains("default-src 'none'"));
    assert!(h(&shown, "content-security-policy").contains("frame-ancestors 'self'"));
    assert_eq!(h(&shown, "x-frame-options"), "SAMEORIGIN");
    assert_eq!(h(&shown, "x-content-type-options"), "nosniff");
    let xml = get(up.receipts[2].id).await.unwrap();
    assert!(h(&xml, "content-disposition").starts_with("attachment"));
    assert!(h(&xml, "content-security-policy").contains("sandbox"));
}

#[tokio::test]
async fn without_tiny_files() {
    let mut w = World::start("down").await;
    let r = w.hand_in(OLE, "a.pdf", &pdf("a")).await;
    let r = w.api(MARA).update(r.id, &details(&r, "Müller", "1")).await.unwrap();
    w.stop_files().await;
    assert_eq!(refused(w.api(OLE).upload(vec![("b.pdf".into(), pdf("b").into())]).await).0, 503);
    assert_eq!(refused(w.api(MARA).check(r.id, r.revision).await).0, 503);
    assert_eq!(refused(w.api(OLE).delete(r.id).await).0, 503);
    let now = w.api(MARA).get(r.id).await.unwrap();
    assert_eq!((now.state.as_str(), now.file_locked), (STATE_INBOX, false));
    assert_eq!(w.api(MARA).list(&ListParams::default()).await.unwrap().total, 1, "no receipt without its file");
    // The pages still work, and say what is wrong.
    assert_eq!(w.page(MARA, &format!("/receipts/{}", r.id), "en").await.0, 200);
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(pdf("b").into_bytes()).file_name("b.pdf"));
    let up = w.http.post(format!("{}/receipts", w.base)).bearer_auth(OLE).multipart(form).send().await.unwrap();
    assert_eq!(up.status(), 422);
    assert!(up.text().await.unwrap().contains("b.pdf: The originals are kept in the files app"));
    // Changing the details needs no file.
    assert!(w.api(MARA).update(r.id, &details(&now, "Meier", "1")).await.is_ok());
}

#[tokio::test]
async fn duplicates_are_pointed_out_not_refused() {
    let w = World::start("duplicates").await;
    let mara = w.api(MARA);
    let a = w.hand_in(MARA, "a.pdf", &pdf("a")).await;
    let a = mara.update(a.id, &details(&a, "Müller GmbH", "RE-2027/001")).await.unwrap();
    assert!(a.duplicates.is_empty());
    // The same details, written a little differently, in another file.
    let b = w.hand_in(MARA, "scan.pdf", &pdf("b")).await;
    let b = mara.update(b.id, &details(&b, "MÜLLER  gmbh", "RE 2027 001")).await.unwrap();
    let found: Vec<(i64, bool)> = b.duplicates.iter().map(|d| (d.id, d.same_file)).collect();
    assert_eq!(found, [(a.id, false)]);
    // The same file.
    let c = w.hand_in(MARA, "again.pdf", &pdf("a")).await;
    assert_eq!(c.duplicates.iter().map(|d| (d.id, d.same_file)).collect::<Vec<_>>(), [(a.id, true)]);
    // Another amount or no number is no duplicate; one set aside is none any more.
    let mut other = details(&b, "Müller GmbH", "RE-2027/001");
    (other.total_cents, other.taxes) = (Some(500), vec![]);
    assert!(mara.update(b.id, &other).await.unwrap().duplicates.is_empty());
    mara.set_aside(c.id, c.revision).await.unwrap();
    assert!(mara.get(a.id).await.unwrap().duplicates.is_empty());
    assert!(mara.check(a.id, a.revision).await.is_ok());
}

#[tokio::test]
async fn payments_and_filters() {
    let w = World::start("payments").await;
    let mara = w.api(MARA);
    let r = w.hand_in(OLE, "a.pdf", &pdf("a")).await;
    let r = w
        .api(OLE)
        .update(r.id, &ReceiptInput { paid_on_the_spot: true, category_id: Some(3), project_id: Some(9), ..details(&r, "Müller", "1") })
        .await
        .unwrap();
    assert_eq!((r.payment_state(), r.payments[0].paid_on.as_str(), r.project_id), ("paid", "2027-03-01", Some(9)));
    let r = mara.check(r.id, r.revision).await.unwrap();
    // After checking a manager records payments, the member doesn't.
    assert_eq!(refused(w.api(OLE).remove_payment(r.id, r.payments[0].id).await), no(409, "receipt-closed"));
    let r = mara.remove_payment(r.id, r.payments[0].id).await.unwrap();
    assert_eq!(r.payment_state(), "open");
    let r = mara.add_payment(r.id, &NewPayment { paid_on: "2027-03-20".into(), amount_cents: 4000 }).await.unwrap();
    assert_eq!((r.payment_state(), r.paid_cents), ("partly", 4000));
    assert_eq!(
        refused(mara.add_payment(r.id, &NewPayment { paid_on: "2027-02-30".into(), amount_cents: 1 }).await),
        no(400, "date-invalid")
    );
    assert_eq!(
        refused(mara.add_payment(r.id, &NewPayment { paid_on: "2027-03-20".into(), amount_cents: 0 }).await),
        no(400, "payment-zero")
    );

    w.hand_in(OLE, "100%_b.pdf", &pdf("b")).await;
    let count = |p: ListParams| {
        let mara = mara.clone();
        async move { mara.list(&p).await.unwrap().total }
    };
    let some = |s: &str| Some(s.to_string());
    let none = ListParams::default;
    assert_eq!(count(none()).await, 2);
    assert_eq!(count(ListParams { state: some("checked"), ..none() }).await, 1);
    assert_eq!(count(ListParams { month: some("2027-03"), ..none() }).await, 1);
    assert_eq!(count(ListParams { month: some("2027-04"), ..none() }).await, 0);
    assert_eq!(count(ListParams { category_id: Some(3), project_id: Some(9), ..none() }).await, 1);
    assert_eq!(count(ListParams { q: some("mül 1"), ..none() }).await, 1);
    assert_eq!(count(ListParams { q: some("%_"), ..none() }).await, 1, "wildcards are ordinary characters");
    assert_eq!(refused(mara.list(&ListParams { state: some("paid"), ..none() }).await).0, 400);
    assert_eq!(refused(mara.list(&ListParams { month: some("März"), ..none() }).await).0, 400);
}

#[tokio::test]
async fn the_pages_from_upload_to_checked() {
    let w = World::start("pages").await;
    let r = w.hand_in(MARA, "beleg <1>.pdf", &pdf("a")).await;
    let next = w.hand_in(OLE, "zwei.pdf", &pdf("b")).await;
    let path = format!("/receipts/{}", r.id);
    let (_, page) = w.page(MARA, &path, "de").await;
    assert!(page.contains("Der Lieferant fehlt.") && page.contains("Speichern und prüfen"), "{page}");
    assert!(!page.contains("<1>"), "names are escaped");
    // The camera stays hidden until the script finds one, and asks only
    // for formats we take, so that iPhones convert theirs.
    let (_, home) = w.page(MARA, "/", "de").await;
    let camera = home.split_once("data-camera hidden>").unwrap().1.split_once("</form>").unwrap().0;
    assert!(camera.contains("accept=\"image/jpeg,image/png\" capture=\"environment\""), "{camera}");
    assert!(camera.contains("Foto aufnehmen") && tiny_ui::ICONS_SVG.contains("id=\"i-camera\""), "{camera}");
    // A photo leaves the list open for the next one, and any other single
    // receipt opens at once.
    let mut to = Vec::new();
    for (path, content) in [("/receipts?camera=true", "photo"), ("/receipts", "scan")] {
        let part = reqwest::multipart::Part::bytes(pdf(content).into_bytes()).file_name("a.pdf");
        let form = reqwest::multipart::Form::new().part("file", part);
        let r = w.http.post(format!("{}{path}", w.base)).bearer_auth(OLE).multipart(form).send().await.unwrap();
        to.push(r.headers()["location"].to_str().unwrap().to_string());
    }
    let photo = to[0].strip_prefix("/?photo=").unwrap();
    assert!(to[1].starts_with("/receipts/"), "{to:?}");
    let (_, list) = w.page(OLE, &to[0], "de").await;
    assert!(list.contains("gleich das nächste") && list.contains(&format!("<a href=\"/receipts/{photo}\">Diesen Beleg öffnen")), "{list}");
    // Who may not check isn't offered it.
    assert!(!w.page(OLE, &format!("/receipts/{}", next.id), "de").await.1.contains("Speichern und prüfen"));

    // A rate and the total are enough; amounts the German way.
    let rev = r.revision.to_string();
    let form = |total: &'static str, rate: &'static str, action: &'static str| {
        vec![
            ("supplier", "Müller"),
            ("receipt_date", "2027-03-01"),
            ("currency", "eur"),
            ("tax_case", "standard"),
            ("total", total),
            ("rate", rate),
            ("gross", ""),
            ("tax", ""),
            ("net", ""),
            ("action", action),
        ]
    };
    let with_rev = |mut f: Vec<(&'static str, &'static str)>, rev: &str| {
        f.push(("revision", Box::leak(rev.to_string().into_boxed_str())));
        f
    };
    // What was typed stays when something is wrong with it.
    let (status, _, page) = w.post(MARA, &path, &with_rev(form("12,x", "19 %", "save"), &rev)).await;
    assert_eq!(status, 422);
    assert!(page.contains("value=\"12,x\"") && page.contains("value=\"19 %\"") && page.contains("value=\"Müller\""), "{page}");

    let (status, to, _) = w.post(MARA, &path, &with_rev(form("1.190,00", "19 %", "save"), &rev)).await;
    assert_eq!((status, to.as_str()), (303, format!("{path}?done=saved").as_str()));
    let saved = w.api(MARA).get(r.id).await.unwrap();
    assert_eq!(saved.taxes, [TaxLine { rate_bp: 1900, net_cents: 100_000, tax_cents: 19_000, gross_cents: 119_000 }]);
    // An old page saves over nothing.
    let (status, _, page) = w.post(MARA, &path, &with_rev(form("5", "7", "check"), &rev)).await;
    assert_eq!(status, 409);
    assert!(page.contains("inzwischen geändert") && page.contains("value=\"1190,00\""), "{page}");

    let rev = saved.revision.to_string();
    let (status, to, _) = w.post(MARA, &path, &with_rev(form("1190", "19", "check"), &rev)).await;
    assert_eq!((status, to.as_str()), (303, format!("/receipts/{}?done=next", next.id).as_str()));
    let (_, page) = w.page(MARA, &path, "de").await;
    assert!(page.contains("1.190,00 EUR") && page.contains("Das Original ist gesperrt") && page.contains("Wieder öffnen"), "{page}");
    assert!(!page.contains(&format!("{path}/delete")));

    // A mistyped payment comes back as it was typed.
    let (status, _, page) = w.post(MARA, &format!("{path}/payments"), &[("paid_on", "2027-03-20"), ("amount", "11,x")]).await;
    assert_eq!(status, 422);
    assert!(page.contains("value=\"11,x\"") && page.contains("value=\"2027-03-20\""), "{page}");
    // The tabs keep the search and the month, and count what matches.
    let (_, page) = w.page(MARA, "/?state=inbox&q=M%C3%BCller&month=2027-03", "de").await;
    assert!(page.contains("state=checked&amp;q=M%C3%BCller&amp;month=2027-03"), "{page}");
    assert!(page.contains("Geprüft (1)") && page.contains("Eingang (0)"), "{page}");
    assert!(page.contains("<option value=\"2027-03\" selected>"), "a month without receipts here still shows: {page}");
    // A page past the end shows the last one.
    let (_, page) = w.page(MARA, "/?state=inbox&page=7", "de").await;
    assert!(page.contains(&format!("href=\"/receipts/{}\"", next.id)), "{page}");

    for lang in ["en", "de"] {
        for path in ["/", "/?state=checked", "/?state=set_aside&q=x", "/settings", "/search?q=M%C3%BCller", path.as_str()] {
            assert_eq!(w.page(MARA, path, lang).await.0, 200, "{path}");
        }
    }
    // Categories: renamed, and back to the built-in name.
    let name = |lang: &'static str| {
        let w = &w;
        async move { w.page(MARA, "/settings", lang).await.1 }
    };
    assert_eq!(w.post(MARA, "/settings/categories/1", &[("name", "Wareneinkauf")]).await.0, 303);
    assert!(name("en").await.contains("Wareneinkauf"));
    assert_eq!(w.post(MARA, "/settings/categories/1", &[("name", "")]).await.0, 303);
    assert!(name("en").await.contains("Goods and materials") && name("de").await.contains("Waren und Material"));
    assert_eq!(w.post(MARA, "/settings/categories", &[("name", " ")]).await.0, 422);
}

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/samples/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// The samples are what tiny-orders writes (its tests/einvoice_cases.rs).
#[tokio::test]
async fn an_einvoice_fills_in_the_details() {
    let w = World::start("einvoice").await;
    let mara = w.api(MARA);
    let names = ["standard.pdf", "reverse_charge.xml", "small_business.xml", "credit_note.xml"];
    let up = w.api(OLE).upload(names.iter().map(|n| (n.to_string(), sample(n))).collect()).await.unwrap();
    let [zugferd, reverse, small, credit] = up.receipts.as_slice() else { panic!("{:?}", up.refused) };

    assert_eq!((zugferd.einvoice.as_str(), zugferd.state.as_str()), ("read", STATE_INBOX), "a person checks it");
    assert_eq!((zugferd.supplier.as_str(), zugferd.supplier_vat_id.as_str()), ("Tiny GmbH", "DE123456789"));
    assert_eq!((zugferd.number.as_str(), zugferd.receipt_date.as_deref()), ("RE-2026-0001", Some("2026-12-20")));
    assert_eq!((zugferd.service_from.as_deref(), zugferd.service_to.as_deref()), (Some("2026-11-01"), Some("2026-11-30")));
    // 1187.50 − 50.00 at 19 %, 39.98 at 7 %, 500.00 exempt.
    let line = |rate_bp, net_cents, tax_cents| TaxLine { rate_bp, net_cents, tax_cents, gross_cents: net_cents + tax_cents };
    let mut taxes = zugferd.taxes.clone();
    taxes.sort_by_key(|t| -t.rate_bp);
    assert_eq!(taxes, [line(1900, 113_750, 21_613), line(700, 3998, 280), line(0, 50_000, 0)]);
    assert_eq!((zugferd.total_cents, zugferd.problems()), (Some(189_641), vec![]));

    assert_eq!((reverse.tax_case.as_str(), small.tax_case.as_str()), ("reverse_charge", "small_business"));
    for r in [reverse, small, credit] {
        assert_eq!(r.problems(), [], "{}", r.file_name);
    }
    assert!(credit.total_cents.unwrap() < 0);
    assert!(mara.check(reverse.id, reverse.revision).await.is_ok());

    // What it says is kept, and readable; the page tells where the typed
    // details differ.
    let says = mara.einvoice(reverse.id).await.unwrap();
    assert_eq!((says.lines[0].text.as_str(), says.iban.as_str(), says.embedded), ("Consulting", "DE89370400440532013000", false));
    assert_eq!(refused(w.api(IDA).einvoice(reverse.id).await).0, 404);
    let (_, page) = w.page(MARA, &format!("/receipts/{}", small.id), "de").await;
    assert!(page.contains("Consulting") && page.contains("aus der E-Rechnung gelesen") && page.contains("Söhne GmbH"), "{page}");
    let other = ReceiptInput { revision: small.revision, ..details(small, "Tiny GmbH", "RE-2") };
    mara.update(small.id, &other).await.unwrap();
    let (_, page) = w.page(MARA, &format!("/receipts/{}", small.id), "de").await;
    assert!(page.contains("stimmen nicht mehr mit der E-Rechnung überein"), "{page}");
    let kinds: Vec<String> = mara.events(small.id).await.unwrap().into_iter().map(|e| e.kind).collect();
    assert_eq!(kinds, ["handed_in", "einvoice_read", "changed"]);

    // Another file in its place: read again, and nothing typed is lost.
    w.files(OLE).upload_version(zugferd.file_id.unwrap(), pdf("no e-invoice").into()).await.unwrap();
    assert_eq!(refused(mara.check(zugferd.id, zugferd.revision).await), no(409, "file-changed"));
    let now = mara.get(zugferd.id).await.unwrap();
    assert_eq!((now.einvoice.as_str(), now.total_cents), ("", zugferd.total_cents));
    assert_eq!(refused(mara.einvoice(zugferd.id).await).0, 404);

    // Taken as well, to be typed in: one that can't be read.
    let broken = w.hand_in(OLE, "e.xml", "<?xml version=\"1.0\"?><Invoice/>").await;
    assert_eq!((broken.einvoice.as_str(), broken.total_cents), ("unreadable", None));
    let (_, page) = w.page(OLE, &format!("/receipts/{}", broken.id), "en").await;
    assert!(page.contains("could not read it"), "{page}");
}

#[tokio::test]
async fn a_month_is_handed_over_once_and_changes_follow() {
    let w = World::start("handover").await;
    let mara = w.api(MARA);
    assert_eq!(refused(mara.create_handover("2027-03").await), no(400, "handover-empty"));
    assert_eq!(refused(mara.create_handover("2027-13").await), no(400, "month-invalid"));
    let a = w.checked("a.pdf", "Müller GmbH", "2027-03-01").await;
    let b = w.checked("b.pdf", "=cmd()", "2027-03-31").await;
    w.checked("april.pdf", "April", "2027-04-01").await;
    let secret = w.hand_in(OLE, "kündigung.pdf", &pdf("open")).await;

    let first = mara.create_handover("2027-03").await.unwrap();
    assert_eq!((first.receipts, first.supplements), (2, 0));
    let (names, texts) = w.zip(MARA, first.id).await;
    let file_a = format!("Receipts/2027-03-01_Müller-GmbH_a-pdf_{}.pdf", a.id);
    assert_eq!(names, ["Receipts.csv", "Still open.csv", &file_a, &format!("Receipts/2027-03-31_cmd_b-pdf_{}.pdf", b.id)]);
    assert_eq!(texts[&file_a], pdf("a.pdf"));
    assert!(texts["Receipts.csv"].contains("'=cmd()") && texts["Receipts.csv"].contains(&file_a), "{texts:?}");
    let open = &texts["Still open.csv"];
    assert!(open.contains(&format!("\n{},", secret.id)) && !open.contains("kündigung"), "{open}");

    // Nothing new: the same one again, not another.
    assert_eq!(mara.create_handover("2027-03").await.unwrap().id, first.id);
    assert_eq!(mara.handovers().await.unwrap().len(), 1);
    assert!(!mara.get(a.id).await.unwrap().changed_since_handover);

    // Afterwards one is paid, one is withdrawn, one comes late.
    mara.add_payment(a.id, &NewPayment { paid_on: "2027-04-02".into(), amount_cents: 11_900 }).await.unwrap();
    assert!(mara.get(a.id).await.unwrap().changed_since_handover);
    let open = mara.reopen(b.id, b.revision).await.unwrap();
    mara.set_aside(b.id, open.revision).await.unwrap();
    let late = w.checked("late.pdf", "Late", "2027-03-15").await;
    // One from before the first handover of all isn't late, just another month.
    w.checked("old.pdf", "Old", "2027-05-01").await;

    let second = mara.create_handover("2027-04").await.unwrap();
    assert_eq!((second.receipts, second.supplements), (1, 3));
    let (names, texts) = w.zip(MARA, second.id).await;
    let list = &texts["Supplements.csv"];
    assert!(list.contains("Changed since it was handed over") && list.contains("2027-04-02: 119.00"), "{list}");
    assert!(list.contains("please don't book it") && list.contains("Came in after"), "{list}");
    assert!(names.iter().any(|n| n.starts_with("Supplements/") && n.ends_with(&format!("_{}.pdf", late.id))), "{names:?}");
    assert!(!names.iter().any(|n| n.ends_with(&format!("_{}.pdf", b.id))), "a withdrawn one has no file");
    // Said once, not every month again.
    let third = mara.create_handover("2027-05").await.unwrap();
    assert_eq!((third.receipts, third.supplements), (1, 0));

    // The first ZIP is still what it was.
    let (_, texts) = w.zip(MARA, first.id).await;
    assert!(texts["Receipts.csv"].contains("'=cmd()") && !texts["Receipts.csv"].contains("2027-04-02"), "{texts:?}");
    for sql in ["DELETE FROM handovers", "UPDATE handover_receipts SET snapshot = ''", "DELETE FROM handover_receipts"] {
        assert!(sqlx::query(sql).execute(&w.state.pool).await.is_err(), "{sql}");
    }

    // The German list, and the pages.
    let path = format!("/handovers/{}/zip", first.id);
    let r = w.http.get(format!("{}{path}", w.base)).bearer_auth(MARA).header("accept-language", "de").send().await.unwrap();
    assert_eq!(r.headers()["content-disposition"], "attachment; filename=\"Belege-2027-03.zip\"");
    assert_eq!(r.headers()["content-type"], "application/zip");
    let (status, to, _) = w.post(MARA, "/handovers", &[("month", "2027-03")]).await;
    assert!(status == 303 && to.starts_with("/handovers?made="), "{to}");
    let (_, page) = w.page(MARA, &to, "de").await;
    assert!(page.contains("ist fertig") && page.contains("03.2027") && page.contains("hat noch kein Datum"), "{page}");
    assert_eq!(w.post(MARA, "/handovers", &[("month", "2026-01")]).await.0, 422);

    // Not for members who don't manage receipts.
    let ole = w.api(OLE);
    assert_eq!(refused(ole.handovers().await).0, 403);
    assert_eq!(refused(ole.handover_zip(first.id).await).0, 403);
    assert_eq!(refused(ole.create_handover("2027-03").await).0, 403);
    assert_eq!(w.page(OLE, "/handovers", "en").await.0, 403);
}

#[tokio::test]
async fn a_zip_without_tiny_files_is_an_error_not_half_a_zip() {
    let mut w = World::start("zip-down").await;
    w.checked("a.pdf", "Müller", "2027-03-01").await;
    let h = w.api(MARA).create_handover("2027-03").await.unwrap();
    w.stop_files().await;
    assert_eq!(refused(w.api(MARA).handover_zip(h.id).await).0, 503);
    let (status, page) = w.page(MARA, &format!("/handovers/{}/zip", h.id), "en").await;
    assert!(status == 503 && page.contains("try the download again"), "{page}");
}

#[tokio::test]
async fn the_tax_adviser_reads_checked_receipts_and_nothing_else() {
    let w = World::start("adviser").await;
    let mara = w.api(MARA);
    let checked = w.checked("a.pdf", "Müller", "2027-03-01").await;
    let withdrawn = w.checked("b.pdf", "Rückzieher", "2027-03-02").await;
    let first = mara.create_handover("2027-03").await.unwrap();
    let open = mara.reopen(withdrawn.id, withdrawn.revision).await.unwrap();
    // In the inbox, and it would be a duplicate of the checked one.
    let inbox = w.hand_in(OLE, "a.pdf", &pdf("a.pdf")).await;
    w.api(OLE).update(inbox.id, &details(&inbox, "Geheim", "G-1")).await.unwrap();

    // Until the settings name the group, nobody from outside gets in.
    let stays_out = |token: &'static str| {
        let w = &w;
        async move {
            assert_eq!(refused(w.api(token).list(&ListParams::default()).await).0, 403);
            assert_eq!(refused(w.api(token).handover_zip(first.id).await).0, 403);
            for path in ["/", "/handovers", "/settings"] {
                assert_eq!(w.page(token, path, "en").await.0, 303, "{path}");
            }
        }
    };
    stays_out(ADVISER).await;
    assert_eq!(w.post(OLE, "/settings/adviser", &[("group", "7")]).await.0, 403);
    assert_eq!(w.post(MARA, "/settings/adviser", &[("group", "99")]).await.0, 422);
    assert_eq!(w.post(MARA, "/settings/adviser", &[("group", "7")]).await.0, 303);
    assert!(w.page(MARA, "/settings", "en").await.1.contains("<option value=\"7\" selected>Tax adviser</option>"));
    stays_out(GUEST).await;

    let api = w.api(ADVISER);
    let list = api.list(&ListParams::default()).await.unwrap();
    assert_eq!(list.receipts.iter().map(|r| r.id).collect::<Vec<_>>(), [checked.id]);
    assert!(list.receipts[0].duplicates.is_empty(), "a duplicate in the inbox isn't mentioned");
    assert_eq!(api.list(&ListParams { state: Some("inbox".into()), ..Default::default() }).await.unwrap().total, 0);
    assert_eq!(api.download(checked.id).await.unwrap(), pdf("a.pdf").as_bytes());
    for id in [inbox.id, withdrawn.id] {
        assert_eq!(refused(api.get(id).await).0, 404);
        assert_eq!(refused(api.download(id).await).0, 404);
        assert_eq!(refused(api.einvoice(id).await).0, 404);
        assert_eq!(w.page(ADVISER, &format!("/receipts/{id}"), "en").await.0, 404);
    }
    let search = |q: &str| tiny_core::search::SearchParams { q: q.into(), ..Default::default() };
    assert_eq!(api.search(&search("geheim")).await.unwrap().hits.len(), 0);
    assert_eq!(api.search(&search("müller")).await.unwrap().hits.len(), 1);

    // What was handed over, without what isn't checked any more.
    assert_eq!(api.handovers().await.unwrap()[0].receipts, 1);
    let (names, texts) = w.zip(ADVISER, first.id).await;
    assert!(names.len() == 2 && !texts["Receipts.csv"].contains("Rückzieher"), "{names:?}");
    let with_open = mara.create_handover("2027-03").await.unwrap();
    assert!(w.zip(MARA, with_open.id).await.0.contains(&"Still open.csv".to_string()));
    assert!(!w.zip(ADVISER, with_open.id).await.0.contains(&"Still open.csv".to_string()));

    // The pages offer nothing they can't do.
    let (_, home) = w.page(ADVISER, "/?state=inbox", "en").await;
    assert!(!home.contains("data-camera"), "nothing to hand in");
    assert!(home.contains("Müller") && !home.contains("Geheim") && !home.contains("type=\"file\"") && !home.contains("Inbox"), "{home}");
    let (_, page) = w.page(ADVISER, &format!("/receipts/{}", checked.id), "en").await;
    assert!(page.contains("119.00") && !page.contains("<form method=\"post\" action=\"/receipts") && !page.contains("History"), "{page}");
    let (_, page) = w.page(ADVISER, "/handovers", "en").await;
    assert!(page.contains("Download ZIP") && !page.contains("Create ZIP"), "{page}");

    // Nothing can be changed, and the history and MCP stay closed.
    let pay = NewPayment { paid_on: "2027-03-01".into(), amount_cents: 1 };
    let refusals = [
        refused(api.upload(vec![("x.pdf".into(), pdf("x").into())]).await).0,
        refused(api.update(checked.id, &details(&checked, "x", "x")).await).0,
        refused(api.delete(checked.id).await).0,
        refused(api.reopen(checked.id, checked.revision).await).0,
        refused(api.check(inbox.id, 1).await).0,
        refused(api.add_payment(checked.id, &pay).await).0,
        refused(api.events(checked.id).await).0,
        refused(api.create_handover("2027-03").await).0,
        refused(api.create_category(&CategoryInput { name: "x".into(), archived: false }).await).0,
        w.post(ADVISER, "/handovers", &[("month", "2027-03")]).await.0,
        w.post(ADVISER, "/settings/adviser", &[("group", "0")]).await.0,
        w.post(ADVISER, &format!("/receipts/{}/reopen", checked.id), &[("revision", "1")]).await.0,
        w.page(ADVISER, "/settings", "en").await.0,
    ];
    assert_eq!(refusals, [403; 13]);
    assert!(!w.mcp(ADVISER, "list_receipts", json!({})).await.contains("Müller"));
    assert!(refused(w.files(ADVISER).download(checked.file_id.unwrap()).await).0 >= 400);

    // And out again.
    mara.check(withdrawn.id, open.revision).await.unwrap();
    assert_eq!(api.list(&ListParams::default()).await.unwrap().total, 2);
    assert_eq!(w.post(MARA, "/settings/adviser", &[("group", "0")]).await.0, 303);
    stays_out(ADVISER).await;
}

// ---- Bank (ADR 98) ----

fn paid(day: &str, cents: i64, name: &str, purpose: &str) -> BankEntry {
    BankEntry {
        booked_on: day.into(),
        amount_cents: -cents,
        currency: "EUR".into(),
        name: name.into(),
        iban: format!("DE{}", name.len()),
        purpose: purpose.into(),
        ..Default::default()
    }
}

fn statement(entries: &[BankEntry]) -> BankStatement {
    BankStatement { account: "DE89370400440532013000".into(), entries: entries.to_vec(), take_similar: false }
}

impl World {
    async fn bank(&self, view: &str) -> Vec<BankTransaction> {
        self.api(MARA).bank_transactions(&ListBankTransactions { view: view.into(), limit: None }).await.unwrap()
    }

    /// The open transaction with this payee.
    async fn open(&self, name: &str) -> BankTransaction {
        self.bank("open").await.into_iter().find(|t| t.payee_name == name).unwrap()
    }
}

fn to(receipts: &[(i64, Option<i64>)]) -> MatchTransaction {
    let share = |(receipt_id, bank_cents): &(i64, Option<i64>)| ReceiptShare { receipt_id: *receipt_id, bank_cents: *bank_cents };
    MatchTransaction { receipts: receipts.iter().map(share).collect(), payments: Vec::new() }
}

#[tokio::test]
async fn a_payment_finds_its_receipt_and_the_rest_is_listed() {
    let w = World::start("bank").await;
    let mara = w.api(MARA);
    let sure = w.checked("RE-2027-001", "Müller GmbH", "2027-03-01").await;
    let likely = w.checked("77", "Hoster AG", "2027-03-02").await;
    let file = statement(&[
        paid("2027-03-05", 11_900, "Mueller", "Rechnung RE 2027 001"),
        paid("2027-03-06", 11_900, "Hoster AG", "Server"),
        paid("2027-03-07", 250_000, "Ida Private", "Salary March"),
    ]);
    assert_eq!(mara.import_bank_statement(&file).await.unwrap(), BankImported { added: 3, known: 0, similar: 0 });
    assert_eq!(mara.import_bank_statement(&file).await.unwrap(), BankImported { added: 0, known: 3, similar: 0 });
    // The same days from another export.
    let mut csv = statement(&[paid("2027-03-07", 250_000, "IDA PRIVATE", "SALARY MARCH, SEPA")]);
    assert_eq!(mara.import_bank_statement(&csv).await.unwrap(), BankImported { added: 0, known: 0, similar: 1 });
    csv.take_similar = true;
    csv.entries[0].amount_cents = -1;
    assert_eq!(mara.import_bank_statement(&csv).await.unwrap().added, 1);
    csv.entries[0].amount_cents = 1;
    assert_eq!(refused(mara.import_bank_statement(&csv).await), no(400, "bank-not-outgoing"));

    let (first, second) = (w.open("Mueller").await, w.open("Hoster AG").await);
    let s = first.suggestion.clone().unwrap();
    assert_eq!((s.sure, s.reason.as_str(), &s.confirm), (true, "number_and_amount", &to(&[(sure.id, Some(11_900))])));
    let l = second.suggestion.unwrap();
    assert_eq!((l.sure, l.reason.as_str(), &l.confirm), (false, "amount_and_supplier", &to(&[(likely.id, Some(11_900))])));
    let html = w.page(MARA, "/bank", "de").await.1;
    for text in ["Passt sicher (1)", "Passt wahrscheinlich (1)", "Bezahlt, aber kein Beleg (2)", "Salary March", "2.500,00"] {
        assert!(html.contains(text), "{text}: {html}");
    }

    // Confirming on the page, twice.
    let value = format!("{}:{}", first.id, serde_json::to_string(&s.confirm).unwrap());
    let (status, target, _) = w.post(MARA, "/bank/confirm", &[("match", &value)]).await;
    assert_eq!((status, target.as_str()), (303, "/bank?done=confirmed&count=1"));
    let (status, _, html) = w.post(MARA, "/bank/confirm", &[("match", &value)]).await;
    assert!(status == 409 && html.contains("schon vollständig zugeordnet"), "{html}");
    let r = mara.get(sure.id).await.unwrap();
    assert_eq!((r.payment_state(), r.payments.len(), r.payments[0].paid_on.as_str()), ("paid", 1, "2027-03-05"));
    assert!(r.payments[0].from_bank);
    let kinds: Vec<String> = mara.events(sure.id).await.unwrap().into_iter().map(|e| e.kind).collect();
    assert_eq!(kinds.last().map(String::as_str), Some("payment_added"));
    assert_eq!(w.bank("matched").await[0].matches[0].number, "RE-2027-001");
    let html = w.page(MARA, "/bank?view=matched", "de").await.1;
    assert!(html.contains("RE-2027-001, 119,00") && !html.contains("noch ohne Beleg:"), "{html}");

    // Undone, it can be confirmed again; so it can when the payment goes.
    mara.unmatch_bank_transaction(first.id).await.unwrap();
    assert_eq!(refused(mara.unmatch_bank_transaction(first.id).await), no(400, "bank-not-matched"));
    assert_eq!(mara.get(sure.id).await.unwrap().payment_state(), "open");
    let m = mara.match_bank_transaction(first.id, &s.confirm).await.unwrap();
    mara.remove_payment(sure.id, m[0].payment_id).await.unwrap();
    assert!(w.open("Mueller").await.suggestion.unwrap().sure);
    mara.match_bank_transaction(first.id, &s.confirm).await.unwrap();
    // A receipt that is set aside gives its money back.
    let r = mara.get(sure.id).await.unwrap();
    let r = mara.reopen(sure.id, r.revision).await.unwrap();
    assert_eq!(r.payment_state(), "paid");
    mara.set_aside(sure.id, r.revision).await.unwrap();
    assert!(w.open("Mueller").await.suggestion.is_none());

    // No receipt needed: name, account and text go, and stay away.
    let salary = w.open("Ida Private").await;
    let (_, target, _) = w.post(MARA, "/bank/set-aside", &[("id", &salary.id.to_string())]).await;
    assert_eq!(target, "/bank?done=set-aside&count=1");
    assert_eq!(mara.import_bank_statement(&file).await.unwrap().known, 3);
    let left: (String, String, String) = sqlx::query_as("SELECT payee_name, payee_iban, purpose FROM bank_transactions WHERE id = ?1")
        .bind(salary.id)
        .fetch_one(&w.state.pool)
        .await
        .unwrap();
    assert_eq!(left, Default::default());
    assert_eq!(refused(mara.match_bank_transaction(salary.id, &to(&[(likely.id, None)])).await), no(400, "bank-set-aside-done"));
    mara.take_back_bank_transaction(salary.id).await.unwrap();
    mara.import_bank_statement(&file).await.unwrap();
    assert_eq!(w.open("Ida Private").await.purpose, "Salary March");
}

#[tokio::test]
async fn bank_data_is_only_for_who_manages_receipts() {
    let w = World::start("bank-access").await;
    let r = w.checked("RE-2027-001", "Müller GmbH", "2027-03-01").await;
    let file = statement(&[paid("2027-03-05", 11_900, "Geheim", "RE-2027-001")]);
    w.api(MARA).import_bank_statement(&file).await.unwrap();
    let t = w.open("Geheim").await;
    // The adviser may read, but not this.
    let choose = [("group", "7")];
    assert_eq!(w.post(ADMIN, "/settings/adviser", &choose).await.0, 303);
    for token in [OLE, IDA, GUEST, ADVISER, STACK] {
        let api = w.api(token);
        assert_eq!(refused(api.import_bank_statement(&file).await).0, 403);
        assert_eq!(refused(api.bank_transactions(&ListBankTransactions::default()).await).0, 403);
        assert_eq!(refused(api.match_bank_transaction(t.id, &to(&[(r.id, None)])).await).0, 403);
        assert_eq!(refused(api.unmatch_bank_transaction(t.id).await).0, 403);
        assert_eq!(refused(api.set_aside_bank_transaction(t.id).await).0, 403);
        assert_eq!(refused(api.take_back_bank_transaction(t.id).await).0, 403);
        for path in ["/bank".to_string(), format!("/bank/{}", t.id)] {
            let (status, html) = w.page(token, &path, "en").await;
            // Guests are sent away before they get here.
            assert!([303, 403].contains(&status) && !html.contains("Geheim"), "{path} {status}");
        }
        for path in ["/bank/confirm".to_string(), "/bank/set-aside".into(), format!("/bank/{}", t.id), format!("/bank/{}/undo", t.id)] {
            let (status, to, _) = w.post(token, &path, &[("id", &t.id.to_string())]).await;
            assert!(status == 403 || !to.starts_with("/bank"), "{path} {status} {to}");
        }
    }
    assert_eq!(w.open("Geheim").await.open_cents, 11_900);
    w.api(MARA).match_bank_transaction(t.id, &to(&[(r.id, None)])).await.unwrap();
    // Ole sees that his receipt is paid, not from where the money came,
    // and can't take that back.
    let mine = w.api(OLE).get(r.id).await.unwrap();
    assert_eq!(mine.payment_state(), "paid");
    assert!(!w.page(OLE, &format!("/receipts/{}", r.id), "en").await.1.contains("Geheim"));
    let refusal = refused(w.api(OLE).remove_payment(r.id, mine.payments[0].id).await).0;
    assert!(refusal == 403 || refusal == 409, "{refusal}");
    let seen = w.api(ADVISER).get(r.id).await.unwrap();
    assert!(seen.payment_state() == "paid" && !seen.payments[0].from_bank);
    assert!(!w.mcp(MARA, "list_receipts", json!({})).await.contains("Geheim"));
}

#[tokio::test]
async fn amounts_shared_out_by_hand() {
    let w = World::start("bank-hand").await;
    let mara = w.api(MARA);
    let a = w.checked("A", "Acme", "2027-03-01").await;
    let b = w.checked("B", "Acme", "2027-03-01").await;
    let file = statement(&[
        paid("2027-03-05", 20_000, "Both", ""),
        paid("2027-03-06", 11_900, "Third", ""),
        paid("2027-03-07", 50_000, "Much", ""),
        paid("2027-03-08", 3_000, "Cab", "Taxi Blau"),
    ]);
    mara.import_bank_statement(&file).await.unwrap();
    let (both, third, much) = (w.open("Both").await.id, w.open("Third").await.id, w.open("Much").await.id);

    let code = |r: Result<Vec<BankMatch>, ApiError>| refused(r).1;
    assert_eq!(code(mara.match_bank_transaction(both, &to(&[])).await), "bank-match-empty");
    assert_eq!(code(mara.match_bank_transaction(both, &to(&[(a.id, None), (a.id, None)])).await), "bank-receipt-twice");
    assert_eq!(code(mara.match_bank_transaction(both, &to(&[(a.id, Some(-5))])).await), "bank-amount-invalid");
    assert_eq!(code(mara.match_bank_transaction(both, &to(&[(a.id, Some(20_001))])).await), "bank-too-much");
    assert_eq!(code(mara.match_bank_transaction(both, &to(&[(a.id, Some(12_000))])).await), "bank-receipt-settled");
    assert_eq!(code(mara.match_bank_transaction(third, &to(&[(a.id, None), (b.id, None)])).await), "bank-nothing-left");
    assert_eq!(code(mara.match_bank_transaction(both, &to(&[(999, None)])).await), "bank-match-stale");
    assert_eq!(mara.get(a.id).await.unwrap().paid_cents, 0, "nothing by halves");

    // Blank amounts: what is open, then what is left.
    let m = mara.match_bank_transaction(both, &to(&[(a.id, None), (b.id, None)])).await.unwrap();
    assert_eq!(m.iter().map(|m| m.bank_cents).collect::<Vec<_>>(), [11_900, 8_100]);
    assert_eq!(mara.get(b.id).await.unwrap().payment_state(), "partly");
    // More money than the receipt asks for: the rest stays on the list,
    // and needing no receipt keeps the name because a part has one.
    let page = w.page(MARA, &format!("/bank/{much}"), "de").await.1;
    assert!(page.contains("noch offen 38,00"), "{page}");
    let (receipt, field) = (b.id.to_string(), format!("amount-{}", b.id));
    let (status, _, html) = w.post(MARA, &format!("/bank/{much}"), &[("receipt", &receipt), (&field, "39,00")]).await;
    assert!(status == 422 && html.contains("value=\"39,00\"") && html.contains("ist weniger zu zahlen"), "{html}");
    assert_eq!(w.post(MARA, &format!("/bank/{much}"), &[("receipt", &receipt), (&field, "38,00")]).await.0, 303);
    assert_eq!(w.open("Much").await.open_cents, 46_200);
    assert!(w.page(MARA, "/bank", "de").await.1.contains("Davon noch ohne Beleg: 462,00"));
    mara.set_aside_bank_transaction(much).await.unwrap();
    assert_eq!(w.bank("set_aside").await[0].payee_name, "Much");

    // Entered by hand before the statement came: linked, not paid twice.
    let cab = w.hand_in(OLE, "cab.pdf", &pdf("cab")).await;
    let line = TaxLine { rate_bp: 0, net_cents: 3_000, tax_cents: 0, gross_cents: 3_000 };
    let input = ReceiptInput {
        receipt_date: Some("2027-03-06".into()),
        total_cents: Some(3_000),
        taxes: vec![line],
        paid_on_the_spot: true,
        ..details(&cab, "Taxi Blau", "")
    };
    w.api(OLE).update(cab.id, &input).await.unwrap();
    let t = w.open("Cab").await;
    let s = t.suggestion.unwrap();
    assert_eq!((s.reason.as_str(), s.confirm.payments.len()), ("by_hand", 1));
    mara.match_bank_transaction(t.id, &s.confirm).await.unwrap();
    assert_eq!(mara.get(cab.id).await.unwrap().paid_cents, 3_000);
    mara.unmatch_bank_transaction(t.id).await.unwrap();
    assert_eq!(mara.get(cab.id).await.unwrap().paid_cents, 3_000, "it was there before");
    // Chosen by hand it is the same payment too. Deleting the receipt
    // frees the money.
    mara.match_bank_transaction(t.id, &to(&[(cab.id, None)])).await.unwrap();
    assert_eq!(mara.get(cab.id).await.unwrap().payments.len(), 1);
    w.api(ADMIN).delete(cab.id).await.unwrap();
    assert_eq!(w.open("Cab").await.open_cents, 3_000);
}

#[tokio::test]
async fn a_receipt_in_another_currency_takes_what_left_the_account() {
    let w = World::start("bank-usd").await;
    let mara = w.api(MARA);
    let r = w.hand_in(OLE, "github.pdf", &pdf("github")).await;
    let input = ReceiptInput { currency: "USD".into(), ..details(&r, "GitHub, Inc.", "G-1") };
    let r = w.api(OLE).update(r.id, &input).await.unwrap();
    mara.import_bank_statement(&statement(&[paid("2027-03-03", 10_950, "GITHUB", "")])).await.unwrap();
    let t = w.open("GITHUB").await;
    assert_eq!(t.suggestion.as_ref().unwrap().reason, "other_currency");
    mara.match_bank_transaction(t.id, &t.suggestion.unwrap().confirm).await.unwrap();
    let r = mara.get(r.id).await.unwrap();
    assert_eq!((r.payment_state(), r.paid_cents, r.booked_cents), ("paid", 11_900, Some(10_950)));
    assert_eq!(w.bank("matched").await[0].open_cents, 0);
}
