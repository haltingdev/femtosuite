//! Receipts of tiny-books on the invoices of customers (ADR 102): both
//! apps run, and what lies between them can lose an answer.

#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::Path;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::routing::get;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tiny_books_client::{api::BillOn, TinyBooksClient};
use tiny_core::http::ApiError;
use tiny_orders_client::api::{BillReceipt, InvoiceDetail};
use tiny_orders_client::TinyOrdersClient;

/// Manages receipts and issues invoices.
const BOTH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Manages receipts only.
const RECEIPTS: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Issues invoices, and has handed in receipt 4.
const BILLING: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

/// The switches of ADR 97 are one value per process.
static SWITCHES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
    let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
    let (id, caps) = match token {
        BOTH => (1, vec!["orders.invoices.issue", "books.receipts.manage"]),
        RECEIPTS => (2, vec!["books.receipts.manage"]),
        BILLING => (3, vec!["orders.invoices.issue"]),
        _ => return Err(StatusCode::UNAUTHORIZED),
    };
    Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
        "role": "member", "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps},
        "expires_at": "2099-01-01T00:00:00Z"})))
}

/// tiny-crm with two companies and a contact, and tiny-projects, whose
/// project 5 is for company 2.
async fn fake_apps() -> String {
    async fn project(Path(id): Path<i64>) -> axum::Json<Value> {
        axum::Json(json!({"id": id, "name": "Relaunch", "description": "", "status": "active", "crm_company_id": 2,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"}))
    }
    let company = |id: i64, name: &str| json!({"id": id, "name": name, "created_at": "2026-01-01T00:00:00Z"});
    let companies = json!([company(1, "Zeta Ltd"), company(2, "Acme Ltd")]);
    let contacts = json!([{"id": 7, "company_id": null, "company_name": null, "name": "Jane Roe", "email": "", "phone": "", "notes": "",
        "created_at": "2026-01-01T00:00:00Z"}]);
    serve(
        axum::Router::new()
            .route("/api/v1/health", get(|| async { "{}" }))
            .route("/api/v1/companies", get(|| async move { axum::Json(companies) }))
            .route("/api/v1/contacts", get(|| async move { axum::Json(contacts) }))
            .route("/api/v1/projects/{id}", get(project)),
    )
    .await
}

/// Passes everything on to tiny-orders. While `lost` is set, writes arrive
/// there but their answers don't come back.
async fn line_to(orders: String, lost: Arc<AtomicBool>) -> String {
    let pass = move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
        let (orders, lost) = (orders.clone(), lost.clone());
        async move {
            let mut req = reqwest::Client::new().request(method.clone(), format!("{orders}{uri}")).body(body);
            for name in ["authorization", "content-type"] {
                if let Some(v) = headers.get(name) {
                    req = req.header(name, v);
                }
            }
            let r = req.send().await.unwrap();
            let (status, text) = (r.status(), r.text().await.unwrap());
            if method == Method::POST && lost.load(Ordering::SeqCst) {
                return (StatusCode::BAD_GATEWAY, String::new());
            }
            (status, text)
        }
    };
    serve(axum::Router::new().fallback(pass)).await
}

async fn pool(name: &str, migrator: sqlx::migrate::Migrator) -> SqlitePool {
    let db = std::env::temp_dir().join(format!("tiny-orders-billed-receipts-{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), migrator).await.unwrap()
}

struct World {
    books: String,
    orders: String,
    books_pool: SqlitePool,
    orders_pool: SqlitePool,
    lost: Arc<AtomicBool>,
    http: reqwest::Client,
}

impl World {
    /// Receipts 1 to 4 are checked, 5 is not. 1 belongs to a project of
    /// Acme, 2 can't be deducted, 3 was paid in dollars.
    async fn boot(name: &str) -> World {
        let auth_url = serve(axum::Router::new().route("/api/v1/session", get(session))).await;
        let auth = || tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
        let apps = fake_apps().await;
        let orders_pool = pool(&format!("{name}-orders"), tiny_orders::migrator()).await;
        let crm = tiny_orders::crm::CrmLink::new(apps.clone());
        let (addr, _) = tiny_orders::spawn_ephemeral_with_auth(orders_pool.clone(), crm, auth()).await.unwrap();
        let (orders, lost) = (format!("http://{addr}"), Arc::new(AtomicBool::new(false)));

        let books_pool = pool(&format!("{name}-books"), tiny_books::migrator()).await;
        sqlx::raw_sql(
            "INSERT INTO receipts (id, state, supplier, number, receipt_date, currency, total_cents, booked_cents, tax_case, project_id,
                                   file_id, file_name, file_locked_at, uploaded_by_id)
             VALUES (1, 'checked', 'Paper Ltd', 'R-17', '2027-03-01', 'EUR', 11900, NULL, 'standard', 5, 1, 'a.pdf', '2027-03-02', 9),
                    (2, 'checked', 'Cafe', '', '2027-03-02', 'EUR', 11900, NULL, 'no_deduction', NULL, 2, 'b.pdf', '2027-03-02', 9),
                    (3, 'checked', 'Hoster', 'X', '2027-03-03', 'USD', 10000, 9213, 'reverse_charge', NULL, 3, 'c.pdf', '2027-03-02', 9),
                    (4, 'checked', 'Tools', 'T', '2027-03-04', 'EUR', 11900, NULL, 'standard', NULL, 4, 'd.pdf', '2027-03-02', 3),
                    (5, 'inbox', 'Later', 'L', '2027-03-05', 'EUR', 11900, NULL, 'standard', NULL, 5, 'e.pdf', NULL, 9);
             INSERT INTO receipt_taxes (receipt_id, position, rate_bp, net_cents, tax_cents, gross_cents)
             VALUES (1, 0, 1900, 10000, 1900, 11900), (2, 0, 1900, 10000, 1900, 11900), (3, 0, 0, 10000, 0, 10000),
                    (4, 0, 1900, 10000, 1900, 11900), (5, 0, 1900, 10000, 1900, 11900);",
        )
        .execute(&books_pool)
        .await
        .unwrap();
        let state = tiny_books::AppState::new(books_pool.clone(), "http://127.0.0.1:9", &apps, None)
            .with_billing(&line_to(orders.clone(), lost.clone()).await, &apps);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (addr, _) = tiny_books::serve_on(listener, tiny_books::app_with_auth(state, auth())).unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        World { books: format!("http://{addr}"), orders, books_pool, orders_pool, lost, http }
    }

    fn books(&self, token: &str) -> TinyBooksClient {
        TinyBooksClient::new(&self.books).with_token(token)
    }

    fn orders(&self) -> TinyOrdersClient {
        TinyOrdersClient::new(&self.orders).with_user_token(BOTH)
    }

    async fn invoice(&self, id: i64) -> InvoiceDetail {
        self.orders().get_invoice(id).await.unwrap()
    }

    /// Lines as text, amount and tax.
    async fn lines(&self, id: i64) -> Vec<(String, i64, i64)> {
        self.invoice(id).await.lines.into_iter().map(|l| (l.text, l.net_cents, l.tax_rate_bp)).collect()
    }

    async fn page(&self, base: &str, token: &str, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{base}{path}")).bearer_auth(token).header("accept-language", "en").send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// Status, where it leads, and the page.
    async fn send(&self, base: &str, path: &str, form: &[(&str, &str)]) -> (u16, String, String) {
        let req = self.http.post(format!("{base}{path}")).bearer_auth(BOTH).header("accept-language", "en");
        let r = req.form(form).send().await.unwrap();
        let to = r.headers().get("location").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        (r.status().as_u16(), to, r.text().await.unwrap())
    }

    async fn sql(&self, sql: &'static str) {
        sqlx::raw_sql(sql).execute(&self.orders_pool).await.unwrap();
    }
}

fn company(id: i64) -> BillOn {
    BillOn { crm_company_id: Some(id), ..Default::default() }
}

fn draft(id: i64) -> BillOn {
    BillOn { invoice_id: Some(id), ..Default::default() }
}

/// Status and code of a refusal.
fn refused<T: std::fmt::Debug>(r: Result<T, ApiError>) -> (u16, String) {
    let Err(ApiError::Status { status, body }) = r else {
        panic!("{r:?}");
    };
    let body: Value = serde_json::from_str(&body).unwrap_or_default();
    (status, body["code"].as_str().unwrap_or_default().to_string())
}

#[tokio::test]
async fn a_receipt_becomes_a_line_and_is_free_again_without_it() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("line").await;
    let books = w.books(BOTH);
    assert_eq!(books.billed_on(1).await.unwrap(), None);

    // The net amount, with the invoice's tax.
    let first = books.bill_on(1, &company(2)).await.unwrap();
    assert_eq!((first.net_cents, first.currency.as_str(), first.status.as_str(), &first.number), (10_000, "EUR", "draft", &None));
    let made = w.invoice(first.invoice_id).await;
    assert_eq!((made.invoice.crm_company_id, made.invoice.net_cents, made.invoice.tax_cents), (Some(2), 10_000, 1_900));
    assert_eq!(w.lines(first.invoice_id).await, [("Paper Ltd, Beleg R-17 vom 01.03.2027".to_string(), 10_000, 1_900)]);
    assert_eq!(books.billed_on(1).await.unwrap().as_ref(), Some(&first));

    // What isn't deducted is passed on in full, and dollars as what they cost.
    let text = BillOn { text: " Lunch ".into(), ..draft(first.invoice_id) };
    assert_eq!(books.bill_on(2, &text).await.unwrap().net_cents, 11_900);
    assert_eq!(books.bill_on(3, &draft(first.invoice_id)).await.unwrap().net_cents, 9_213);
    let lines = w.lines(first.invoice_id).await;
    assert_eq!((lines.len(), lines[1].0.as_str()), (3, "Lunch"));

    // Once only, wherever.
    for target in [company(1), draft(first.invoice_id)] {
        assert_eq!(refused(books.bill_on(1, &target).await), (409, "billing-already".into()));
    }
    assert_eq!(w.orders().list_invoices().await.unwrap().len(), 1, "no empty draft stays behind");

    // Saving the draft keeps, changes or drops them, but takes no others.
    let detail = serde_json::to_value(w.invoice(first.invoice_id).await).unwrap();
    let line = |kind: &str, id: i64| json!({"text": "Paper", "quantity_milli": 1000, "unit": "flat", "unit_price_cents": 12_000, "tax": "19", "source_kind": kind, "source_ids": [id]});
    let save = |lines: Vec<Value>| {
        let body = json!({"crm_company_id": 2, "currency": "EUR", "tax_case": "standard", "due_date": detail["due_date"], "note": "", "lines": lines});
        let req = w.http.put(format!("{}/api/v1/invoices/{}", w.orders, first.invoice_id)).bearer_auth(BOTH).json(&body);
        async move {
            let r = req.send().await.unwrap();
            (r.status().as_u16(), r.json::<Value>().await.unwrap()["code"].as_str().unwrap_or_default().to_string())
        }
    };
    let fixed = (400, "receipt-lines-fixed".to_string());
    assert_eq!(save(vec![line("receipt", 1), line("receipt", 4)]).await, fixed);
    assert_eq!(save(vec![line("receipt", 1), line("receipt", 1)]).await, fixed);
    assert_eq!(save(vec![line("receipt", 1)]).await.0, 200);
    assert_eq!(books.billed_on(1).await.unwrap().unwrap().net_cents, 12_000, "as it is on the draft now");
    assert_eq!(books.billed_on(2).await.unwrap(), None, "its line is gone");
    let again = books.bill_on(2, &company(1)).await.unwrap();
    assert_ne!(again.invoice_id, first.invoice_id);

    // A deleted draft gives back what was on it, a cancelled one too.
    let delete = w.http.delete(format!("{}/api/v1/invoices/{}", w.orders, first.invoice_id)).bearer_auth(BOTH);
    assert!(delete.send().await.unwrap().status().is_success());
    assert_eq!(books.billed_on(1).await.unwrap(), None);
    w.orders().set_invoice_status(again.invoice_id, "cancelled").await.unwrap();
    assert_eq!(books.billed_on(2).await.unwrap(), None);
    books.bill_on(2, &company(1)).await.unwrap();
}

#[tokio::test]
async fn an_issued_invoice_keeps_it_until_it_is_credited_in_full() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("issued").await;
    let books = w.books(BOTH);
    let id = books.bill_on(1, &company(2)).await.unwrap().invoice_id;
    assert_eq!(id, 1);
    w.sql("UPDATE invoices SET status = 'sent', number = 'RE-1', issued_at = '2027-03-10' WHERE id = 1").await;
    assert_eq!(books.billed_on(1).await.unwrap().unwrap().number.as_deref(), Some("RE-1"));
    let (_, html) = w.page(&w.books, BOTH, "/receipts/1").await;
    assert!(html.contains("invoice RE-1") && html.contains("/invoices/1\""), "{html}");
    assert_eq!(refused(books.bill_on(2, &draft(id)).await), (409, "billing-draft-gone".into()));
    assert_eq!(refused(books.bill_on(2, &draft(99)).await), (409, "billing-draft-gone".into()));

    // A credit note copies the lines; that isn't billing them again.
    let r = w.http.post(format!("{}/api/v1/invoices/1/credit-notes", w.orders)).bearer_auth(BOTH).json(&json!({})).send().await.unwrap();
    let note = r.json::<Value>().await.unwrap();
    assert_eq!(note["lines"][0]["source_kind"], "receipt", "{note}");
    assert_eq!(books.billed_on(1).await.unwrap().unwrap().invoice_id, 1);
    let to_note = BillReceipt {
        receipt_id: 2,
        text: "Lunch".into(),
        net_cents: 1,
        currency: "EUR".into(),
        invoice_id: note["id"].as_i64(),
        ..Default::default()
    };
    assert_eq!(refused(w.orders().bill_receipt(&to_note).await), (400, "receipt-line-invalid".into()));
    w.sql("UPDATE invoices SET status = 'cancelled' WHERE id = 1").await;
    assert_eq!(books.billed_on(1).await.unwrap(), None);
    books.bill_on(1, &company(2)).await.unwrap();
}

#[tokio::test]
async fn of_two_people_at_once_one_bills_it() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("race").await;
    let (a, b, c) = (w.books(BOTH), w.books(BOTH), w.books(BOTH));
    let (to_1, to_2) = (company(1), company(2));
    let done = tokio::join!(a.bill_on(1, &to_1), b.bill_on(1, &to_2), c.bill_on(1, &to_2));
    let done = [done.0, done.1, done.2];
    assert_eq!(done.iter().filter(|r| r.is_ok()).count(), 1, "{done:?}");
    for r in done.into_iter().filter(Result::is_err) {
        assert_eq!(refused(r), (409, "billing-already".into()));
    }
    let on: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM invoice_lines WHERE source_kind = 'receipt'").fetch_one(&w.orders_pool).await.unwrap();
    assert_eq!((on, w.orders().list_invoices().await.unwrap().len()), (1, 1), "the others left no draft");

    // The database holds it too, should the code ever not look.
    let twice = sqlx::raw_sql(
        "INSERT INTO invoice_lines (invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category, source_kind, source_ids, net_cents)
         SELECT invoice_id, 9, text, 1000, 'flat', 1, 'S', source_kind, source_ids, 1 FROM invoice_lines",
    );
    assert!(twice.execute(&w.orders_pool).await.unwrap_err().to_string().contains("billed already"));
}

#[tokio::test]
async fn a_lost_answer_leaves_no_doubt_afterwards() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("lost").await;
    w.lost.store(true, Ordering::SeqCst);
    let (status, to, _) = w.send(&w.books, "/billing/1", &[("target", "company:2"), ("text", "")]).await;
    assert_eq!((status, to.as_str()), (303, "/receipts/1?done=billing-unknown"));
    assert_eq!(refused(w.books(BOTH).bill_on(4, &company(2)).await).0, 503);
    w.lost.store(false, Ordering::SeqCst);

    // It had arrived, so it is on the invoice and stays there once.
    let (_, html) = w.page(&w.books, BOTH, &to).await;
    assert!(html.contains("did not answer in time") && html.contains("on an invoice draft with"), "{html}");
    assert_eq!(refused(w.books(BOTH).bill_on(4, &company(2)).await), (409, "billing-already".into()));
}

