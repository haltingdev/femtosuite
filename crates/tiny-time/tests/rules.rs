//! Two rules of tiny-time end to end, over REST, the web UI and MCP:
//! nobody approves their own week (admins included), and time is only
//! booked on a project its booker sees in tiny-projects. tiny-auth and
//! tiny-projects are faked by local servers.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

use axum::http::HeaderMap;
use reqwest::Method;
use serde_json::{json, Value};

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// The team's only approver (`time.entries.approve`), not an admin.
const LEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MARA: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const OLE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

fn bearer(headers: &HeaderMap) -> &str {
    headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ")
}

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let (id, role, caps) = match bearer(&headers) {
            ADMIN => (1, "admin", vec![]),
            LEAD => (2, "member", vec!["time.entries.approve"]),
            MARA => (3, "member", vec![]),
            OLE => (5, "member", vec![]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": [10], "capabilities": caps,
            "time_zone": "Europe/Berlin"},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    serve(axum::Router::new().route("/api/v1/session", get(session))).await
}

/// tiny-projects: everyone sees project 8 ("Beta shop"), everyone but Ole
/// project 7 ("Acme website"). `up` off: the list is 503. `ole_sees_8`
/// off: Ole has lost project 8 too.
async fn fake_projects(up: fn() -> bool, ole_sees_8: fn() -> bool) -> String {
    use axum::routing::get;
    let projects = move |headers: HeaderMap| async move {
        if !up() {
            return Err(axum::http::StatusCode::SERVICE_UNAVAILABLE);
        }
        let p = |id: i64, name: &str| json!({"id": id, "name": name, "description": "", "status": "active", "created_at": "2026-01-01", "group_ids": []});
        let ole = bearer(&headers) == OLE;
        let mut v = Vec::new();
        if !ole || ole_sees_8() {
            v.push(p(8, "Beta shop"));
        }
        if !ole {
            v.push(p(7, "Acme website"));
        }
        Ok(axum::Json(json!(v)))
    };
    serve(axum::Router::new().route("/api/v1/projects", get(projects)).route("/api/v1/tasks", get(|| async { axum::Json(json!([])) })))
        .await
}

struct World {
    base: String,
    http: reqwest::Client,
}

impl World {
    async fn start(name: &str, projects_url: String) -> World {
        let auth_url = fake_auth().await;
        let db = std::env::temp_dir().join(format!("tiny-time-rules-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_time::migrator()).await.unwrap();
        let state = tiny_time::AppState::new(pool, projects_url);
        let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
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

    async fn post(&self, token: &str, path: &str, body: Value) -> (u16, Value) {
        self.send(token, Method::POST, path, body).await
    }

    async fn form(&self, token: &str, path: &str, body: &[(&str, &str)], htmx: bool) -> (u16, String) {
        let mut req = self.http.post(format!("{}{path}", self.base)).bearer_auth(token).form(body);
        if htmx {
            req = req.header("HX-Request", "true");
        }
        let r = req.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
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
        let init = post(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "time-test", "version": "1"}}}),
            None,
        )
        .await
        .unwrap();
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        let _ = init.text().await;
        let _ = post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await.unwrap();
        let res = post(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args}}), session)
            .await
            .unwrap();
        res.text().await.unwrap()
    }

    /// How many entries the person has.
    async fn count(&self, token: &str) -> usize {
        self.json(token, "/api/v1/entries").await.as_array().unwrap().len()
    }

    async fn week_status(&self, token: &str, week: &str) -> String {
        self.json(token, &format!("/api/v1/weeks/{week}")).await["status"].as_str().unwrap().to_string()
    }
}

