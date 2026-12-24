//! Credit notes and payments (plan customer-billing.md step 4, B11,
//! B12, B18–B21), through the REST API with tiny-auth faked: payments
//! need `orders.payments.record`, credit notes `orders.invoices.issue`;
//! the status follows the balance; a partial credit note takes back at
//! most what is left per tax rate. Also the upgrade: invoices marked
//! paid before payments existed get one payment.

use std::borrow::Cow;
use std::str::FromStr;

use axum::http::HeaderMap;
use reqwest::Method;
use serde_json::{json, Value};

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Holds `orders.invoices.issue`.
const BILLING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Holds `orders.payments.record`.
const CASH: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const MEMBER: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, caps) = match token {
            ADMIN => (1, "admin", vec![]),
            BILLING => (2, "member", vec!["orders.invoices.issue"]),
            CASH => (3, "member", vec!["orders.payments.record"]),
            MEMBER => (4, "member", vec![]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": [10], "capabilities": caps},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let app = axum::Router::new().route("/api/v1/session", get(session));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

struct World {
    base: String,
    http: reqwest::Client,
}

impl World {
    async fn send(&self, token: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.request(method, format!("{}/api/v1{path}", self.base)).bearer_auth(token).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
    async fn page(&self, token: &str, path: &str) -> String {
        self.http.get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap().text().await.unwrap()
    }
}

fn line(text: &str, cents: i64, tax: &str) -> Value {
    json!({"text": text, "quantity_milli": 1000, "unit": "flat", "unit_price_cents": cents, "tax": tax,
           "exemption_reason": "", "source_kind": "", "source_ids": []})
}

fn draft(lines: Vec<Value>) -> Value {
    json!({"crm_company_id": 1, "currency": "EUR", "tax_case": "standard", "service_from": "2026-11-01",
           "service_to": "2026-11-30", "due_date": "2027-01-15", "note": "", "lines": lines})
}

/// An issued invoice: 100.00 at 19 % and 20.00 at 7 %, 140.40 gross.
async fn issued_invoice(pool: &sqlx::SqlitePool) -> i64 {
    let inv = tiny_orders::db::create_invoice(pool, &tiny_orders_api::CreateInvoice { crm_company_id: Some(1), ..Default::default() })
        .await
        .unwrap();
    let d: tiny_orders_api::InvoiceDraft =
        serde_json::from_value(draft(vec![line("Work", 10_000, "19"), line("Books", 2_000, "7")])).unwrap();
    tiny_orders::db::save_draft(pool, inv.id, &d).await.unwrap();
    let issued = tiny_orders::db::issue_invoice(pool, inv.id, "{}").await.unwrap();
    assert_eq!(issued.amount_cents, 14_040);
    inv.id
}

#[tokio::test]
async fn payments_and_credit_notes_move_the_balance() {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-orders-billing-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_orders::migrator()).await.unwrap();
    let id = issued_invoice(&pool).await;
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
    let crm = tiny_orders::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_orders::spawn_ephemeral_with_auth(pool.clone(), crm, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };
    let payments = format!("/invoices/{id}/payments");

    // Payments need their own capability (B20), issuing rights or not.
    let pay = |cents: i64| json!({"paid_on": "2026-12-10", "amount_cents": cents, "note": "bank"});
    assert_eq!(w.send(MEMBER, Method::POST, &payments, pay(5_000)).await.0, 403);
    assert_eq!(w.send(BILLING, Method::POST, &payments, pay(5_000)).await.0, 403);
    assert_eq!(w.send(BILLING, Method::PUT, &format!("/invoices/{id}/status"), json!({"status": "paid"})).await.0, 403);
    let (s, d) = w.send(CASH, Method::POST, &payments, pay(5_000)).await;
    assert_eq!(s, 200, "{d}");
    assert_eq!((d["status"].as_str(), d["balance"]["open_cents"].as_i64()), (Some("sent"), Some(9_040)), "partly paid");
    let (s, d) = w.send(CASH, Method::POST, &payments, json!({"paid_on": "10.12.2026", "amount_cents": 1})).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("payment-date-invalid")));
    let (s, d) = w.send(CASH, Method::POST, &payments, pay(-1)).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("payment-refund-too-high")), "nothing is owed back");

    // The status endpoint pays the rest; a mistaken payment goes again (B19).
    let (s, d) = w.send(CASH, Method::PUT, &format!("/invoices/{id}/status"), json!({"status": "paid"})).await;
    assert_eq!((s, d["status"].as_str(), d["balance"]["open_cents"].as_i64()), (200, Some("paid"), Some(0)));
    let last = d["payments"][1]["id"].as_i64().unwrap();
    assert_eq!(d["payments"][1]["amount_cents"].as_i64(), Some(9_040));
    assert_eq!(w.send(BILLING, Method::DELETE, &format!("{payments}/{last}"), json!({})).await.0, 403);
    let (s, d) = w.send(CASH, Method::DELETE, &format!("{payments}/{last}"), json!({})).await;
    assert_eq!((s, d["status"].as_str(), d["payments"].as_array().unwrap().len()), (200, Some("sent"), 1), "open again");
    assert_eq!(w.send(CASH, Method::DELETE, &format!("{payments}/{last}"), json!({})).await.0, 404);

    // A partial credit note: a draft with the invoice's lines, lowered (B18).
    let credits = format!("/invoices/{id}/credit-notes");
    assert_eq!(w.send(CASH, Method::POST, &credits, json!({})).await.0, 403);
    let (s, c) = w.send(BILLING, Method::POST, &credits, json!({})).await;
    assert_eq!(s, 200, "{c}");
    assert_eq!((c["kind"].as_str(), c["status"].as_str(), c["corrects_id"].as_i64()), (Some("credit_note"), Some("draft"), Some(id)));
    assert_eq!(c["lines"].as_array().unwrap().len(), 2, "the invoice's lines to start from");
    let cid = c["id"].as_i64().unwrap();
    // More than the invoice had at a rate, or a rate it didn't have: refused on issue.
    for lines in [vec![line("Work", 10_001, "19")], vec![line("Work", 1_000, "zero")]] {
        assert_eq!(w.send(BILLING, Method::PUT, &format!("/invoices/{cid}"), draft(lines)).await.0, 200);
        let (s, e) = w.send(BILLING, Method::POST, &format!("/invoices/{cid}/issue"), json!({})).await;
        assert_eq!((s, e["code"].as_str()), (400, Some("credit-exceeds-invoice")));
    }
    // Moving the recipient is ignored: a credit note keeps its invoice's.
    let mut lowered = draft(vec![line("Work, 3 h less", 3_000, "19")]);
    lowered["crm_company_id"] = json!(99);
    assert_eq!(w.send(BILLING, Method::PUT, &format!("/invoices/{cid}"), lowered).await.0, 200);
    let (s, c) = w.send(BILLING, Method::POST, &format!("/invoices/{cid}/issue"), json!({})).await;
    assert_eq!(s, 200, "{c}");
    assert!(c["number"].as_str().unwrap().starts_with("GS-"), "{c}");
    assert_eq!((c["amount_cents"].as_i64(), c["crm_company_id"].as_i64()), (Some(3_570), Some(1)));
    assert_eq!(w.send(BILLING, Method::PUT, &format!("/invoices/{cid}/status"), json!({"status": "cancelled"})).await.0, 400);
    assert_eq!(w.send(CASH, Method::POST, &format!("/invoices/{cid}/payments"), pay(100)).await.1["code"], "payment-on-credit-note");

    let (_, d) = w.send(MEMBER, Method::GET, &format!("/invoices/{id}"), Value::Null).await;
    assert_eq!(
        (d["status"].as_str(), d["balance"]["credited_cents"].as_i64(), d["balance"]["open_cents"].as_i64()),
        (Some("sent"), Some(3_570), Some(14_040 - 3_570 - 5_000))
    );
    assert_eq!(d["credit_notes"][0]["number"], c["number"]);
    let (s, e) = w.send(BILLING, Method::POST, &credits, json!({"full": true})).await;
    assert_eq!((s, e["code"].as_str()), (400, Some("credit-full-after-partial")));

    // Paying the rest makes it paid; crediting the rest of the 19 %
    // and all of the 7 % group cancels it, with the overpayment owed back.
    assert_eq!(w.send(CASH, Method::POST, &payments, pay(14_040 - 3_570 - 5_000)).await.1["status"], "paid");
    let (_, c2) = w.send(BILLING, Method::POST, &credits, json!({})).await;
    let c2id = c2["id"].as_i64().unwrap();
    let rest = draft(vec![line("Work", 7_000, "19"), line("Books", 2_000, "7")]);
    assert_eq!(w.send(BILLING, Method::PUT, &format!("/invoices/{c2id}"), rest).await.0, 200);
    assert_eq!(w.send(ADMIN, Method::POST, &format!("/invoices/{c2id}/issue"), json!({})).await.0, 200);
    let (_, d) = w.send(MEMBER, Method::GET, &format!("/invoices/{id}"), Value::Null).await;
    assert_eq!(
        (d["status"].as_str(), d["balance"]["open_cents"].as_i64()),
        (Some("cancelled"), Some(-10_470)),
        "all that was paid is owed back: {d}"
    );
    assert_eq!(w.send(BILLING, Method::POST, &credits, json!({})).await.1["code"], "credit-fully-credited");
    let (s, d) = w.send(CASH, Method::POST, &payments, pay(-10_470)).await;
    assert_eq!((s, d["status"].as_str(), d["balance"]["open_cents"].as_i64()), (200, Some("cancelled"), Some(0)), "refunded");

    // Dashboard: nothing outstanding from this invoice any more.
    let (_, stats) = w.send(MEMBER, Method::GET, "/stats", Value::Null).await;
    assert_eq!(stats["outstanding"], json!([]), "{stats}");
    let page = w.page(MEMBER, &format!("/invoices/{cid}")).await;
    assert!(
        page.contains(c["number"].as_str().unwrap()) && page.contains(&format!("href=\"/invoices/{id}\"")),
        "links back to the invoice"
    );
    let page = w.page(CASH, &format!("/invoices/{id}")).await;
    assert!(page.contains("id=\"payments\"") && !page.contains("name=\"amount\""), "settled: no form");

    // The pages of an open invoice: the balance for everyone, the forms by right.
    let open = issued_invoice(&pool).await;
    let page = w.page(MEMBER, &format!("/invoices/{open}")).await;
    assert!(page.contains("id=\"payments\"") && !page.contains("name=\"amount\"") && !page.contains("/credit-notes\""));
    let page = w.page(CASH, &format!("/invoices/{open}")).await;
    assert!(page.contains("name=\"amount\"") && !page.contains("/credit-notes\""), "the payment form only");
    let page = w.page(BILLING, &format!("/invoices/{open}")).await;
    assert!(!page.contains("name=\"amount\"") && page.contains(&format!("/web/invoices/{open}/credit-notes\"")), "credit notes only");
    let (_, stats) = w.send(MEMBER, Method::GET, "/stats", Value::Null).await;
    assert_eq!(stats["outstanding"], json!([{"currency": "EUR", "cents": 14_040}]), "{stats}");
    let _ = std::fs::remove_file(&db);
}

