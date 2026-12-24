//! Reports and the hours panels end to end (plan time-tracking.md step
//! 4, ADR 38): customers come from tiny-projects (a project's customer)
//! or from the entry itself; budgets from tiny-projects; names from
//! tiny-crm. The billing API (step 5) for customer billing in
//! tiny-orders. tiny-auth, tiny-projects and tiny-crm are faked locally.

use axum::http::HeaderMap;
use reqwest::Method;
use serde_json::{json, Value};

#[allow(dead_code, reason = "the people these tests share")]
const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Member of a group holding `time.entries.approve`.
const LEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MARA: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const OLE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
/// Member of a group holding `time.pay.read`.
#[allow(dead_code, reason = "the people these tests share")]
const PAYROLL: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
/// Member of a group holding `orders.invoices.issue` (customer billing).
const BILLER: &str = "9999999999999999999999999999999999999999999999999999999999999999";
/// The stack secret: other apps (tiny-orders marks hours billed).
const STACK: &str = "stack-secret-for-time-report-tests";
#[allow(dead_code, reason = "the people these tests share")]
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, caps) = match token {
            ADMIN => (1, "admin", vec![]),
            LEAD => (2, "member", vec!["time.entries.approve"]),
            MARA => (3, "member", vec![]),
            OLE => (5, "member", vec![]),
            PAYROLL => (6, "member", vec!["time.pay.read"]),
            BILLER => (7, "member", vec!["orders.invoices.issue"]),
            GUEST => (4, "guest", vec![]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": [10], "capabilities": caps,
            "time_zone": "Europe/Berlin"},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let app = axum::Router::new().route("/api/v1/session", get(session)).route("/api/v1/users", get(|| async { axum::Json(json!([])) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

/// tiny-projects: Mara and the lead see projects 7 (Acme, 10 h budget)
/// and 8 (Beta); Ole only 8.
async fn fake_projects() -> String {
    fake_projects_with(|| true, || true).await
}

/// The same, answering 503 for a list whose switch is off.
async fn fake_projects_with(projects_up: fn() -> bool, tasks_up: fn() -> bool) -> String {
    use axum::http::StatusCode;
    use axum::routing::get;
    async fn projects(headers: HeaderMap) -> axum::Json<Value> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let p = |id: i64, name: &str, customer: i64, budget: Option<i64>| {
            json!({"id": id, "name": name, "description": "", "status": "active",
            "created_at": "2026-01-01", "group_ids": [], "crm_company_id": customer, "budget_minutes": budget})
        };
        let mut v = vec![p(8, "Beta shop", 31, None)];
        if token != OLE {
            v.push(p(7, "Acme website", 30, Some(600)));
        }
        axum::Json(json!(v))
    }
    let app = axum::Router::new()
        .route(
            "/api/v1/projects",
            get(move |h: HeaderMap| async move {
                if projects_up() {
                    Ok(projects(h).await)
                } else {
                    Err(StatusCode::SERVICE_UNAVAILABLE)
                }
            }),
        )
        .route(
            "/api/v1/tasks",
            get(move || async move {
                if tasks_up() {
                    Ok(axum::Json(json!([])))
                } else {
                    Err(StatusCode::SERVICE_UNAVAILABLE)
                }
            }),
        )
        .route("/api/v1/health", get(|| async { axum::Json(json!({"status": "ok"})) }));
    serve(app).await
}

async fn fake_crm() -> String {
    use axum::routing::get;
    let companies = json!([{"id": 30, "name": "Acme", "created_at": "2026-01-01"}, {"id": 31, "name": "Beta", "created_at": "2026-01-01"}]);
    let app = axum::Router::new().route("/api/v1/companies", get(move || async move { axum::Json(companies) }));
    serve(app).await
}

/// tiny-orders: three service types, one archived (ADR 55).
async fn fake_orders() -> String {
    use axum::routing::get;
    let t = |id: i64, name: &str, archived: bool| json!({"id": id, "name": name, "unit": "h", "archived": archived, "created_at": "2026-01-01"});
    let types = json!([t(1, "Support", false), t(2, "Beratung", false), t(3, "Altleistung", true)]);
    let app = axum::Router::new().route("/api/v1/service-types", get(move || async move { axum::Json(types) }));
    serve(app).await
}

async fn serve(app: axum::Router) -> String {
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
    async fn start(name: &str) -> World {
        World::start_with(name, fake_projects().await).await
    }

    async fn start_with(name: &str, projects_url: String) -> World {
        let auth_url = fake_auth().await;
        let db = std::env::temp_dir().join(format!("tiny-time-reports-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_time::migrator()).await.unwrap();
        let state = tiny_time::AppState::new(pool, projects_url).with_crm(fake_crm().await).with_orders(fake_orders().await);
        let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK);
        let (addr, _h) = tiny_time::spawn_ephemeral_with_auth(state, auth).await.unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        World { base: format!("http://{addr}"), http }
    }

    async fn get(&self, token: &str, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn json(&self, token: &str, path: &str) -> Value {
        let (status, body) = self.get(token, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        serde_json::from_str(&body).unwrap()
    }

    async fn send(&self, token: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.request(method, format!("{}{path}", self.base)).bearer_auth(token).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    async fn form(&self, token: &str, path: &str, body: &[(&str, &str)], htmx: bool) -> (u16, String) {
        let mut req = self.http.post(format!("{}{path}", self.base)).bearer_auth(token).form(body);
        if htmx {
            req = req.header("HX-Request", "true");
        }
        let r = req.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
}

#[tokio::test]
async fn customers_budgets_and_hours_panels() {
    let w = World::start("customers").await;
    for (token, body) in [
        (MARA, json!({"date": "2026-12-01", "minutes": 300, "project_id": 7, "task_id": 1})),
        (MARA, json!({"date": "2026-12-02", "minutes": 120, "project_id": 7, "task_id": 2, "billable": false})),
        (MARA, json!({"date": "2026-12-03", "minutes": 60, "crm_company_id": 31})),
        (OLE, json!({"date": "2026-12-03", "minutes": 200, "project_id": 8})),
        // Booked on a company that isn't the project's customer: the project wins.
        (OLE, json!({"date": "2026-12-04", "minutes": 30, "project_id": 8, "crm_company_id": 30})),
    ] {
        let (s, e) = w.send(token, Method::POST, "/api/v1/entries", body).await;
        assert_eq!(s, 200, "{e}");
    }

    // Approvers: everyone's hours by customer, names from the CRM.
    let r = w.json(LEAD, "/api/v1/report?from=2026-12-01&to=2026-12-31&group_by=customer").await;
    let rows: Vec<(&str, &str, i64)> = r["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["key"].as_str().unwrap(), x["label"].as_str().unwrap(), x["minutes"].as_i64().unwrap()))
        .collect();
    assert_eq!(rows, vec![("customer:30", "Acme", 420), ("customer:31", "Beta", 290)]);
    let r = w.json(LEAD, "/api/v1/report?from=2026-12-01&to=2026-12-31&crm_company_id=31&group_by=user").await;
    assert_eq!(r["minutes"], 290);

    // By project, with the budget: all hours ever on project 7.
    let r = w.json(LEAD, "/api/v1/report?from=2026-12-02&to=2026-12-31").await;
    let acme = r["rows"].as_array().unwrap().iter().find(|x| x["key"] == "project:7").unwrap().clone();
    assert_eq!(
        (acme["minutes"].as_i64(), acme["budget_minutes"].as_i64(), acme["budget_used_minutes"].as_i64()),
        (Some(120), Some(600), Some(420))
    );

    // Members: their own hours only.
    let r = w.json(MARA, "/api/v1/report?from=2026-12-01&to=2026-12-31&group_by=customer").await;
    assert_eq!(r["minutes"], 480);

    // The panels: everyone's totals, for projects the reader sees.
    let h = w.json(MARA, "/api/v1/hours?project_id=7").await;
    assert_eq!((h["minutes"].as_i64(), h["billable_minutes"].as_i64(), h["budget_minutes"].as_i64()), (Some(420), Some(300), Some(600)));
    assert_eq!(h["lines"][0]["key"], "task:1");
    assert_eq!(w.get(OLE, "/api/v1/hours?project_id=7").await.0, 404, "Ole doesn't see project 7");
    let h = w.json(OLE, "/api/v1/hours?crm_company_id=31").await;
    assert_eq!((h["minutes"].as_i64(), h["lines"].as_array().map(Vec::len)), (Some(290), Some(2)), "{h}");
    let h = w.json(OLE, "/api/v1/hours?crm_company_id=30").await;
    assert_eq!(h["minutes"], 0, "Acme's project is hidden from Ole: {h}");
    assert_eq!(w.get(MARA, "/api/v1/hours").await.0, 400);

    // The reports page and CSV.
    let (s, page) = w.get(LEAD, "/reports?from=2026-12-01&to=2026-12-31&group=project").await;
    assert_eq!(s, 200);
    assert!(page.contains("Acme website") && page.contains("7:00 of 10:00 (70 %)") && page.contains("time-budget is-"), "{page}");
    let (s, csv) = w.get(LEAD, "/api/v1/report/csv?from=2026-12-01&to=2026-12-31&group_by=customer").await;
    assert_eq!(s, 200);
    assert!(csv.contains("Acme,7.00,5.00,71"), "{csv}");

    // The entry form offers customers for hours without a project.
    let (_, form) = w.get(MARA, "/entries/new").await;
    assert!(form.contains("name=\"customer\"") && form.contains(">Beta<"), "{form}");
    let (s, _) = w.form(MARA, "/entries/new", &[("date", "2026-12-07"), ("duration", "1"), ("work", ""), ("customer", "30")], false).await;
    assert_eq!(s, 303);
    let r = w.json(MARA, "/api/v1/report?from=2026-12-07&to=2026-12-07&group_by=customer").await;
    assert_eq!(r["rows"][0]["key"], "customer:30");
}

#[tokio::test]
async fn billing_api_marks_and_gives_back_hours() {
    let w = World::start("billing").await;
    let mut ids = vec![];
    for (token, body) in [
        (MARA, json!({"date": "2026-12-01", "minutes": 300, "project_id": 7, "service_id": 4})),
        (MARA, json!({"date": "2026-12-02", "minutes": 120, "project_id": 7, "billable": false})),
        (MARA, json!({"date": "2026-12-03", "minutes": 60, "crm_company_id": 30})),
        (OLE, json!({"date": "2026-12-03", "minutes": 200, "project_id": 8})),
        // Next week, never submitted.
        (MARA, json!({"date": "2026-12-08", "minutes": 45, "project_id": 7})),
    ] {
        let (s, e) = w.send(token, Method::POST, "/api/v1/entries", body).await;
        assert_eq!(s, 200, "{e}");
        ids.push(e["id"].as_i64().unwrap());
    }
    let (first, open) = (ids[0], ids[4]);
    let entry = w.json(MARA, &format!("/api/v1/entries/{first}")).await;
    assert_eq!((entry["service_id"].as_i64(), entry["invoice_id"].as_i64()), (Some(4), None));

    // Nothing is billable before the week counts (approval is off, so
    // submitting approves).
    assert_eq!(w.json(BILLER, "/api/v1/billable?crm_company_id=30").await["minutes"], 0);
    for t in [MARA, OLE] {
        let (s, e) = w.send(t, Method::POST, "/api/v1/weeks/2026-W49/submit", json!({})).await;
        assert_eq!(s, 200, "{e}");
    }

    // Acme: project 7's billable hours plus the hour booked on Acme itself.
    let b = w.json(BILLER, "/api/v1/billable?crm_company_id=30&from=2026-12-01&to=2026-12-31").await;
    let got: Vec<(i64, i64)> =
        b["entries"].as_array().unwrap().iter().map(|e| (e["id"].as_i64().unwrap(), e["customer_id"].as_i64().unwrap())).collect();
    assert_eq!((got, b["minutes"].as_i64()), (vec![(first, 30), (ids[2], 30)], Some(360)));
    assert_eq!(b["entries"][0]["project_name"], "Acme website");
    assert_eq!(w.json(BILLER, "/api/v1/billable?project_id=7").await["minutes"], 300);
    assert_eq!(w.json(LEAD, "/api/v1/billable?crm_company_id=31").await["minutes"], 200, "approvers may look");
    assert_eq!(w.get(MARA, "/api/v1/billable?crm_company_id=30").await.0, 403);
    assert_eq!(w.get(BILLER, "/api/v1/billable").await.0, 400);

    let mark = |invoice: i64, ids: Vec<i64>| json!({"invoice_id": invoice, "entry_ids": ids});
    // Marking: tiny-orders only (the stack secret), all or nothing,
    // retries harmless. Not people, whatever they hold: an issuer or an
    // admin calling directly could mark hours on an invoice that doesn't
    // exist, or give back the hours of an issued one.
    for person in [LEAD, BILLER, ADMIN, MARA] {
        assert_eq!(w.send(person, Method::POST, "/api/v1/entries/mark-billed", mark(99, vec![first])).await.0, 403);
    }
    assert_eq!(w.json(MARA, &format!("/api/v1/entries/{first}")).await["status"], "approved", "nothing was marked");
    let (s, r) = w.send(STACK, Method::POST, "/api/v1/entries/mark-billed", mark(99, vec![first, open])).await;
    assert_eq!(s, 409, "an open entry spoils the batch: {r}");
    let (s, r) = w.send(STACK, Method::POST, "/api/v1/entries/mark-billed", mark(99, vec![first, ids[2]])).await;
    assert_eq!((s, r), (200, json!({"entries": 2, "minutes": 360})));
    let (s, _) = w.send(STACK, Method::POST, "/api/v1/entries/mark-billed", mark(99, vec![first, ids[2]])).await;
    assert_eq!(s, 200, "the same invoice again is fine");
    assert_eq!(w.send(STACK, Method::POST, "/api/v1/entries/mark-billed", mark(100, vec![first])).await.0, 409, "never billed twice");
    assert_eq!(w.send(STACK, Method::POST, "/api/v1/entries/mark-billed", mark(100, vec![ids[1]])).await.0, 409, "not billable");
    assert_eq!(w.json(BILLER, "/api/v1/billable?crm_company_id=30").await["minutes"], 0);
    let entry = w.json(MARA, &format!("/api/v1/entries/{first}")).await;
    assert_eq!((entry["status"].as_str(), entry["invoice_id"].as_i64()), (Some("billed"), Some(99)));
    let (s, _) = w.send(MARA, Method::PUT, &format!("/api/v1/entries/{first}"), json!({"date": "2026-12-01", "minutes": 10})).await;
    assert_ne!(s, 200, "billed entries are locked");
    // Billed hours still count in reports and on the panels.
    assert_eq!(w.json(MARA, "/api/v1/hours?project_id=7").await["minutes"], 465);

    // Reopening the week leaves billed entries alone.
    let (s, _) = w.send(ADMIN, Method::POST, "/api/v1/weeks/2026-W49/users/3/reopen", json!({})).await;
    assert_eq!(s, 200);
    assert_eq!(w.json(MARA, &format!("/api/v1/entries/{first}")).await["status"], "billed");

    // Giving back: one line, then the whole draft; again only tiny-orders.
    for person in [BILLER, ADMIN, MARA] {
        assert_eq!(w.send(person, Method::POST, "/api/v1/entries/unbill", json!({"invoice_id": 99})).await.0, 403);
    }
    assert_eq!(w.json(MARA, &format!("/api/v1/entries/{first}")).await["status"], "billed", "nothing was given back");
    let (s, r) = w.send(STACK, Method::POST, "/api/v1/entries/unbill", json!({"invoice_id": 99, "entry_ids": [ids[2]]})).await;
    assert_eq!((s, r), (200, json!({"entries": 1, "minutes": 60})));
    let (s, r) = w.send(STACK, Method::POST, "/api/v1/entries/unbill", json!({"invoice_id": 99})).await;
    assert_eq!((s, r), (200, json!({"entries": 1, "minutes": 300})));
    let entry = w.json(MARA, &format!("/api/v1/entries/{first}")).await;
    assert_eq!((entry["status"].as_str(), entry["invoice_id"].as_i64()), (Some("approved"), None));
}

/// Hours for an invoice are never guessed: while tiny-projects can't say
/// whose project an entry is on, or what its task is called, the billing
/// API is 503 instead of a partial list or one for the wrong customer.
#[tokio::test]
async fn billable_hours_need_tiny_projects() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static PROJECTS: AtomicBool = AtomicBool::new(true);
    static TASKS: AtomicBool = AtomicBool::new(true);
    let w = World::start_with("billing-down", fake_projects_with(|| PROJECTS.load(SeqCst), || TASKS.load(SeqCst)).await).await;
    for body in [
        // Project 7 is Acme's (30), but the entry itself says Beta (31).
        json!({"date": "2026-12-01", "minutes": 300, "project_id": 7, "task_id": 2, "crm_company_id": 31}),
        json!({"date": "2026-12-02", "minutes": 45, "project_id": 7}),
        // The week before: booked on Acme itself, no project.
        json!({"date": "2026-11-25", "minutes": 60, "crm_company_id": 30}),
    ] {
        let (s, e) = w.send(MARA, Method::POST, "/api/v1/entries", body).await;
        assert_eq!(s, 200, "{e}");
    }
    for week in ["2026-W48", "2026-W49"] {
        assert_eq!(w.send(MARA, Method::POST, &format!("/api/v1/weeks/{week}/submit"), json!({})).await.0, 200);
    }
    let acme = "/api/v1/billable?crm_company_id=30&from=2026-12-01&to=2026-12-31";
    let beta = "/api/v1/billable?crm_company_id=31&from=2026-12-01&to=2026-12-31";
    let project = "/api/v1/billable?project_id=7";
    let direct = "/api/v1/billable?crm_company_id=30&from=2026-11-01&to=2026-11-30";
    for token in [STACK, BILLER] {
        assert_eq!(w.json(token, acme).await["minutes"], 345);
        assert_eq!(w.json(token, beta).await["minutes"], 0, "the project's customer counts");
    }

    PROJECTS.store(false, SeqCst);
    for token in [STACK, BILLER] {
        for path in [acme, beta, project] {
            let (s, body) = w.get(token, path).await;
            assert_eq!(s, 503, "{path}: {body}");
        }
        assert_eq!(w.json(token, direct).await["minutes"], 60, "no project involved, nothing to ask");
    }

    PROJECTS.store(true, SeqCst);
    TASKS.store(false, SeqCst);
    assert_eq!(w.get(STACK, acme).await.0, 503, "a task's name would be a number on the invoice");
    assert_eq!(w.json(STACK, beta).await["minutes"], 0);
    TASKS.store(true, SeqCst);
    assert_eq!(w.json(STACK, acme).await["minutes"], 345);
}

/// Reports by customer and the hours panels don't guess either: 503, or
/// a message on the page. What doesn't need tiny-projects still works.
#[tokio::test]
async fn customer_reports_and_panels_need_tiny_projects() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static PROJECTS: AtomicBool = AtomicBool::new(true);
    let w = World::start_with("reports-down", fake_projects_with(|| PROJECTS.load(SeqCst), || true).await).await;
    let period = "from=2026-12-01&to=2026-12-31";
    let direct = json!({"date": "2026-12-02", "minutes": 60, "crm_company_id": 31});
    assert_eq!(w.send(MARA, Method::POST, "/api/v1/entries", direct).await.0, 200);

    // Nobody booked on a project: there is nothing to ask.
    PROJECTS.store(false, SeqCst);
    assert_eq!(w.json(MARA, "/api/v1/hours?crm_company_id=31").await["minutes"], 60);
    assert_eq!(w.json(MARA, &format!("/api/v1/report?{period}&group_by=customer")).await["minutes"], 60);

    // Project 7 is Acme's (30), whatever the entry says.
    PROJECTS.store(true, SeqCst);
    let entry = json!({"date": "2026-12-01", "minutes": 300, "project_id": 7, "crm_company_id": 31});
    assert_eq!(w.send(MARA, Method::POST, "/api/v1/entries", entry).await.0, 200);
    let by_customer = format!("/api/v1/report?{period}&group_by=customer");
    let of_customer = format!("/api/v1/report?{period}&crm_company_id=31");
    let csv = format!("/api/v1/report/csv?{period}&group_by=customer");
    let guessing = [by_customer.as_str(), &of_customer, &csv, "/api/v1/hours?crm_company_id=31", "/api/v1/hours?project_id=7"];
    for path in guessing {
        assert_eq!(w.get(MARA, path).await.0, 200, "{path}");
    }
    assert_eq!(w.json(MARA, &of_customer).await["minutes"], 60);
    PROJECTS.store(false, SeqCst);
    for token in [MARA, STACK] {
        for path in guessing {
            let (s, body) = w.get(token, path).await;
            assert_eq!(s, 503, "{path}: {body}");
        }
    }
    let (s, page) = w.get(MARA, &format!("/reports?{period}&group=customer")).await;
    assert!(s == 200 && page.contains("Tiny Projects can"), "{page}");
    assert_eq!(w.json(MARA, &format!("/api/v1/report?{period}&group_by=user")).await["minutes"], 360);
}

/// The service-type picker (ADR 55 follow-up): on the entry form and the
/// timer, active types only, and the entry keeps the type it was given.
#[tokio::test]
async fn service_type_picker_on_entries_and_timer() {
    let w = World::start("services").await;
    let (status, page) = w.get(MARA, "/entries/new").await;
    assert_eq!(status, 200);
    assert!(page.contains(r#"id="e-service""#), "picker shown");
    assert!(page.contains(">Beratung<") && page.contains(">Support<") && !page.contains("Altleistung"));

    // A new entry with a service type.
    let (status, _) =
        w.form(MARA, "/entries/new", &[("date", "2026-12-14"), ("duration", "1:30"), ("work", "-"), ("service", "2")], false).await;
    assert_eq!(status, 303);
    let entries = w.json(MARA, "/api/v1/entries?from=2026-12-14&to=2026-12-14").await;
    let entry = &entries.as_array().unwrap()[0];
    assert_eq!(entry["service_id"], 2);
    let id = entry["id"].as_i64().unwrap();

    // The edit form shows it; a form without the picker keeps it; an
    // empty choice clears it.
    let (_, page) = w.get(MARA, &format!("/entries/{id}/edit")).await;
    assert!(page.contains(r#"<option value="2" selected>Beratung</option>"#), "current type selected");
    let edit = format!("/entries/{id}/edit");
    let base = [("date", "2026-12-14"), ("duration", "2:00"), ("work", "-")];
    assert_eq!(w.form(MARA, &edit, &base, false).await.0, 303);
    assert_eq!(w.json(MARA, &format!("/api/v1/entries/{id}")).await["service_id"], 2);
    let cleared = [base.as_slice(), &[("service", "")]].concat();
    assert_eq!(w.form(MARA, &edit, &cleared, false).await.0, 303);
    assert!(w.json(MARA, &format!("/api/v1/entries/{id}")).await["service_id"].is_null());

    // An archived type stays on the entry that has it.
    let (s, _) =
        w.send(MARA, Method::PUT, &format!("/api/v1/entries/{id}"), json!({"date": "2026-12-14", "minutes": 120, "service_id": 3})).await;
    assert_eq!(s, 200);
    let (_, page) = w.get(MARA, &format!("/entries/{id}/edit")).await;
    assert!(page.contains(r#"<option value="3" selected>Altleistung</option>"#));

    // The timer: picker on the week page, the type on the running timer
    // and on the entry it makes.
    let (_, week) = w.get(MARA, "/week").await;
    assert!(week.contains(r#"id="timer-service""#), "timer picker shown");
    let (s, _) = w.form(MARA, "/timer/start", &[("work", "-"), ("service", "1"), ("billable", "on"), ("week", "")], false).await;
    assert_eq!(s, 303);
    assert_eq!(w.json(MARA, "/api/v1/timer").await["service_id"], 1);
    let (_, week) = w.get(MARA, "/week").await;
    assert!(week.contains("· Support"), "running timer names its type");
    let (s, _) = w.form(MARA, "/timer/stop", &[("week", "")], false).await;
    assert_eq!(s, 303);
    let all = w.json(MARA, "/api/v1/entries").await;
    assert!(all.as_array().unwrap().iter().any(|e| e["service_id"] == 1 && e["start_time"].is_string()), "{all}");
}