/// An approver's own week is approved by someone else: the team's only
/// approver needs an admin, an admin needs another approver or admin.
#[tokio::test]
async fn nobody_approves_their_own_week() {
    let w = World::start("own-week", fake_projects(|| true, || true).await).await;
    let on = json!({"approval_required": true, "rounding_minutes": 1});
    assert_eq!(w.send(ADMIN, Method::PUT, "/api/v1/settings", on).await.0, 200);
    for token in [LEAD, MARA, ADMIN] {
        assert_eq!(w.post(token, "/api/v1/entries", json!({"date": "2026-12-14", "duration": "8h"})).await.0, 200);
        assert_eq!(w.post(token, "/api/v1/weeks/2026-W51/submit", json!({})).await.1["status"], "submitted");
    }

    // The only approver (not an admin): REST and the web form refuse
    // their own week, approving and sending back alike.
    let (s, body) = w.post(LEAD, "/api/v1/weeks/2026-W51/users/2/approve", json!({})).await;
    assert_eq!(s, 403, "{body}");
    assert!(body["error"].as_str().unwrap().contains("their own week"), "{body}");
    assert_eq!(w.post(LEAD, "/api/v1/weeks/2026-W51/users/2/return", json!({"note": "fine"})).await.0, 403);
    assert_eq!(w.form(LEAD, "/approvals/2/2026-W51/approve", &[], false).await.0, 403);
    assert_eq!(w.form(LEAD, "/approvals/2/2026-W51/return", &[("note", "fine")], false).await.0, 403);
    assert_eq!(w.week_status(LEAD, "2026-W51").await, "submitted", "nothing changed");

    // They see it waiting, without the buttons and with the reason.
    let pending = w.json(LEAD, "/api/v1/weeks/pending").await;
    assert_eq!(pending.as_array().unwrap().len(), 3, "{pending}");
    let (_, page) = w.get(LEAD, "/approvals").await;
    assert!(page.contains("/approvals/3/2026-W51/approve") && page.contains("/approvals/1/2026-W51/approve"), "{page}");
    assert!(!page.contains("/approvals/2/2026-W51/approve") && !page.contains("/approvals/2/2026-W51/return"), "{page}");
    assert!(page.contains("Your own week"), "{page}");
    let (_, week) = w.get(LEAD, "/week?week=2026-W51").await;
    assert!(week.contains("approve your own week"), "My week says who has to approve: {week}");
    let (_, week) = w.get(MARA, "/week?week=2026-W51").await;
    assert!(!week.contains("approve your own week"), "members couldn't approve anyway");
    let (_, german) =
        w.http.get(format!("{}/approvals", w.base)).bearer_auth(LEAD).header("accept-language", "de").send().await.map(|r| (0, r)).unwrap();
    assert!(german.text().await.unwrap().contains("Deine eigene Woche"));

    // Other people's weeks, and withdrawing their own, work as before.
    assert_eq!(w.post(LEAD, "/api/v1/weeks/2026-W51/users/3/approve", json!({})).await.1["status"], "approved");
    assert_eq!(w.post(LEAD, "/api/v1/weeks/2026-W51/withdraw", json!({})).await.1["status"], "open");
    assert_eq!(w.post(LEAD, "/api/v1/weeks/2026-W51/submit", json!({})).await.1["status"], "submitted");

    // The same for an admin: no exception.
    assert_eq!(w.post(ADMIN, "/api/v1/weeks/2026-W51/users/1/approve", json!({})).await.0, 403);
    assert_eq!(w.post(ADMIN, "/api/v1/weeks/2026-W51/users/1/return", json!({})).await.0, 403);
    assert_eq!(w.form(ADMIN, "/approvals/1/2026-W51/approve", &[], false).await.0, 403);
    let (_, page) = w.get(ADMIN, "/approvals").await;
    assert!(page.contains("/approvals/2/2026-W51/approve") && !page.contains("/approvals/1/2026-W51/approve"), "{page}");
    let (_, week) = w.get(ADMIN, "/week?week=2026-W51").await;
    assert!(week.contains("approve your own week"), "{week}");

    // Each signs off the other's hours.
    assert_eq!(w.post(ADMIN, "/api/v1/weeks/2026-W51/users/2/approve", json!({})).await.1["status"], "approved");
    let (s, _) = w.form(LEAD, "/approvals/1/2026-W51/approve", &[], false).await;
    assert_eq!(s, 303);
    assert_eq!(w.week_status(ADMIN, "2026-W51").await, "approved");
    let (_, week) = w.get(ADMIN, "/week?week=2026-W51").await;
    assert!(!week.contains("approve your own week"), "nothing is waiting any more");

    // Without approval, submitting closes the week: that is no approval
    // by anyone, and it stays.
    let off = json!({"approval_required": false, "rounding_minutes": 1});
    assert_eq!(w.send(ADMIN, Method::PUT, "/api/v1/settings", off).await.0, 200);
    assert_eq!(w.post(LEAD, "/api/v1/entries", json!({"date": "2026-12-21", "duration": "8h"})).await.0, 200);
    assert_eq!(w.post(LEAD, "/api/v1/weeks/2026-W52/submit", json!({})).await.1["status"], "approved");
}