#[tokio::test]
async fn invoices_paid_before_payments_existed_get_one_payment() {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    let path = std::env::temp_dir().join(format!("tiny-orders-payments-upgrade-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let options = SqliteConnectOptions::from_str(&format!("sqlite:{}", path.display())).unwrap().create_if_missing(true).foreign_keys(true);
    let pool = SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
    let full = tiny_orders::migrator();
    let before = full.migrations.iter().position(|m| m.description.contains("credit notes payments")).expect("migration 0012");
    let mut old = tiny_orders::migrator();
    old.migrations = Cow::Owned(full.migrations[..before].to_vec());
    old.run(&pool).await.unwrap();
    for (number, status) in [("RE-2026-0001", "paid"), ("RE-2026-0002", "sent")] {
        sqlx::query(
            "INSERT INTO invoices (number, status, crm_company_id, net_cents, tax_cents, amount_cents, issued_at, due_date)
             VALUES (?1, ?2, 1, 1000, 190, 1190, '2026-11-02', '2026-11-16')",
        )
        .bind(number)
        .bind(status)
        .execute(&pool)
        .await
        .unwrap();
    }
    full.run(&pool).await.unwrap();
    let paid = tiny_orders::db::get_invoice(&pool, 1).await.unwrap();
    let p = tiny_orders::db::payments(&pool, 1).await.unwrap();
    assert_eq!(p.iter().map(|p| (p.paid_on.as_str(), p.amount_cents)).collect::<Vec<_>>(), vec![("2026-11-02", 1190)]);
    assert_eq!(tiny_orders::db::balance(&pool, &paid).await.unwrap().unwrap().open_cents, 0);
    assert!(tiny_orders::db::payments(&pool, 2).await.unwrap().is_empty());
    assert_eq!(paid.kind, "invoice");
    let _ = std::fs::remove_file(&path);
}

/// Partial credit notes round their tax together (ADR 69): three times
/// 3.50 takes back exactly the 12.50 of an invoice over 10.50 net.
#[tokio::test]
async fn partial_credits_take_back_exactly_the_invoice() {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-orders-credit-cents-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_orders::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
    let crm = tiny_orders::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_orders::spawn_ephemeral_with_auth(pool.clone(), crm, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };

    let create = tiny_orders_api::CreateInvoice { crm_company_id: Some(1), ..Default::default() };
    let inv = tiny_orders::db::create_invoice(&pool, &create).await.unwrap();
    let input: tiny_orders_api::InvoiceDraft = serde_json::from_value(draft(vec![line("Work", 1_050, "19")])).unwrap();
    tiny_orders::db::save_draft(&pool, inv.id, &input).await.unwrap();
    let issued = tiny_orders::db::issue_invoice(&pool, inv.id, "{}").await.unwrap();
    assert_eq!(issued.amount_cents, 1_250);

    let mut taxes = Vec::new();
    for _ in 0..3 {
        let (s, credit) = w.send(BILLING, Method::POST, &format!("/invoices/{}/credit-notes", inv.id), json!({})).await;
        assert_eq!(s, 200, "{credit}");
        let id = credit["id"].as_i64().unwrap();
        let (s, saved) = w.send(BILLING, Method::PUT, &format!("/invoices/{id}"), draft(vec![line("Part", 350, "19")])).await;
        assert_eq!(s, 200, "{saved}");
        let (s, done) = w.send(BILLING, Method::POST, &format!("/invoices/{id}/issue"), json!({})).await;
        assert_eq!(s, 200, "{done}");
        // The draft already showed the tax it is issued with.
        assert_eq!(saved["groups"], done["groups"]);
        assert_eq!(done["groups"][0]["tax_cents"], done["tax_cents"]);
        taxes.push(done["tax_cents"].as_i64().unwrap());
    }
    assert_eq!(taxes, [67, 66, 67]);
    let (_, after) = w.send(BILLING, Method::GET, &format!("/invoices/{}", inv.id), json!({})).await;
    assert_eq!((after["balance"]["credited_cents"].as_i64(), after["balance"]["open_cents"].as_i64()), (Some(1_250), Some(0)));
    assert_eq!(after["status"], "cancelled");
    let _ = std::fs::remove_file(&db);
}
