//! Reading receipts (ADR 103) with a stand-in for the provider and a real
//! tiny-files. What matters most: nothing goes out that nobody asked for,
//! and nothing beyond the limits.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde_json::{json, Value};
use tiny_books::reading::Reading;
use tiny_books::AppState;
use tiny_books_client::api::*;
use tiny_books_client::TinyBooksClient;
use tiny_core::http::ApiError;
use tiny_core::integrations::RECEIPT_READING;

/// Holds `books.receipts.manage`.
const MARA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const IDA: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const STACK: &str = "test-stack-secret-0123456789-0123456789";
const SECRET: &str = "0123456789abcdef0123456789abcdef-test";
const API_KEY: &str = "made-up-provider-key-1";

/// The switched on integrations are one value per process.
static ORG: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn switch(on: bool) {
    let ids = if on { vec![RECEIPT_READING.to_string()] } else { Vec::new() };
    tiny_core::org::set(Some(tiny_core::org::OrgDefaults::default().with_integrations(ids)));
}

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
            IDA => (5, vec![]),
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

/// What the stand-in answers, and what it was sent.
struct Provider {
    status: u16,
    answer: Value,
    delay: Duration,
    sent: Vec<Value>,
}

type Shared = Arc<Mutex<Provider>>;

fn answer() -> Value {
    json!({"supplier": "Baumarkt Nord", "number": "4711", "date": "2026-11-02", "total": 102.19, "currency": "EUR",
        "taxes": [{"rate": 19, "net": 85.87, "tax": 16.32, "gross": null}]})
}

async fn provider() -> (String, Shared) {
    fn allowed(headers: &HeaderMap) -> bool {
        headers.get("authorization").is_some_and(|v| v == &format!("Bearer {API_KEY}"))
    }
    async fn models(headers: HeaderMap) -> StatusCode {
        if allowed(&headers) {
            StatusCode::OK
        } else {
            StatusCode::UNAUTHORIZED
        }
    }
    async fn read(State(p): State<Shared>, headers: HeaderMap, axum::Json(body): axum::Json<Value>) -> (StatusCode, axum::Json<Value>) {
        assert!(allowed(&headers));
        let chat = body.get("messages").is_some();
        let (status, answer, delay) = {
            let mut p = p.lock().unwrap();
            p.sent.push(body);
            (StatusCode::from_u16(p.status).unwrap(), p.answer.to_string(), p.delay)
        };
        tokio::time::sleep(delay).await;
        let body = if chat {
            json!({"choices": [{"message": {"content": answer}}]})
        } else {
            json!({"pages": [{}], "document_annotation": answer})
        };
        (status, axum::Json(body))
    }
    let shared = Arc::new(Mutex::new(Provider { status: 200, answer: answer(), delay: Duration::ZERO, sent: Vec::new() }));
    let (listener, url) = listen().await;
    let app = axum::Router::new()
        .route("/v1/models", axum::routing::get(models))
        .route("/v1/ocr", axum::routing::post(read))
        .route("/v1/chat/completions", axum::routing::post(read))
        .layer(axum::extract::DefaultBodyLimit::max(20_000_000))
        .with_state(shared.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("{url}/v1"), shared)
}

struct World {
    base: String,
    http: reqwest::Client,
    state: AppState,
    provider_url: String,
    /// What agreeing names.
    host: String,
    provider: Shared,
    _org: tokio::sync::MutexGuard<'static, ()>,
}

