//! Billing runs (plan customer-billing.md step 6, B9, B26–B29) against a
//! fake tiny-time: the preview prices and groups the hours, lists those
//! without a rate and refuses to bill them; a run creates one draft and
//! marks its entries billed; removing a line or deleting the draft gives
//! hours back; if tiny-time refuses, no draft is left behind. The hours
//! are read as the person who asks, so those of a project restricted
//! for them stay out; marking and giving back is the stack's call.

use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use reqwest::Method;
use serde_json::{json, Value};

const BILLING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MEMBER: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
/// May issue invoices too, but doesn't see project 4 (the fake tiny-time
/// leaves it out for this token, as the real one does for a project
/// that is restricted for the reader).
const RESTRICTED: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const HIDDEN_PROJECT: i64 = 4;
const STACK_SECRET: &str = "billing-runs-test-stack-secret-0123456789";

fn bearer(headers: &HeaderMap) -> String {
    headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ").to_string()
}

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

async fn fake_auth() -> String {
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, caps) = match token {
            BILLING => (2, vec!["orders.invoices.issue"]),
            RESTRICTED => (5, vec!["orders.invoices.issue"]),
            MEMBER => (4, vec![]),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": "member", "created_at": "2026-01-01T00:00:00Z", "groups": [10], "capabilities": caps},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    serve(axum::Router::new().route("/api/v1/session", axum::routing::get(session))).await
}