#[tokio::test]
async fn who_may_bill_what() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("who").await;
    assert_eq!(refused(w.books(RECEIPTS).bill_on(1, &company(1)).await).0, 403);
    assert_eq!(w.page(&w.books, RECEIPTS, "/billing/1").await.0, 403);
    // Someone else's receipt doesn't exist for them; their own does.
    assert_eq!(refused(w.books(BILLING).bill_on(1, &company(1)).await).0, 404);
    assert_eq!(refused(w.books(BILLING).billed_on(1).await).0, 404);
    assert_eq!(w.page(&w.books, BILLING, "/billing/1").await.0, 404);
    w.books(BILLING).bill_on(4, &company(1)).await.unwrap();
    assert!(w.books(RECEIPTS).billed_on(4).await.unwrap().is_some(), "every member may read invoices");
    // The rule holds in tiny-orders, whatever tiny-books thinks.
    let line = BillReceipt {
        receipt_id: 2,
        text: "Lunch".into(),
        net_cents: 1,
        currency: "EUR".into(),
        crm_company_id: Some(1),
        ..Default::default()
    };
    assert_eq!(refused(TinyOrdersClient::new(&w.orders).with_user_token(RECEIPTS).bill_receipt(&line).await).0, 403);

    assert_eq!(refused(w.books(BOTH).bill_on(5, &company(1)).await), (409, "billing-not-checked".into()));
    assert_eq!(refused(w.books(BOTH).bill_on(1, &BillOn::default()).await), (400, "billing-target-required".into()));
    let dollars = w.orders().bill_receipt(&BillReceipt { currency: "USD".into(), ..line }).await.unwrap();
    assert_eq!(refused(w.books(BOTH).bill_on(1, &draft(dollars.invoice_id)).await), (409, "billing-other-currency".into()));
}

