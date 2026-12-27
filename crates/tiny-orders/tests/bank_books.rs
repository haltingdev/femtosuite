//! Outgoing payments of a statement go on to tiny-books (ADR 98), as the
//! person who imports it, and only if they manage receipts there.

#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use axum::http::HeaderMap;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tiny_orders_api::{BankImport, PassedOn};

/// Records payments and manages receipts.
const BOTH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Records payments only.
const BILLING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

async fn fake_auth() -> String {
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, caps) = match token {
            BOTH => (1, vec!["orders.payments.record", "books.receipts.manage"]),
            BILLING => (2, vec!["orders.payments.record"]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": "member", "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = axum::Router::new().route("/api/v1/session", axum::routing::get(session));
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

async fn pool(name: &str, migrator: sqlx::migrate::Migrator) -> SqlitePool {
    let db = std::env::temp_dir().join(format!("tiny-orders-bank-books-{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), migrator).await.unwrap()
}

struct World {
    orders: String,
    books: SqlitePool,
    server: tokio::task::JoinHandle<()>,
    http: reqwest::Client,
}

impl World {
    async fn boot(name: &str) -> World {
        let auth_url = fake_auth().await;
        let auth = || tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
        let books = pool(&format!("{name}-books"), tiny_books::migrator()).await;
        let state = tiny_books::AppState::new(books.clone(), "http://127.0.0.1:9", "http://127.0.0.1:9", None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (addr, server) = tiny_books::serve_on(listener, tiny_books::app_with_auth(state, auth())).unwrap();
        let orders = pool(&format!("{name}-orders"), tiny_orders::migrator()).await;
        let crm = tiny_orders::crm::CrmLink::new("http://127.0.0.1:9");
        let (orders, _) = tiny_orders::spawn_ephemeral_with_books(orders, crm, auth(), &format!("http://{addr}")).await.unwrap();
        World { orders: format!("http://{orders}"), books, server, http: reqwest::Client::new() }
    }

    async fn import(&self, token: &str, query: &str, file: &str) -> BankImport {
        let url = format!("{}/api/v1/bank/imports{query}", self.orders);
        let r = self.http.post(url).bearer_auth(token).body(file.to_string()).send().await.unwrap();
        assert!(r.status().is_success(), "{}", r.text().await.unwrap());
        r.json().await.unwrap()
    }

    /// Through the page; what it says afterwards.
    async fn upload(&self, token: &str, file: &str) -> String {
        let part = reqwest::multipart::Part::bytes(file.as_bytes().to_vec()).file_name("statement");
        let form = reqwest::multipart::Form::new().part("file", part);
        let url = format!("{}/bank/import", self.orders);
        self.http.post(url).bearer_auth(token).multipart(form).send().await.unwrap().text().await.unwrap()
    }

    async fn payees(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT payee_name FROM bank_transactions ORDER BY id").fetch_all(&self.books).await.unwrap()
    }
}

/// One payment in and two out, with this text on the second.
fn camt(text: &str) -> String {
    let entry = |kind: &str, party: &str, amount: &str, name: &str, purpose: &str| {
        format!(
            r#"<Ntry><Amt Ccy="EUR">{amount}</Amt><CdtDbtInd>{kind}</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts><BookgDt><Dt>2026-03-01</Dt></BookgDt>
<NtryDtls><TxDtls><RltdPties><{party}><Pty><Nm>{name}</Nm></Pty></{party}></RltdPties><RmtInf><Ustrd>{purpose}</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>"#
        )
    };
    format!(
        r#"<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08"><BkToCstmrStmt><Stmt>
<Acct><Id><IBAN>DE89370400440532013000</IBAN></Id></Acct>{}{}{}</Stmt></BkToCstmrStmt></Document>"#,
        entry("CRDT", "Dbtr", "10.00", "Customer", "Invoice"),
        entry("DBIT", "Cdtr", "50.00", "Landlord", "Rent"),
        entry("DBIT", "Cdtr", "20.00", "Hoster", text),
    )
}

/// The switches of ADR 97 are one value per process.
static SWITCHES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

#[tokio::test]
async fn outgoing_payments_go_to_tiny_books_as_the_person() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("pass").await;
    // Someone without a say over receipts: as before, nothing leaves.
    let done = w.import(BILLING, "", &camt("Server")).await;
    assert_eq!((done.added, done.outgoing, done.books), (1, 2, None));
    assert!(w.payees().await.is_empty());
    let html = w.upload(BILLING, &camt("Server")).await;
    assert!(html.contains("2 outgoing payments were not stored") && !html.contains("were passed on"), "{html}");

    let passed = |added, known, similar| Some(PassedOn { added, known, similar, failed: false });
    let done = w.import(BOTH, "", &camt("Server")).await;
    assert_eq!((done.known, done.outgoing, done.books), (1, 2, passed(2, 0, 0)));
    assert_eq!(w.payees().await, ["Landlord", "Hoster"]);
    let by: String = sqlx::query_scalar("SELECT DISTINCT imported_by FROM bank_transactions").fetch_one(&w.books).await.unwrap();
    assert_eq!(by, "u1@example.com");
    assert_eq!(w.import(BOTH, "", &camt("Server")).await.books, passed(0, 2, 0));
    // Worded differently, as in another export.
    assert_eq!(w.import(BOTH, "", &camt("Server March")).await.books, passed(0, 1, 1));
    let html = w.upload(BOTH, &camt("Server March")).await;
    assert!(html.contains("1 outgoing payment was already in Tiny Books") && html.contains("name=\"take_similar\""), "{html}");
    assert!(!html.contains("not stored"), "{html}");
    assert_eq!(w.import(BOTH, "?take_similar=true", &camt("Server March")).await.books, passed(1, 1, 0));

    // A CSV says before what will happen.
    let csv = "Date;Amount;Payer;Purpose\n2026-03-09;-7.00;Cafe;Lunch\n";
    let html = w.upload(BOTH, csv).await;
    assert!(html.contains("1 outgoing payment will be passed on to Tiny Books"), "{html}");
    assert_eq!(w.payees().await.len(), 3, "a preview stores nothing");
    let html = w.upload(BILLING, csv).await;
    assert!(html.contains("1 outgoing payment will not be stored"), "{html}");
}

#[tokio::test]
async fn without_tiny_books_the_import_works_and_says_what_is_missing() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("down").await;
    w.server.abort();
    let _ = w.server.await;
    let w = World { server: tokio::spawn(async {}), ..w };
    let done = w.import(BOTH, "", &camt("Server")).await;
    assert_eq!((done.added, done.outgoing, done.books), (1, 2, Some(PassedOn { failed: true, ..Default::default() })));
    let html = w.upload(BOTH, &camt("Server")).await;
    assert!(html.contains("1 was already there") && html.contains("could not all be passed on"), "{html}");
}

#[tokio::test]
async fn an_org_without_it_is_not_told_that_something_failed() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("off").await;
    for off in ["books", "books.bank"] {
        switch_off(&[off]);
        let done = w.import(BOTH, "", &camt("Server")).await;
        assert_eq!((done.outgoing, done.books), (2, None), "{off}");
        let html = w.upload(BOTH, &camt("Server")).await;
        assert!(html.contains("2 outgoing payments were not stored") && !html.contains("passed on"), "{off}: {html}");
    }
    assert!(w.payees().await.is_empty());
    switch_off(&[]);
    assert_eq!(w.import(BOTH, "", &camt("Server")).await.books.unwrap().added, 2, "back again");
}