/// Booking on a project needs sight of it, on every way in; a hidden
/// project answers like one that doesn't exist.
#[tokio::test]
async fn booking_needs_sight_of_the_project() {
    static OLE_SEES_8: AtomicBool = AtomicBool::new(true);
    let w = World::start("sight", fake_projects(|| true, || OLE_SEES_8.load(SeqCst)).await).await;
    let day = |d: u8, project: Option<i64>| json!({"date": format!("2026-12-{d}"), "minutes": 60, "project_id": project});

    // REST: Ole doesn't see project 7; it answers like project 999.
    let (s, hidden) = w.post(OLE, "/api/v1/entries", day(14, Some(7))).await;
    assert_eq!((s, hidden["code"].as_str()), (400, Some("entry-project-unknown")), "{hidden}");
    let (s, missing) = w.post(OLE, "/api/v1/entries", day(14, Some(999))).await;
    assert_eq!((s, &missing), (400, &hidden), "a hidden project answers like a missing one");
    assert_eq!(w.post(MARA, "/api/v1/entries", day(14, Some(7))).await.0, 200, "Mara sees it");
    let (s, on_8) = w.post(OLE, "/api/v1/entries", day(14, Some(8))).await;
    assert_eq!(s, 200, "{on_8}");
    let (s, plain) = w.post(OLE, "/api/v1/entries", day(15, None)).await;
    assert_eq!(s, 200, "{plain}");
    let (on_8, plain) = (on_8["id"].as_i64().unwrap(), plain["id"].as_i64().unwrap());

    // Moving an entry there is refused too; the timer as well.
    assert_eq!(w.send(OLE, Method::PUT, &format!("/api/v1/entries/{plain}"), day(15, Some(7))).await.0, 400);
    assert_eq!(w.send(OLE, Method::PUT, &format!("/api/v1/entries/{plain}"), day(15, Some(8))).await.0, 200);
    assert_eq!(w.send(OLE, Method::PUT, &format!("/api/v1/entries/{plain}"), day(15, None)).await.0, 200);
    let (s, timer) = w.post(OLE, "/api/v1/timer/start", json!({"project_id": 7})).await;
    assert_eq!((s, timer["code"].as_str()), (400, Some("entry-project-unknown")));
    assert_eq!(w.json(OLE, "/api/v1/timer").await, Value::Null);
    let (s, page) = w.form(OLE, "/timer/start", &[("work", "p7t-"), ("week", "2026-W51")], false).await;
    assert!(s == 422 && page.contains("/timer/start"), "the week again, with the reason: {s}");
    assert_eq!(w.form(OLE, "/timer/start", &[("work", "p8t-"), ("week", "2026-W51")], false).await.0, 303);
    assert_eq!(w.send(OLE, Method::POST, "/api/v1/timer/stop", json!({})).await.1["project_id"], 8);
    assert_eq!(w.count(OLE).await, 3);

    // MCP.
    let out = w.mcp(OLE, "log_time", json!({"duration": "1", "date": "2026-12-16", "project_id": 7})).await;
    assert!(out.contains("error") && out.contains("project"), "{out}");
    let out = w.mcp(OLE, "log_time", json!({"duration": "1", "date": "2026-12-16", "project_id": 8})).await;
    assert!(out.contains("Beta shop"), "{out}");
    assert_eq!(w.count(OLE).await, 4);

    // The web: the entry form and the week grid say so and book nothing.
    let (s, page) = w.form(OLE, "/entries/new", &[("date", "2026-12-17"), ("duration", "1"), ("work", "p7t-")], false).await;
    assert_eq!(s, 422);
    assert!(page.contains("exist, or you can"), "{page}");
    let (s, html) = w.form(OLE, "/week", &[("week", "2026-W51"), ("c_p7t-_2026-12-17", "2")], true).await;
    assert_eq!(s, 422);
    assert!(html.contains("exist, or you can"), "{html}");
    assert_eq!(w.form(OLE, "/week", &[("week", "2026-W51"), ("c_p7t-_2026-12-17", "2")], false).await.0, 422);
    assert_eq!(w.count(OLE).await, 4);
    // "Add row" only gives rows for projects the person sees.
    let (_, page) = w.get(OLE, "/week?week=2026-W50&add=p7t-&add=p8t-").await;
    assert!(page.contains("name=\"c_p8t-_2026-12-08\"") && !page.contains("p7t-"), "{page}");
    let (_, page) = w.get(MARA, "/week?week=2026-W50&add=p7t-").await;
    assert!(page.contains("name=\"c_p7t-_2026-12-08\""));

    // Ole loses project 8. His entry on it stays his to correct (hours,
    // note, taking it off the project), but nothing new goes there.
    OLE_SEES_8.store(false, SeqCst);
    let change = json!({"date": "2026-12-14", "minutes": 90, "project_id": 8, "description": "Corrected"});
    let (s, changed) = w.send(OLE, Method::PUT, &format!("/api/v1/entries/{on_8}"), change).await;
    assert_eq!((s, changed["minutes"].as_i64(), changed["project_id"].as_i64()), (200, Some(90), Some(8)), "{changed}");
    assert_eq!(w.send(OLE, Method::PUT, &format!("/api/v1/entries/{on_8}"), day(14, Some(7))).await.0, 400, "not to another hidden one");
    assert_eq!(w.post(OLE, "/api/v1/entries", day(18, Some(8))).await.0, 400);
    assert_eq!(w.send(OLE, Method::PUT, &format!("/api/v1/entries/{plain}"), day(15, Some(8))).await.0, 400);
    // The grid: the existing cell is typed into, an empty one is not offered.
    let (_, page) = w.get(OLE, "/week?week=2026-W51").await;
    assert!(page.contains("name=\"c_p8t-_2026-12-14\" value=\"1:30\""), "{page}");
    assert!(!page.contains("name=\"c_p8t-_2026-12-18\""), "{page}");
    assert!(!page.contains("Beta shop"), "and the name is gone (ADR 38)");
    let (s, _) = w.form(OLE, "/week", &[("week", "2026-W51"), ("c_p8t-_2026-12-14", "2")], true).await;
    assert_eq!(s, 200);
    assert_eq!(w.json(OLE, &format!("/api/v1/entries/{on_8}")).await["minutes"], 120);
    assert_eq!(w.form(OLE, "/week", &[("week", "2026-W51"), ("c_p8t-_2026-12-18", "2")], true).await.0, 422);
    // The entry form keeps the project selected instead of dropping it.
    let (_, form) = w.get(OLE, &format!("/entries/{on_8}/edit")).await;
    assert!(form.contains("value=\"p8t-\" selected"), "{form}");
    let (s, _) =
        w.form(OLE, &format!("/entries/{on_8}/edit"), &[("date", "2026-12-14"), ("duration", "2:30"), ("work", "p8t-")], false).await;
    assert_eq!(s, 303);
    let kept = w.json(OLE, &format!("/api/v1/entries/{on_8}")).await;
    assert_eq!((kept["minutes"].as_i64(), kept["project_id"].as_i64()), (Some(150), Some(8)));
    assert_eq!(w.count(OLE).await, 4);
    // And the week is submitted as usual.
    assert_eq!(w.post(OLE, "/api/v1/weeks/2026-W51/submit", json!({})).await.1["status"], "approved");
}