async fn pool(name: &str, app: &str, migrator: sqlx::migrate::Migrator) -> sqlx::SqlitePool {
    let db = std::env::temp_dir().join(format!("tiny-books-readings-{name}-{app}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), migrator).await.unwrap()
}

/// A photo unlike the others.
fn photo(shade: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(60, 90, image::Rgb([shade * 25, 0, 0])).write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

impl World {
    async fn start(name: &str) -> World {
        let org = ORG.lock().await;
        switch(true);
        let auth_url = fake_auth().await;
        let auth = || tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK);
        let (books, base) = listen().await;
        let blobs = std::env::temp_dir().join(format!("tiny-books-readings-{name}-{}-blobs", std::process::id()));
        let _ = std::fs::remove_dir_all(&blobs);
        let files_pool = pool(name, "files", tiny_files::migrator()).await;
        let store = tiny_files::BlobStore::local(&blobs).unwrap();
        let mut files = tiny_files::AppState::new(files_pool, store, tiny_files::Limits::with_max_bytes(1_000_000));
        files.records = tiny_files::access::Records::default().with_app("books", &base);
        let (addr, _) = tiny_files::spawn_ephemeral_with_auth(files, auth()).await.unwrap();

        let (provider_url, provider) = provider().await;
        let books_pool = pool(name, "books", tiny_books::migrator()).await;
        let state = AppState::new(books_pool, &format!("http://{addr}"), "http://127.0.0.1:9", Some(STACK.to_string()))
            .with_reading(Reading::for_tests(SECRET, &provider_url).unwrap());
        tiny_books::serve_on(books, tiny_books::app_with_auth(state.clone(), auth())).unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let host = provider_url.trim_start_matches("http://").trim_end_matches("/v1").to_string();
        World { base, http, state, provider_url, host, provider, _org: org }
    }

    /// Set up with Mistral and these limits.
    async fn ready(name: &str, month: &str, day: &str) -> World {
        let w = World::start(name).await;
        assert_eq!(w.set_up(&[("key", API_KEY), ("month_limit", month), ("day_limit", day)]).await.0, 303);
        w
    }

    fn api(&self, token: &str) -> TinyBooksClient {
        TinyBooksClient::new(&self.base).with_token(token)
    }

    async fn hand_in(&self, token: &str, shade: u8) -> Receipt {
        self.api(token).upload(vec![("bon.jpg".into(), photo(shade))]).await.unwrap().receipts.remove(0)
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
        let mut form = vec![("provider", "mistral"), ("month_limit", "200"), ("day_limit", "30"), ("max_pages", "10")];
        form.retain(|(k, _)| !fields.iter().any(|(f, _)| f == k));
        form.extend_from_slice(fields);
        self.post(MARA, "/settings/reading", &form).await
    }

    async fn read(&self, token: &str, id: i64) -> Result<ReadSuggestion, ApiError> {
        self.api(token).read_receipt(id, &ReadReceipt { agree_to_host: Some(self.host.clone()) }).await
    }

    fn sent(&self) -> usize {
        self.provider.lock().unwrap().sent.len()
    }

    async fn integration(&self) -> String {
        let r = self.http.get(format!("{}/api/v1/integrations/{RECEIPT_READING}", self.base)).bearer_auth(STACK).send().await.unwrap();
        r.json::<Value>().await.unwrap()["state"].as_str().unwrap().to_string()
    }
}

fn code<T: std::fmt::Debug>(r: Result<T, ApiError>) -> String {
    match r.unwrap_err() {
        ApiError::Status { body, .. } => serde_json::from_str::<Value>(&body).unwrap()["code"].as_str().unwrap_or_default().to_string(),
        other => panic!("{other:?}"),
    }
}

/// Off, but not hidden from the people who could have it switched on.
#[tokio::test]
async fn off_until_someone_wants_it() {
    let w = World::start("off").await;
    switch(false);
    let r = w.hand_in(OLE, 1).await;
    let url = format!("/receipts/{}", r.id);
    assert_eq!(w.integration().await, "off");
    assert_eq!(code(w.read(OLE, r.id).await), "reading-off");
    assert!(w.page(MARA, &url).await.contains("could be read automatically"));
    assert!(!w.page(OLE, &url).await.contains("could be read automatically"), "Ole can't do anything about it");
    assert!(w.page(MARA, "/settings/reading").await.contains("is switched off"));
    assert_eq!(w.post(OLE, "/reading-hint/hide", &[("receipt", "1")]).await.0, 403);
    assert_eq!(w.post(MARA, "/reading-hint/hide", &[("receipt", "1")]).await.0, 303);
    assert!(!w.page(MARA, &url).await.contains("could be read automatically"));

    switch(true);
    assert_eq!(w.integration().await, "setup");
    assert_eq!(code(w.read(OLE, r.id).await), "reading-off");
    assert!(w.page(MARA, &url).await.contains("href=\"/settings/reading\""));
    assert_eq!(w.sent(), 0);
}

#[tokio::test]
async fn the_key_is_checked_sealed_and_never_shown() {
    let w = World::start("key").await;
    let (status, html) = w.set_up(&[("key", "wrong-key")]).await;
    assert!(status == 422 && html.contains("accept the key") && !html.contains("wrong-key"), "{html}");
    for bad in [("month_limit", "0"), ("month_limit", "10001"), ("day_limit", "x"), ("max_pages", "21")] {
        assert_eq!(w.set_up(&[("key", API_KEY), bad]).await.0, 422, "{bad:?}");
    }
    assert_eq!(w.set_up(&[]).await.0, 422, "no key yet");
    assert_eq!(w.post(OLE, "/settings/reading", &[("key", API_KEY)]).await.0, 403);
    assert_eq!(w.set_up(&[("key", API_KEY)]).await.0, 303);
    assert_eq!(w.integration().await, "on");
    assert!(!w.page(MARA, "/settings/reading").await.contains(API_KEY));
    let stored: String = sqlx::query_scalar("SELECT key_sealed FROM reading_setup").fetch_one(&w.state.pool).await.unwrap();
    assert!(!stored.contains(API_KEY));

    // Without a new key the limits can change, but not where the key goes.
    assert_eq!(w.set_up(&[("month_limit", "7")]).await.0, 303);
    let elsewhere = [("provider", "chat"), ("url", w.provider_url.as_str()), ("model", "eyes-1")];
    let (status, html) = w.set_up(&elsewhere).await;
    assert!(status == 422 && html.contains("enter the key of this provider"), "{html}");

    // A server that starts with another secret says so at once.
    tiny_books::reading::startup_check(&w.state).await.unwrap();
    let other = Reading::for_tests("another-secret-0123456789-0123456789", &w.provider_url).unwrap();
    assert!(tiny_books::reading::startup_check(&w.state.clone().with_reading(other)).await.is_err());

    assert_eq!(w.post(MARA, "/settings/reading/remove", &[]).await.0, 303);
    assert_eq!(w.integration().await, "setup");
}

#[tokio::test]
async fn a_person_agrees_and_saves_what_was_read() {
    let w = World::ready("read", "200", "30").await;
    let r = w.hand_in(OLE, 1).await;
    let url = format!("/receipts/{}", r.id);
    assert_eq!(w.sent(), 0, "handing in sends nothing");

    // First what is sent and where to, and no way around it.
    let html = w.page(OLE, &url).await;
    assert!(html.contains("Agree and have it read") && html.contains(&w.host), "{html}");
    for agree_to_host in [None, Some("api.example.com".to_string())] {
        assert_eq!(code(w.api(OLE).read_receipt(r.id, &ReadReceipt { agree_to_host }).await), "reading-agree-first");
    }
    assert_eq!(w.api(IDA).read_receipt(r.id, &ReadReceipt::default()).await.unwrap_err().status(), Some(404));
    assert_eq!(w.sent(), 0);

    assert_eq!(w.post(OLE, &format!("{url}/read"), &[("agree_to_host", &w.host)]).await.0, 303);
    {
        let p = w.provider.lock().unwrap();
        assert_eq!(p.sent.len(), 1);
        let body = p.sent[0].to_string();
        assert!(p.sent[0]["document"]["image_url"].as_str().unwrap().starts_with("data:image/jpeg;base64,"));
        assert!(!body.contains("bon.jpg") && !body.contains("User 3") && !body.contains("example.com"), "only the picture goes");
    }

    // In the form, marked, and not on the receipt.
    let html = w.page(OLE, &url).await;
    assert!(html.contains("value=\"Baumarkt Nord\"") && html.contains("value=\"85.87\"") && html.contains("is-suggested"), "{html}");
    assert!(!html.contains("4711"), "the number is left to the person");
    let stored = w.api(OLE).get(r.id).await.unwrap();
    assert!(stored.supplier.is_empty() && stored.total_cents.is_none() && stored.taxes.is_empty());
    assert_eq!(code(w.api(MARA).check(r.id, stored.revision).await), "supplier-required", "a suggestion can't be checked");

    // Saved by the person, with a correction: the suggestion is gone.
    let input = ReceiptInput {
        revision: stored.revision,
        supplier: "Baumarkt".into(),
        currency: "EUR".into(),
        tax_case: "standard".into(),
        ..Default::default()
    };
    w.api(OLE).update(r.id, &input).await.unwrap();
    let html = w.page(OLE, &url).await;
    assert!(html.contains("value=\"Baumarkt\"") && !html.contains("is-suggested") && !html.contains("102.19"), "{html}");
    let kinds: Vec<String> = w.api(OLE).events(r.id).await.unwrap().into_iter().map(|e| e.kind).collect();
    assert_eq!(kinds, ["handed_in", "read_by_model", "changed"]);

    // The same photo again costs nothing, and Ole isn't asked again.
    let again = w.hand_in(OLE, 1).await;
    assert!(!w.page(OLE, &format!("/receipts/{}", again.id)).await.contains("Agree and have it read"));
    let read = w.api(OLE).read_receipt(again.id, &ReadReceipt::default()).await.unwrap();
    assert_eq!((read.total_cents, w.sent()), (Some(10_219), 1));

    // Not an e-invoice as XML, which the app reads itself, nor a file that
    // is no PDF inside.
    for (name, content, why) in [("a.xml", "<?xml version=\"1.0\"?><a/>", "reading-only"), ("a.pdf", "%PDF-1.4\na", "reading-not-opened")] {
        let r = w.api(OLE).upload(vec![(name.into(), content.into())]).await.unwrap().receipts.remove(0);
        assert_eq!(code(w.read(OLE, r.id).await), why);
    }
    assert_eq!(w.sent(), 1);
}

#[tokio::test]
async fn nothing_goes_out_beyond_the_limits() {
    let w = World::ready("limits", "3", "2").await;
    let mut ids = Vec::new();
    for shade in 1..=8 {
        ids.push(w.hand_in(if shade <= 4 { OLE } else { IDA }, shade).await.id);
    }
    // At once: the day's two places go to two of the four.
    w.provider.lock().unwrap().delay = Duration::from_millis(100);
    let (a, b, c, d) = tokio::join!(w.read(OLE, ids[0]), w.read(OLE, ids[1]), w.read(OLE, ids[2]), w.read(OLE, ids[3]));
    let results = [a, b, c, d];
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 2);
    for r in results.into_iter().filter(|r| r.is_err()) {
        assert_eq!(code(r), "reading-day-limit");
    }
    assert_eq!(w.sent(), 2);

    // Another person has a day of their own, but the month is shared.
    w.read(IDA, ids[4]).await.unwrap();
    assert_eq!(code(w.read(IDA, ids[5]).await), "reading-month-limit");
    assert_eq!(w.sent(), 3);
    assert!(w.page(IDA, &format!("/receipts/{}", ids[5])).await.contains("at most 3 pages read per month"));
    assert!(w.page(MARA, "/settings/reading").await.contains("3 of at most 3"));

    // Deleting receipts frees nothing, but forgets what was on them.
    w.api(IDA).delete(ids[4]).await.unwrap();
    assert_eq!(code(w.read(IDA, ids[5]).await), "reading-month-limit");
    let kept: (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), SUM(data <> '' OR sha256 <> '') FROM readings").fetch_one(&w.state.pool).await.unwrap();
    assert_eq!(kept, (3, 2));

    // Last month and yesterday don't count.
    sqlx::query("UPDATE readings SET at = '2026-01-31T12:00:00.000Z'").execute(&w.state.pool).await.unwrap();
    w.read(IDA, ids[5]).await.unwrap();
}

#[tokio::test]
async fn one_photo_is_not_sent_over_and_over() {
    let w = World::ready("tries", "200", "30").await;
    let r = w.hand_in(OLE, 1).await;
    // Twice at the same moment.
    w.provider.lock().unwrap().delay = Duration::from_millis(300);
    w.provider.lock().unwrap().answer = json!({"supplier": null});
    let (a, b) = tokio::join!(w.read(OLE, r.id), async {
        tokio::time::sleep(Duration::from_millis(150)).await;
        w.read(OLE, r.id).await
    });
    assert_eq!((code(a), code(b)), ("reading-problem-unreadable".into(), "reading-running".into()));
    w.provider.lock().unwrap().delay = Duration::ZERO;
    for status in [500, 429] {
        w.provider.lock().unwrap().status = status;
        assert!(w.read(OLE, r.id).await.is_err());
    }
    assert_eq!((code(w.read(OLE, r.id).await), w.sent()), ("reading-tried".into(), 3));
    assert_eq!(w.integration().await, "on", "these may pass");
}

#[tokio::test]
async fn a_refused_key_stops_everything_until_it_is_saved_again() {
    let w = World::ready("paused", "200", "30").await;
    let (a, b) = (w.hand_in(OLE, 1).await, w.hand_in(OLE, 2).await);
    w.provider.lock().unwrap().status = 402;
    assert_eq!(code(w.read(OLE, a.id).await), "reading-problem-payment");
    assert_eq!(code(w.read(OLE, b.id).await), "reading-paused");
    assert_eq!((w.sent(), w.integration().await), (1, "attention".into()));
    assert!(w.page(MARA, "/settings/reading").await.contains("wants a payment"));
    assert!(w.page(OLE, &format!("/receipts/{}", b.id)).await.contains("no longer accepts our access"));

    w.provider.lock().unwrap().status = 200;
    assert_eq!(w.set_up(&[]).await.0, 303);
    w.read(OLE, b.id).await.unwrap();
}

#[tokio::test]
async fn another_provider_asks_for_consent_again() {
    let w = World::ready("chat", "200", "30").await;
    let (a, b) = (w.hand_in(OLE, 1).await, w.hand_in(OLE, 2).await);
    w.read(OLE, a.id).await.unwrap();
    // The same server under another name.
    let url = w.provider_url.replace("127.0.0.1", "localhost");
    let chat = [("provider", "chat"), ("url", url.as_str()), ("model", "eyes-1"), ("key", API_KEY)];
    assert_eq!(w.set_up(&chat).await.0, 303);
    assert_eq!(code(w.api(OLE).read_receipt(b.id, &ReadReceipt::default()).await), "reading-agree-first");
    let agree = ReadReceipt { agree_to_host: Some(w.host.replace("127.0.0.1", "localhost")) };
    assert_eq!(w.api(OLE).read_receipt(b.id, &agree).await.unwrap().supplier, "Baumarkt Nord");
    let p = w.provider.lock().unwrap();
    assert_eq!((p.sent[1]["model"].as_str(), p.sent[1]["messages"][0]["content"][1]["type"].as_str()), (Some("eyes-1"), Some("image_url")));
}

/// A PDF with this many pages, each saying which one it is.
fn pdf(pages: usize) -> Vec<u8> {
    use lopdf::{dictionary, Document, Object, Stream};
    let mut doc = Document::with_version("1.5");
    let tree = doc.new_object_id();
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let mut kids: Vec<Object> = Vec::new();
    for n in 1..=pages {
        let text = doc.add_object(Stream::new(dictionary! {}, format!("BT /F 40 Tf 50 700 Td (Page {n}) Tj ET").into_bytes()));
        kids.push(
            doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => tree, "Contents" => text,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F" => font } },
            })
            .into(),
        );
    }
    doc.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => pages as i64 }.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