#[tokio::test]
async fn the_pages_lead_from_the_receipt_to_the_invoice_and_back() {
    let _alone = SWITCHES.lock().await;
    switch_off(&[]);
    let w = World::boot("pages").await;
    let start = "href=\"/billing/1\"";
    assert!(w.page(&w.books, BOTH, "/receipts/1").await.1.contains(start));
    assert!(!w.page(&w.books, RECEIPTS, "/receipts/1").await.1.contains(start));
    assert!(!w.page(&w.books, BOTH, "/receipts/5").await.1.contains("/billing/5"));

    // The project's customer is chosen already, or their open draft.
    let (_, html) = w.page(&w.books, BOTH, "/billing/1").await;
    assert!(html.contains("<option value=\"company:2\" selected>New draft for Acme Ltd</option>") && html.contains("Jane Roe"), "{html}");
    assert!(html.contains("Paper Ltd, Beleg R-17 vom 01.03.2027") && html.contains("net amount"), "{html}");
    let id = w.books(BOTH).bill_on(2, &company(2)).await.unwrap().invoice_id;
    let (_, html) = w.page(&w.books, BOTH, "/billing/1").await;
    assert!(html.contains(&format!("<option value=\"invoice:{id}\" selected>Draft {id} for Acme Ltd</option>")), "{html}");

    let (status, _, html) = w.send(&w.books, "/billing/1", &[("target", ""), ("text", "My words")]).await;
    assert!(status == 422 && html.contains("value=\"My words\"") && html.contains("role=\"alert\""), "{html}");
    let (status, to, _) = w.send(&w.books, "/billing/1", &[("target", &format!("invoice:{id}")), ("text", "My words")]).await;
    assert_eq!((status, to.as_str()), (303, "/receipts/1?done=billed"));
    let (_, html) = w.page(&w.books, BOTH, &to).await;
    assert!(html.contains("role=\"status\"") && html.contains(&format!("/invoices/{id}\"")) && !html.contains(start), "{html}");
    assert_eq!(w.send(&w.books, "/billing/1", &[("target", "company:1")]).await.0, 409);

    // From the draft back to the receipt, and saving it there keeps the line.
    let (_, html) = w.page(&w.orders, BOTH, &format!("/invoices/{id}")).await;
    assert!(html.contains("/receipts/1\">View receipt</a>"), "{html}");

    // Reopened: it can't be billed, but still says where it is.
    sqlx::raw_sql("UPDATE receipts SET state = 'inbox' WHERE id = 1").execute(&w.books_pool).await.unwrap();
    assert!(w.page(&w.books, BOTH, "/receipts/1").await.1.contains("on an invoice draft with"));

    // Without the switch, or without tiny-orders, nothing mentions it.
    for off in ["books.billing", "orders"] {
        switch_off(&[off]);
        let (status, html) = w.page(&w.books, BOTH, "/receipts/4").await;
        assert!(status == 200 && !html.contains("Bill on"), "{off}: {html}");
    }
    switch_off(&["books.billing"]);
    assert_eq!(w.page(&w.books, BOTH, "/billing/4").await.0, 404);
    assert_eq!(refused(w.books(BOTH).billed_on(1).await).0, 404);
    assert_eq!(w.lines(id).await.len(), 2, "what is on an invoice stays");
    switch_off(&["books"]);
    assert!(!w.page(&w.orders, BOTH, &format!("/invoices/{id}")).await.1.contains("View receipt"));
    switch_off(&[]);
}

