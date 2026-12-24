//! Service types, bill rates and rounding (plan customer-billing.md
//! step 5, B7, B8, B10, B22–B25), through the REST API and the invoice
//! editor with tiny-auth faked: changes need `orders.rates.manage`;
//! rates are read by it or `orders.invoices.issue`; the list of service
//! types is open to members. The editor fills an empty price from the
//! most specific rate and the line keeps it; a used rate stays.

use axum::http::HeaderMap;
use reqwest::Method;
use serde_json::{json, Value};

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Holds `orders.invoices.issue`.
const BILLING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Holds `orders.rates.manage`.
const PRICING: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const MEMBER: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, caps) = match token {
            ADMIN => (1, "admin", vec![]),
            BILLING => (2, "member", vec!["orders.invoices.issue"]),
            PRICING => (3, "member", vec!["orders.rates.manage"]),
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
    async fn page(&self, token: &str, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
    /// A form post, redirects followed; status and final page.
    async fn form(&self, token: &str, path: &str, fields: &[(&str, &str)]) -> (u16, String) {
        let body: Vec<String> =
            fields.iter().map(|(k, v)| format!("{}={}", tiny_core::web::urlencode(k), tiny_core::web::urlencode(v))).collect();
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.join("&"))
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
}

fn rate(company: Option<i64>, service: Option<i64>, cents: i64, from: &str) -> Value {
    json!({"crm_company_id": company, "service_type_id": service, "currency": "EUR", "amount_cents": cents, "valid_from": from})
}

#[tokio::test]
async fn rates_price_invoice_lines() {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-orders-rates-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_orders::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
    let crm = tiny_orders::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_orders::spawn_ephemeral_with_auth(pool.clone(), crm, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };

    // Service types: changed with rates.manage, listed for members (B22).
    let consulting = json!({"name": "Consulting", "unit": "h"});
    assert_eq!(w.send(BILLING, Method::POST, "/service-types", consulting.clone()).await.0, 403);
    let (s, st) = w.send(PRICING, Method::POST, "/service-types", consulting.clone()).await;
    assert_eq!(s, 200, "{st}");
    let consulting_id = st["id"].as_i64().unwrap();
    let (s, d) = w.send(PRICING, Method::POST, "/service-types", json!({"name": "consulting"})).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("service-name-taken")), "names are unique, case aside");
    let (s, d) = w.send(PRICING, Method::POST, "/service-types", json!({"name": "Travel", "unit": "km"})).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("service-unit-invalid")));
    let travel = w.send(PRICING, Method::POST, "/service-types", json!({"name": "Travel", "unit": "flat"})).await.1["id"].as_i64().unwrap();
    let (s, list) = w.send(MEMBER, Method::GET, "/service-types", json!(null)).await;
    assert_eq!((s, list.as_array().map(|l| l.len())), (200, Some(2)));

    // Rates: read with rates.manage or invoices.issue, not by members.
    assert_eq!(w.send(MEMBER, Method::GET, "/rates", json!(null)).await.0, 403);
    assert_eq!(w.send(BILLING, Method::POST, "/rates", rate(None, None, 9_000, "2026-01-01")).await.0, 403);
    for r in [
        rate(None, None, 9_000, "2026-01-01"),                    // 6: the general rate
        rate(None, Some(consulting_id), 11_000, "2026-01-01"),    // 5: consulting, any customer
        rate(Some(7), None, 10_000, "2026-01-01"),                // 4: customer 7, any service
        rate(Some(7), Some(consulting_id), 12_000, "2026-01-01"), // 3: customer 7, consulting
        rate(Some(7), Some(consulting_id), 13_000, "2026-12-01"), // 3, newer
    ] {
        let (s, d) = w.send(PRICING, Method::POST, "/rates", r).await;
        assert_eq!(s, 200, "{d}");
    }
    let (s, d) = w.send(PRICING, Method::POST, "/rates", rate(Some(7), Some(consulting_id), 1, "2026-12-01")).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("rate-duplicate")));
    let (s, d) = w
        .send(PRICING, Method::POST, "/rates", json!({"project_id": 3, "currency": "EUR", "amount_cents": 1, "valid_from": "2026-01-01"}))
        .await;
    assert_eq!((s, d["code"].as_str()), (400, Some("rate-project-needs-company")), "B23");
    assert_eq!(w.send(BILLING, Method::GET, "/rates", json!(null)).await.1.as_array().map(|l| l.len()), Some(5));

    // The most specific rate wins, then the latest start on the day (B7).
    let resolve = |q: &str| {
        let q = q.to_string();
        let w = &w;
        async move { w.send(BILLING, Method::GET, &format!("/rates/resolve?{q}"), json!(null)).await }
    };
    let cents = |v: &(u16, Value)| v.1["amount_cents"].as_i64();
    assert_eq!(
        cents(&resolve(&format!("crm_company_id=7&service_type_id={consulting_id}&currency=EUR&on=2026-11-30")).await),
        Some(12_000)
    );
    assert_eq!(
        cents(&resolve(&format!("crm_company_id=7&service_type_id={consulting_id}&currency=eur&on=2026-12-01")).await),
        Some(13_000)
    );
    assert_eq!(cents(&resolve(&format!("crm_company_id=7&service_type_id={travel}&currency=EUR&on=2026-12-01")).await), Some(10_000));
    assert_eq!(
        cents(&resolve(&format!("crm_company_id=8&service_type_id={consulting_id}&currency=EUR&on=2026-12-01")).await),
        Some(11_000)
    );
    assert_eq!(cents(&resolve("crm_company_id=8&currency=EUR&on=2026-12-01").await), Some(9_000));
    assert_eq!(resolve("currency=CHF&on=2026-12-01").await.0, 404, "rates are per currency");
    assert_eq!(resolve("currency=EUR&on=2025-12-31").await.0, 404, "none yet");
    assert_eq!(w.send(MEMBER, Method::GET, "/rates/resolve?currency=EUR&on=2026-12-01", json!(null)).await.0, 403);

    // Rounding: org default line/15, per company overrides (B25).
    let (s, r) = w.send(BILLING, Method::GET, "/rounding", json!(null)).await;
    assert_eq!((s, r["default"]["mode"].as_str(), r["default"]["minutes"].as_i64()), (200, Some("line"), Some(15)));
    assert_eq!(w.send(BILLING, Method::PUT, "/rounding", json!({"mode": "entry", "minutes": 6})).await.0, 403);
    let (s, d) = w.send(PRICING, Method::PUT, "/rounding", json!({"mode": "entry", "minutes": 7})).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("rounding-step-invalid")));
    let (s, r) = w.send(PRICING, Method::PUT, "/rounding", json!({"crm_company_id": 7, "mode": "entry", "minutes": 6})).await;
    assert_eq!((s, r["companies"][0]["crm_company_id"].as_i64(), r["companies"][0]["minutes"].as_i64()), (200, Some(7), Some(6)));
    let (_, r) = w.send(PRICING, Method::DELETE, "/rounding/7", json!(null)).await;
    assert_eq!(r["companies"].as_array().map(|c| c.len()), Some(0), "back to the default");

    // The editor: a line with a service type and no price gets the rate,
    // the service type's unit and name; the line keeps the rate (B24).
    let inv = tiny_orders::db::create_invoice(&pool, &tiny_orders_api::CreateInvoice { crm_company_id: Some(7), ..Default::default() })
        .await
        .unwrap();
    let path = format!("/invoices/{}", inv.id);
    let (s, html) = w.page(BILLING, &path).await;
    assert_eq!(s, 200);
    assert!(html.contains("name=\"l0_service\"") && html.contains(">Consulting</option>"), "the editor offers service types");
    let consulting_s = consulting_id.to_string();
    let travel_s = travel.to_string();
    let header = [
        ("crm_company_id", "7"),
        ("crm_contact_id", ""),
        ("currency", "EUR"),
        ("tax_case", "standard"),
        ("service_from", "2026-11-01"),
        ("service_to", "2026-11-30"),
        ("due_date", "2027-01-15"),
        ("note", ""),
    ];
    let mut fields = header.to_vec();
    fields.extend([
        ("l0_text", ""),
        ("l0_quantity", "2,5"),
        ("l0_unit", "pcs"),
        ("l0_price", ""),
        ("l0_tax", "19"),
        ("l0_service", consulting_s.as_str()),
        ("l1_text", "Trip to the client"),
        ("l1_quantity", "1"),
        ("l1_unit", "h"),
        ("l1_price", "50"),
        ("l1_tax", "19"),
        ("l1_service", travel_s.as_str()),
        ("intent", "save"),
    ]);
    let (s, _) = w.form(BILLING, &path, &fields).await;
    assert_eq!(s, 200);
    let lines = tiny_orders::db::invoice_lines(&pool, inv.id).await.unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0].text.as_str(), lines[0].unit.as_str(), lines[0].unit_price_cents), ("Consulting", "h", 12_000), "rate on 30 Nov");
    assert_eq!(lines[0].service_type_id, Some(consulting_id));
    let used_rate = lines[0].rate_id.expect("the line keeps its rate");
    assert_eq!((lines[1].unit_price_cents, lines[1].service_type_id, lines[1].rate_id), (5_000, Some(travel), None), "a typed price wins");

    // Without a rate that applies, the editor says so and saves nothing.
    let mut fields = header.to_vec();
    fields[2] = ("currency", "CHF");
    fields.extend([("l0_text", ""), ("l0_quantity", "1"), ("l0_unit", "h"), ("l0_price", ""), ("l0_tax", "19")]);
    fields.extend([("l0_service", consulting_s.as_str()), ("intent", "save")]);
    let (s, html) = w.form(BILLING, &path, &fields).await;
    assert_eq!(s, 200);
    assert!(html.contains("no rate applies for Consulting on "), "{html}");
    assert_eq!(tiny_orders::db::invoice_lines(&pool, inv.id).await.unwrap().len(), 2, "unchanged");

    // A used rate stays (it could only be changed for new prices).
    assert_eq!(w.send(PRICING, Method::DELETE, &format!("/rates/{used_rate}"), json!(null)).await.1["code"].as_str(), Some("rate-in-use"));
    let (s, d) = w.send(PRICING, Method::PUT, &format!("/rates/{used_rate}"), rate(Some(7), Some(consulting_id), 1, "2026-01-01")).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("rate-in-use")));
    let general = w.send(BILLING, Method::GET, "/rates", json!(null)).await.1[0]["id"].as_i64().unwrap();
    assert_eq!(w.send(PRICING, Method::DELETE, &format!("/rates/{general}"), json!(null)).await.0, 204, "an unused one goes");

    // The settings page: for whoever reads rates; editable with rates.manage.
    assert_eq!(w.page(MEMBER, "/settings/rates").await.0, 403);
    let (s, html) = w.page(BILLING, "/settings/rates").await;
    assert!(s == 200 && html.contains("Consulting") && !html.contains("action=\"/settings/rates/new\""), "read-only for issuers");
    let (s, html) = w.page(PRICING, "/settings/rates").await;
    assert!(s == 200 && html.contains("action=\"/settings/rates/new\""));
    let (s, html) = w.form(PRICING, "/settings/rates/services", &[("name", "Workshop"), ("unit", "day")]).await;
    assert!(s == 200 && html.contains("Workshop"), "added and back on the page");
    let (_, html) = w
        .form(
            PRICING,
            "/settings/rates/new",
            &[("crm_company_id", ""), ("amount", "abc"), ("currency", "EUR"), ("valid_from", "2026-01-01")],
        )
        .await;
    assert!(html.contains("notification is-danger"), "a bad price shows on the page");
    assert_eq!(w.form(BILLING, "/settings/rates/services", &[("name", "Sneaky")]).await.0, 403);
    let (_, html) = w.page(BILLING, "/settings").await;
    assert!(html.contains("href=\"/settings/rates\""), "the settings page links the rates");
    let (_, html) = w.page(MEMBER, "/settings").await;
    assert!(!html.contains("href=\"/settings/rates\""), "not for members");

    // Archived service types are no longer offered in the editor, but
    // stay on the lines that have them.
    let (s, _) = w
        .send(PRICING, Method::PUT, &format!("/service-types/{travel}"), json!({"name": "Travel", "unit": "flat", "archived": true}))
        .await;
    assert_eq!(s, 200);
    let (_, html) = w.page(BILLING, &path).await;
    assert!(html.contains(">Travel</option>"), "still on line 2");
    let other = tiny_orders::db::create_invoice(&pool, &tiny_orders_api::CreateInvoice::default()).await.unwrap();
    let (_, html) = w.page(BILLING, &format!("/invoices/{}", other.id)).await;
    assert!(!html.contains(">Travel</option>") && html.contains(">Consulting</option>"));

    // Credit notes copy the lines with their service type and rate.
    tiny_orders::db::issue_invoice(&pool, inv.id, "{}").await.unwrap();
    let (s, c) = w.send(BILLING, Method::POST, &format!("/invoices/{}/credit-notes", inv.id), json!({})).await;
    assert_eq!(s, 200, "{c}");
    assert_eq!((c["lines"][0]["service_type_id"].as_i64(), c["lines"][0]["rate_id"].as_i64()), (Some(consulting_id), Some(used_rate)));

    // A credit note keeps its invoice's company and currency for prices.
    let cid = c["id"].as_i64().unwrap();
    let fields = [
        ("crm_company_id", "7"),
        ("crm_contact_id", ""),
        ("currency", "EUR"),
        ("tax_case", "standard"),
        ("due_date", "2027-01-15"),
        ("service_from", "2026-11-01"),
        ("service_to", "2026-11-30"),
        ("note", ""),
        ("l0_text", ""),
        ("l0_quantity", "1"),
        ("l0_unit", "h"),
        ("l0_price", ""),
        ("l0_tax", "19"),
        ("l0_service", consulting_s.as_str()),
        ("intent", "save"),
    ];
    let (s, html) = w.form(BILLING, &format!("/invoices/{cid}"), &fields).await;
    assert!(s == 200 && !html.contains("notification is-danger"), "{html}");
    let lines = tiny_orders::db::invoice_lines(&pool, cid).await.unwrap();
    assert_eq!((lines[0].unit_price_cents, lines[0].rate_id), (12_000, Some(used_rate)));
}