/// While tiny-projects doesn't answer, nothing new is booked on a
/// project (503, or a message on the page); everything else works.
#[tokio::test]
async fn project_bookings_wait_for_tiny_projects() {
    static UP: AtomicBool = AtomicBool::new(true);
    let w = World::start("sight-down", fake_projects(|| UP.load(SeqCst), || true).await).await;
    let day = |d: u8, project: Option<i64>| json!({"date": format!("2026-12-{d}"), "minutes": 60, "project_id": project});
    let (_, on_7) = w.post(MARA, "/api/v1/entries", day(14, Some(7))).await;
    let on_7 = on_7["id"].as_i64().unwrap();
    assert_eq!(w.post(MARA, "/api/v1/timer/start", json!({"project_id": 7})).await.0, 200);

    UP.store(false, SeqCst);
    let (s, body) = w.post(MARA, "/api/v1/entries", day(15, Some(7))).await;
    assert_eq!(s, 503, "{body}");
    // The running timer still stops: its hours were worked.
    assert_eq!(w.post(MARA, "/api/v1/timer/stop", json!({})).await.1["project_id"], 7);
    assert_eq!(w.post(MARA, "/api/v1/timer/start", json!({"project_id": 7})).await.0, 503);
    assert_eq!(w.post(MARA, "/api/v1/timer/start", json!({})).await.0, 200, "a timer without a project starts");
    assert_eq!(w.send(MARA, Method::DELETE, "/api/v1/timer", json!({})).await.0, 204);

    // Without a project, and on entries that already have theirs.
    let (s, plain) = w.post(MARA, "/api/v1/entries", day(15, None)).await;
    assert_eq!(s, 200);
    let plain = plain["id"].as_i64().unwrap();
    let longer = json!({"date": "2026-12-14", "minutes": 120, "project_id": 7});
    assert_eq!(w.send(MARA, Method::PUT, &format!("/api/v1/entries/{on_7}"), longer).await.0, 200);
    assert_eq!(w.send(MARA, Method::PUT, &format!("/api/v1/entries/{plain}"), day(15, Some(7))).await.0, 503);
    let (s, _) = w.form(MARA, "/week", &[("week", "2026-W51"), ("c_p7t-_2026-12-14", "3")], true).await;
    assert_eq!(s, 200, "the grid changes the existing cell");
    assert_eq!(w.json(MARA, &format!("/api/v1/entries/{on_7}")).await["minutes"], 180);

    // MCP and the web say what is wrong and book nothing.
    let out = w.mcp(MARA, "log_time", json!({"duration": "1", "date": "2026-12-16", "project_id": 7})).await;
    assert!(out.contains("error") && out.contains("tiny-projects"), "{out}");
    let (s, html) = w.form(MARA, "/week", &[("week", "2026-W51"), ("c_p7t-_2026-12-16", "2")], true).await;
    assert_eq!(s, 422);
    assert!(html.contains("be booked on a project right now"), "{html}");
    let (s, page) = w.form(MARA, "/entries/new", &[("date", "2026-12-16"), ("duration", "1"), ("work", "p7t-")], false).await;
    assert_eq!(s, 422);
    assert!(page.contains("be booked on a project right now"), "{page}");
    let out = w.mcp(MARA, "log_time", json!({"duration": "1", "date": "2026-12-16"})).await;
    assert!(out.contains("minutes"), "{out}");
    assert_eq!(w.count(MARA).await, 4, "the first entry, the timer's, and two without a project");

    UP.store(true, SeqCst);
    assert_eq!(w.post(MARA, "/api/v1/entries", day(16, Some(7))).await.0, 200);
}