/// Migration 0023 rebuilds the table of the lines: those of an issued
/// invoice come through as they were, and stay locked.
#[tokio::test]
async fn lines_from_before_come_through_the_upgrade() {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    let path = std::env::temp_dir().join(format!("tiny-orders-billed-receipts-upgrade-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true).foreign_keys(true);
    let db = SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
    let full = tiny_orders::migrator();
    let mut before = tiny_orders::migrator();
    before.migrations = full.migrations.iter().filter(|m| m.version < 23).cloned().collect::<Vec<_>>().into();
    before.run(&db).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO service_types (id, name) VALUES (4, 'Design');
         INSERT INTO invoices (id, due_date, crm_company_id, status) VALUES (1, '2027-01-01', 1, 'draft');
         INSERT INTO invoice_lines (id, invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category, tax_rate_bp,
                                    exemption_reason, source_kind, source_ids, net_cents, service_type_id)
         VALUES (8, 1, 1, 'Hours', 1500, 'h', 100, 'S', 1900, 'none', 'time_entries', '3,4', 150, 4);
         UPDATE invoices SET status = 'sent', number = 'RE-1', issued_at = '2026-12-01' WHERE id = 1;",
    )
    .execute(&db)
    .await
    .unwrap();
    let all = "SELECT json_array(id, invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category, tax_rate_bp,
                                 exemption_reason, source_kind, source_ids, net_cents, service_type_id, rate_id) FROM invoice_lines";
    let old: Vec<String> = sqlx::query_scalar(all).fetch_all(&db).await.unwrap();
    full.run(&db).await.unwrap();
    assert_eq!(sqlx::query_scalar::<_, String>(all).fetch_all(&db).await.unwrap(), old);
    for write in ["UPDATE invoice_lines SET text = 'x'", "DELETE FROM invoice_lines"] {
        assert!(sqlx::raw_sql(write).execute(&db).await.unwrap_err().to_string().contains("locked"), "{write}");
    }
    let _ = std::fs::remove_file(&path);
}