/// One tiny-time entry: (id, date, minutes, user, project, customer,
/// service, invoice).
type FakeEntry = (i64, &'static str, i64, i64, i64, i64, Option<i64>, Option<i64>);

#[derive(Clone, Default)]
struct Time {
    entries: Arc<Mutex<Vec<FakeEntry>>>,
    down: Arc<Mutex<bool>>,
    /// `mark-billed` answers 409, as if another run was quicker.
    conflict: Arc<Mutex<bool>>,
    /// Who called what: (endpoint, bearer token).
    calls: Arc<Mutex<Vec<(&'static str, String)>>>,
}

impl Time {
    fn billed(&self) -> Vec<(i64, Option<i64>)> {
        self.entries.lock().unwrap().iter().map(|e| (e.0, e.7)).collect()
    }
}

async fn fake_time(t: Time) -> String {
    use axum::routing::{get, post};
    async fn billable(State(t): State<Time>, headers: HeaderMap, Query(q): Query<Value>) -> Result<axum::Json<Value>, StatusCode> {
        let who = bearer(&headers);
        t.calls.lock().unwrap().push(("billable", who.clone()));
        if *t.down.lock().unwrap() {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let company: i64 = q["crm_company_id"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
        let project: Option<i64> = q["project_id"].as_str().and_then(|s| s.parse().ok());
        let sees = |p: i64| who != RESTRICTED || p != HIDDEN_PROJECT;
        if project.is_some_and(|p| !sees(p)) {
            return Err(StatusCode::NOT_FOUND);
        }
        let (from, to) = (q["from"].as_str().unwrap_or("").to_string(), q["to"].as_str().unwrap_or("").to_string());
        let entries: Vec<Value> = t
            .entries
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.7.is_none() && e.5 == company && project.is_none_or(|p| e.4 == p) && sees(e.4))
            .filter(|e| e.1 >= from.as_str() && e.1 <= to.as_str())
            .map(|e| {
                json!({"id": e.0, "user_id": e.3, "date": e.1, "minutes": e.2, "start_time": null, "end_time": null,
                       "description": format!("Work {}", e.0), "project_id": e.4, "task_id": null, "crm_company_id": null,
                       "crm_contact_id": null, "billable": true, "service_id": e.6, "status": "approved", "invoice_id": null,
                       "return_note": "", "created_at": "", "updated_at": "", "user_name": format!("Person {}", e.3),
                       "project_name": format!("Project {}", e.4), "task_title": null, "customer_id": e.5})
            })
            .collect();
        let minutes: i64 = entries.iter().map(|e| e["minutes"].as_i64().unwrap()).sum();
        Ok(axum::Json(json!({"entries": entries, "minutes": minutes})))
    }
    async fn mark(State(t): State<Time>, headers: HeaderMap, axum::Json(m): axum::Json<Value>) -> Result<axum::Json<Value>, StatusCode> {
        t.calls.lock().unwrap().push(("mark-billed", bearer(&headers)));
        let invoice = m["invoice_id"].as_i64().unwrap();
        let ids: Vec<i64> = m["entry_ids"].as_array().unwrap().iter().filter_map(|v| v.as_i64()).collect();
        let mut entries = t.entries.lock().unwrap();
        if *t.conflict.lock().unwrap() || entries.iter().any(|e| ids.contains(&e.0) && e.7.is_some_and(|i| i != invoice)) {
            return Err(StatusCode::CONFLICT);
        }
        for e in entries.iter_mut().filter(|e| ids.contains(&e.0)) {
            e.7 = Some(invoice);
        }
        Ok(axum::Json(json!({"entries": ids.len(), "minutes": 0})))
    }
    async fn unbill(State(t): State<Time>, headers: HeaderMap, axum::Json(u): axum::Json<Value>) -> Result<axum::Json<Value>, StatusCode> {
        t.calls.lock().unwrap().push(("unbill", bearer(&headers)));
        if *t.down.lock().unwrap() {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let invoice = u["invoice_id"].as_i64().unwrap();
        let only: Option<Vec<i64>> = u["entry_ids"].as_array().map(|a| a.iter().filter_map(|v| v.as_i64()).collect());
        let mut n = 0;
        for e in t.entries.lock().unwrap().iter_mut().filter(|e| e.7 == Some(invoice)) {
            if only.as_ref().is_none_or(|o| o.contains(&e.0)) {
                e.7 = None;
                n += 1;
            }
        }
        Ok(axum::Json(json!({"entries": n, "minutes": 0})))
    }
    let app = axum::Router::new()
        .route("/api/v1/billable", get(billable))
        .route("/api/v1/entries/mark-billed", post(mark))
        .route("/api/v1/entries/unbill", post(unbill))
        .with_state(t);
    serve(app).await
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
    async fn form(&self, token: &str, path: &str, fields: &[(&str, &str)]) -> (u16, String, String) {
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
        let url = r.url().to_string();
        (r.status().as_u16(), url, r.text().await.unwrap())
    }
}

#[tokio::test]
async fn hours_become_a_draft_and_go_back() {
    let time = Time::default();
    // Customer 7: consulting (service 1) on project 3, travel (2) on project 3,
    // and hours on project 4 without a service type. Customer 8 has its own.
    *time.entries.lock().unwrap() = vec![
        (1, "2026-11-03", 50, 1, 3, 7, Some(1), None),
        (2, "2026-11-04", 40, 2, 3, 7, Some(1), None),
        (3, "2026-11-05", 20, 1, 3, 7, Some(2), None),
        (4, "2026-11-10", 60, 1, 4, 7, None, None),
        (5, "2026-11-10", 60, 1, 5, 8, Some(1), None),
        (6, "2026-12-02", 60, 1, 3, 7, Some(1), None),
    ];
    let time_url = fake_time(time.clone()).await;
    std::env::set_var("TINY_TIME_URL", &time_url);
    // One test in this binary, so the process-wide secret races nothing.
    std::env::set_var("TINY_STACK_SECRET", STACK_SECRET);
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-orders-billing-runs-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_orders::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
    let crm = tiny_orders::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_orders::spawn_ephemeral_with_auth(pool.clone(), crm, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };

    for (name, unit) in [("Consulting", "h"), ("Travel", "h")] {
        tiny_orders::rates::save_service_type(
            &pool,
            None,
            &tiny_orders_api::SaveServiceType { name: name.into(), unit: unit.into(), archived: false },
            "t",
        )
        .await
        .unwrap();
    }
    let rate = |company: Option<i64>, service: Option<i64>, cents: i64| tiny_orders_api::SaveBillRate {
        crm_company_id: company,
        project_id: None,
        service_type_id: service,
        currency: "EUR".into(),
        amount_cents: cents,
        valid_from: "2026-01-01".into(),
        note: String::new(),
    };
    tiny_orders::rates::save_rate(&pool, None, &rate(Some(7), Some(1), 12_000), "t").await.unwrap();
    tiny_orders::rates::save_rate(&pool, None, &rate(None, Some(2), 6_000), "t").await.unwrap();

    let preview = "/billing/preview?crm_company_id=7&from=2026-11-01&to=2026-11-30&currency=EUR";
    assert_eq!(w.send(MEMBER, Method::GET, preview, json!(null)).await.0, 403);
    let (s, p) = w.send(BILLING, Method::GET, preview, json!(null)).await;
    assert_eq!(s, 200, "{p}");
    // Two projects (3, 4): lines name them. Entry 4 has no service type and
    // no general rate: unpriced (B28).
    assert_eq!(p["unpriced"].as_array().unwrap().len(), 1);
    assert_eq!(p["unpriced"][0]["id"], 4);
    let lines = p["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2, "{p}");
    // 50 + 40 = 90 min at 120 (customer 7's consulting rate); travel 20 → 30 min at 60.
    assert_eq!(
        (lines[0]["text"].as_str(), lines[0]["billed_minutes"].as_i64(), lines[0]["net_cents"].as_i64()),
        (Some("Consulting · Project 3"), Some(90), Some(18_000))
    );
    assert_eq!((lines[1]["billed_minutes"].as_i64(), lines[1]["net_cents"].as_i64()), (Some(30), Some(3_000)));
    let run = json!({"crm_company_id": 7, "from": "2026-11-01", "to": "2026-11-30"});
    let (s, d) = w.send(BILLING, Method::POST, "/billing/runs", run.clone()).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("billing-unpriced")), "refused while hours lack a rate");

    // Someone who may bill but not see project 4 gets the preview
    // without its hours (entry 4), over REST and on the page, and is
    // told so when asking for that project.
    let (s, p) = w.send(RESTRICTED, Method::GET, preview, json!(null)).await;
    assert_eq!(s, 200, "{p}");
    assert_eq!((p["lines"].as_array().unwrap().len(), p["unpriced"].as_array().unwrap().len()), (2, 0), "{p}");
    assert!(p["lines"].as_array().unwrap().iter().all(|l| !l["entry_ids"].as_array().unwrap().contains(&json!(4))), "{p}");
    let (s, d) = w.send(RESTRICTED, Method::GET, &format!("{preview}&project_id={HIDDEN_PROJECT}"), json!(null)).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("billing-project-hidden")), "{d}");
    let (_, html) =
        w.page(RESTRICTED, "/billing?crm_company_id=7&project_id=&from=2026-11-01&to=2026-11-30&group=project&currency=EUR").await;
    assert!(html.contains("Project 3") && !html.contains("Project 4"), "{html}");

    // A general rate prices the rest; one project narrows the run.
    tiny_orders::rates::save_rate(&pool, None, &rate(None, None, 9_000), "t").await.unwrap();
    let (_, p) = w.send(BILLING, Method::GET, &format!("{preview}&project_id=4"), json!(null)).await;
    assert_eq!(
        (p["lines"].as_array().unwrap().len(), p["lines"][0]["text"].as_str()),
        (1, Some("Arbeitszeit")),
        "German text, no project named"
    );

    // The run: one draft, entries billed on it (B9, B29).
    let (s, inv) = w.send(BILLING, Method::POST, "/billing/runs", run.clone()).await;
    assert_eq!(s, 200, "{inv}");
    let id = inv["invoice"]["id"].as_i64().unwrap_or_else(|| inv["id"].as_i64().unwrap());
    let stored = tiny_orders::db::invoice_lines(&pool, id).await.unwrap();
    assert_eq!(stored.len(), 3);
    assert!(stored.iter().all(|l| l.source_kind == "time_entries" && l.unit == "h" && l.rate_id.is_some()));
    let invoice = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!((invoice.status.as_str(), invoice.service_from.as_deref(), invoice.crm_company_id), ("draft", Some("2026-11-01"), Some(7)));
    assert_eq!(time.billed(), vec![(1, Some(id)), (2, Some(id)), (3, Some(id)), (4, Some(id)), (5, None), (6, None)]);
    let (_, p) = w.send(BILLING, Method::GET, preview, json!(null)).await;
    assert_eq!(p["lines"].as_array().unwrap().len(), 0, "nothing left to bill");
    let (s, d) = w.send(BILLING, Method::POST, "/billing/runs", run.clone()).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("billing-nothing")));

    // Removing a line gives its hours back (B27); taking others is refused.
    let mut draft: tiny_orders_api::InvoiceDraft = serde_json::from_value(json!({
        "crm_company_id": 7, "currency": "EUR", "tax_case": invoice.tax_case, "service_from": "2026-11-01",
        "service_to": "2026-11-30", "due_date": invoice.due_date, "note": "", "lines": []}))
    .unwrap();
    let as_input = |l: &tiny_orders_api::InvoiceLine| tiny_orders_api::LineInput {
        text: l.text.clone(),
        quantity_milli: l.quantity_milli,
        unit: l.unit.clone(),
        unit_price_cents: l.unit_price_cents,
        tax: "19".into(),
        exemption_reason: String::new(),
        source_kind: l.source_kind.clone(),
        source_ids: l.source_ids.split(',').filter_map(|x| x.parse().ok()).collect(),
        service_type_id: l.service_type_id,
        rate_id: None,
    };
    draft.lines = stored.iter().map(as_input).collect();
    draft.lines[0].source_ids.push(5);
    let (s, d) = w.send(BILLING, Method::PUT, &format!("/invoices/{id}"), serde_json::to_value(&draft).unwrap()).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("billing-entries-fixed")));
    draft.lines = stored.iter().skip(1).map(as_input).collect();
    let (s, d) = w.send(BILLING, Method::PUT, &format!("/invoices/{id}"), serde_json::to_value(&draft).unwrap()).await;
    assert_eq!(s, 200, "{d}");
    let back: Vec<i64> = stored[0].source_ids.split(',').filter_map(|x| x.parse().ok()).collect();
    assert!(time.billed().iter().filter(|e| back.contains(&e.0)).all(|e| e.1.is_none()), "line 1's hours are back");

    // Deleting the draft: refused while tiny-time is down, then all back.
    *time.down.lock().unwrap() = true;
    let (s, d) = w.send(BILLING, Method::DELETE, &format!("/invoices/{id}"), json!(null)).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("billing-time-down")));
    assert!(tiny_orders::db::get_invoice(&pool, id).await.is_ok(), "the draft stays");
    *time.down.lock().unwrap() = false;
    assert_eq!(w.send(BILLING, Method::DELETE, &format!("/invoices/{id}"), json!(null)).await.0, 204);
    assert!(time.billed().iter().all(|e| e.1.is_none()));

    // tiny-time refuses (billed elsewhere meanwhile): no draft is left behind.
    *time.conflict.lock().unwrap() = true;
    let before = tiny_orders::db::list_invoices(&pool).await.unwrap().len();
    let (s, d) = w.send(BILLING, Method::POST, "/billing/runs", run.clone()).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("billing-conflict")));
    assert_eq!(tiny_orders::db::list_invoices(&pool).await.unwrap().len(), before, "the draft went again");
    *time.conflict.lock().unwrap() = false;

    // The web page: form, preview, run, then the draft.
    assert_eq!(w.page(MEMBER, "/billing").await.0, 403);
    let (s, html) = w.page(BILLING, "/billing").await;
    assert!(
        s == 200
            && html.contains("name=\"crm_company_id\"")
            && !html.contains("Rechnungsentwurf anlegen")
            && !html.contains("Create draft invoice")
    );
    let (_, html) =
        w.page(BILLING, "/billing?crm_company_id=7&project_id=&from=2026-11-01&to=2026-11-30&group=employee&currency=EUR").await;
    assert!(html.contains("Person 1") && html.contains("Create draft invoice"), "{html}");
    let (_, html) = w.page(BILLING, "/billing?crm_company_id=7&project_id=&from=2026-11-30&to=2026-11-01&group=service&currency=EUR").await;
    assert!(html.contains("the period needs a start and an end"));
    let fields = [
        ("crm_company_id", "7"),
        ("project_id", ""),
        ("from", "2026-11-01"),
        ("to", "2026-11-30"),
        ("group", "service"),
        ("currency", "EUR"),
    ];
    let (s, url, html) = w.form(BILLING, "/billing", &fields).await;
    assert!(s == 200 && url.contains("notice=billed") && html.contains("Consulting"), "{url}");
    let (_, html) = w.page(BILLING, "/invoices").await;
    assert!(html.contains("href=\"/billing\""), "the invoices list leads to billing runs");

    // Cancelling a draft gives its hours back like deleting it does:
    // refused while tiny-time is down, then all back and billable again.
    let id = tiny_orders::db::list_invoices(&pool).await.unwrap().iter().map(|i| i.id).max().unwrap();
    assert!(time.billed().iter().any(|e| e.1 == Some(id)), "the run's hours are billed on the draft");
    let cancel = json!({"status": "cancelled"});
    *time.down.lock().unwrap() = true;
    let (s, d) = w.send(BILLING, Method::PUT, &format!("/invoices/{id}/status"), cancel.clone()).await;
    assert_eq!((s, d["code"].as_str()), (400, Some("billing-time-down")));
    assert_eq!(tiny_orders::db::get_invoice(&pool, id).await.unwrap().status, "draft", "the draft stays a draft");
    *time.down.lock().unwrap() = false;
    let (s, d) = w.send(BILLING, Method::PUT, &format!("/invoices/{id}/status"), cancel).await;
    assert_eq!((s, d["status"].as_str()), (200, Some("cancelled")), "{d}");
    assert!(time.billed().iter().all(|e| e.1.is_none()), "a cancelled draft holds no hours: {:?}", time.billed());
    let (_, p) = w.send(BILLING, Method::GET, preview, json!(null)).await;
    assert_eq!(p["lines"].as_array().unwrap().len(), 3, "the hours can be billed again");

    // A run bills what its person may see: project 4's hours stay open.
    let (s, inv) = w.send(RESTRICTED, Method::POST, "/billing/runs", run).await;
    assert_eq!(s, 200, "{inv}");
    let billed: Vec<i64> = time.billed().iter().filter(|e| e.1.is_some()).map(|e| e.0).collect();
    assert_eq!(billed, vec![1, 2, 3]);

    // tiny-time was asked for hours as the person, never as the stack;
    // marking and giving back was the stack's call, never a person's.
    let calls = time.calls.lock().unwrap().clone();
    let by = |what: &str| calls.iter().filter(|c| c.0 == what).map(|c| c.1.as_str()).collect::<Vec<_>>();
    assert!(!by("billable").is_empty() && by("billable").iter().all(|t| [BILLING, RESTRICTED].contains(t)), "{calls:?}");
    assert!(by("billable").contains(&RESTRICTED));
    for what in ["mark-billed", "unbill"] {
        assert!(!by(what).is_empty() && by(what).iter().all(|t| *t == STACK_SECRET), "{what}: {calls:?}");
    }
}