/// An ordinary PDF goes out as pictures of its pages, and every page counts.
#[tokio::test]
async fn a_pdf_is_read_page_by_page() {
    let w = World::start("pdf").await;
    assert_eq!(w.set_up(&[("key", API_KEY), ("month_limit", "20"), ("day_limit", "9"), ("max_pages", "4")]).await.0, 303);
    let hand_in = async |pages: usize| w.api(OLE).upload(vec![(format!("{pages}.pdf"), pdf(pages))]).await.unwrap().receipts.remove(0).id;
    let (one, twelve, five) = (hand_in(1).await, hand_in(12).await, hand_in(5).await);
    assert!(w.page(OLE, &format!("/receipts/{one}")).await.contains("Agree and have it read"));

    let read = w.read(OLE, one).await.unwrap();
    assert_eq!((read.pages_read, read.pages_total), (1, 1));
    let read = w.read(OLE, twelve).await.unwrap();
    assert_eq!((read.pages_read, read.pages_total), (4, 12));
    assert!(w.page(OLE, &format!("/receipts/{twelve}")).await.contains("Only 4 of the 12 pages"));
    {
        let p = w.provider.lock().unwrap();
        assert_eq!(p.sent[0]["document"]["type"], "image_url");
        // Our own PDF of four pictures: nothing of the original is in it.
        let sent = p.sent[1]["document"]["document_url"].as_str().unwrap().strip_prefix("data:application/pdf;base64,").unwrap();
        let sent = lopdf::Document::load_mem(&base64::Engine::decode(&base64::engine::general_purpose::STANDARD, sent).unwrap()).unwrap();
        assert_eq!(sent.get_pages().len(), 4);
        assert!(sent.extract_text(&[1]).unwrap_or_default().trim().is_empty());
    }

    // 1 + 4 pages are used, 4 more fit exactly.
    w.read(OLE, five).await.unwrap();
    assert_eq!(code(w.read(OLE, hand_in(2).await).await), "reading-day-limit");
    assert!(w.page(MARA, "/settings/reading").await.contains("9 of at most 20 pages"));

    // More pages allowed: the long one is read again, the short one isn't.
    let more = [("month_limit", "99"), ("day_limit", "99"), ("max_pages", "20")];
    assert_eq!(w.set_up(&more).await.0, 303);
    w.read(OLE, one).await.unwrap();
    assert_eq!(w.sent(), 3);
    assert_eq!(w.read(OLE, twelve).await.unwrap().pages_read, 12);
}
