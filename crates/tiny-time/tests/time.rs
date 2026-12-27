//! tiny-time end to end (ADR 38): entries, the timer, the week grid,
//! submitting and approving weeks, reports and the MCP tools, with who
//! may do what. tiny-auth and tiny-projects are faked by local servers.
//! The rules on own weeks and on project sight are in `rules.rs`.

use axum::http::HeaderMap;
use reqwest::Method;
use serde_json::{json, Value};

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Member of a group holding `time.entries.approve`.
const LEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MARA: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const OLE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, caps) = match token {
            ADMIN => (1, "admin", vec![]),
            LEAD => (2, "member", vec!["time.entries.approve"]),
            MARA => (3, "member", vec![]),
            OLE => (5, "member", vec!["time.settings.manage"]),
            GUEST => (4, "guest", vec![]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": [10], "capabilities": caps,
            "time_zone": "Europe/Berlin"},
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

/// tiny-projects: everyone sees projects 3, 4, 7 and 8 (time is only
/// booked on a project its booker sees). No tasks, no names worth
/// reading: the pages show the rows' keys.
async fn fake_projects() -> String {
    use axum::routing::get;
    let p = |id: i64| json!({"id": id, "name": format!("Project {id}"), "description": "", "status": "active", "created_at": "2026-01-01", "group_ids": []});
    let projects = json!([p(3), p(4), p(7), p(8)]);
    let app = axum::Router::new()
        .route("/api/v1/projects", get(move || async move { axum::Json(projects) }))
        .route("/api/v1/tasks", get(|| async { axum::Json(json!([])) }));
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
        let auth_url = fake_auth().await;
        let db = std::env::temp_dir().join(format!("tiny-time-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_time::migrator()).await.unwrap();
        let state = tiny_time::AppState::new(pool, fake_projects().await);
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
}

#[tokio::test]
async fn entries_are_private_and_only_open_ones_change() {
    let w = World::start("entries").await;

    // Guests don't get in.
    assert_eq!(w.get(GUEST, "/api/v1/entries").await.0, 403);

    let (s, mara) = w
        .send(
            MARA,
            Method::POST,
            "/api/v1/entries",
            json!({"date": "2026-12-08", "duration": "1,5", "project_id": 7, "description": "Review"}),
        )
        .await;
    assert_eq!(s, 200, "{mara}");
    assert_eq!((mara["minutes"].as_i64(), mara["status"].as_str(), mara["user_id"].as_i64()), (Some(90), Some("open"), Some(3)));
    let (s, _) =
        w.send(OLE, Method::POST, "/api/v1/entries", json!({"date": "2026-12-08", "start_time": "8:00", "end_time": "12:15"})).await;
    assert_eq!(s, 200);
    let (s, bad) = w.send(MARA, Method::POST, "/api/v1/entries", json!({"date": "2026-12-08", "duration": "lots"})).await;
    assert_eq!((s, bad["code"].as_str()), (400, Some("duration-invalid")), "{bad}");

    // Members see their own entries, whoever they ask for; the approver everyone's.
    let own = w.json(MARA, "/api/v1/entries?user_id=5").await;
    assert_eq!(own.as_array().unwrap().len(), 1);
    assert_eq!(own[0]["user_id"], 3);
    let all = w.json(LEAD, "/api/v1/entries").await;
    assert_eq!(all.as_array().unwrap().len(), 2);
    let ole = &all.as_array().unwrap().iter().find(|e| e["user_id"] == 5).unwrap().clone();
    assert_eq!((ole["minutes"].as_i64(), ole["start_time"].as_str()), (Some(255), Some("08:00")));
    let id = mara["id"].as_i64().unwrap();
    assert_eq!(w.get(OLE, &format!("/api/v1/entries/{id}")).await.0, 404, "other people's entries don't exist for members");

    // Only the owner changes an entry; the approver sees it but may not.
    let change = json!({"date": "2026-12-08", "minutes": 120, "project_id": 7});
    assert_eq!(w.send(OLE, Method::PUT, &format!("/api/v1/entries/{id}"), change.clone()).await.0, 404);
    assert_eq!(w.send(LEAD, Method::PUT, &format!("/api/v1/entries/{id}"), change.clone()).await.0, 403);
    let (s, changed) = w.send(MARA, Method::PUT, &format!("/api/v1/entries/{id}"), change.clone()).await;
    assert_eq!((s, changed["minutes"].as_i64()), (200, Some(120)));

    // Approval is off by default: submitting approves, and the week locks.
    let (s, week) = w.send(MARA, Method::POST, "/api/v1/weeks/2026-W50/submit", json!({})).await;
    assert_eq!((s, week["status"].as_str(), week["minutes"].as_i64()), (200, Some("approved"), Some(120)), "{week}");
    assert_eq!(w.send(MARA, Method::PUT, &format!("/api/v1/entries/{id}"), change).await.0, 409);
    assert_eq!(w.send(MARA, Method::DELETE, &format!("/api/v1/entries/{id}"), json!({})).await.0, 409);
    let (s, again) = w.send(MARA, Method::POST, "/api/v1/weeks/2026-W50/submit", json!({})).await;
    assert_eq!((s, again["code"].as_str()), (400, Some("week-nothing-to-submit")));

    // Admins open an approved week again.
    assert_eq!(w.send(LEAD, Method::POST, "/api/v1/weeks/2026-W50/users/3/reopen", json!({})).await.0, 403);
    let (s, reopened) = w.send(ADMIN, Method::POST, "/api/v1/weeks/2026-W50/users/3/reopen", json!({})).await;
    assert_eq!((s, reopened["status"].as_str()), (200, Some("open")));
    assert_eq!(w.send(MARA, Method::DELETE, &format!("/api/v1/entries/{id}"), json!({})).await.0, 204);
}

#[tokio::test]
async fn weeks_wait_for_approval_when_it_is_switched_on() {
    let w = World::start("approval").await;
    let off = w.json(MARA, "/api/v1/settings").await;
    assert_eq!(off["approval_required"], false);
    let on = json!({"approval_required": true, "rounding_minutes": 15});
    assert_eq!(w.send(LEAD, Method::PUT, "/api/v1/settings", on.clone()).await.0, 403, "settings need time.settings.manage");
    // A member with time.settings.manage changes them, and sees the page and its gear.
    assert_eq!(w.send(OLE, Method::PUT, "/api/v1/settings", json!({"approval_required": false, "rounding_minutes": 5})).await.0, 200);
    let (s, page) = w.get(OLE, "/settings").await;
    assert_eq!(s, 200);
    assert!(page.contains("suite-settings-link"), "gear for settings holders");
    let (s, page) = w.get(LEAD, "/week").await;
    assert_eq!(s, 200);
    assert!(!page.contains("suite-settings-link"), "no gear without the right");
    assert_eq!(w.get(LEAD, "/settings").await.0, 403);
    assert_eq!(w.send(ADMIN, Method::PUT, "/api/v1/settings", json!({"approval_required": true, "rounding_minutes": 0})).await.0, 400);
    assert_eq!(w.send(ADMIN, Method::PUT, "/api/v1/settings", on).await.0, 200);

    for d in ["2026-12-14", "2026-12-15"] {
        assert_eq!(w.send(MARA, Method::POST, "/api/v1/entries", json!({"date": d, "duration": "4h"})).await.0, 200);
    }
    let (_, week) = w.send(MARA, Method::POST, "/api/v1/weeks/2026-W51/submit", json!({})).await;
    assert_eq!(week["status"], "submitted");

    // Withdraw and submit again.
    let (_, back) = w.send(MARA, Method::POST, "/api/v1/weeks/2026-W51/withdraw", json!({})).await;
    assert_eq!(back["status"], "open");
    w.send(MARA, Method::POST, "/api/v1/weeks/2026-W51/submit", json!({})).await;

    // Members can't approve; the approver sees the week waiting.
    assert_eq!(w.send(MARA, Method::POST, "/api/v1/weeks/2026-W51/users/3/approve", json!({})).await.0, 403);
    assert_eq!(w.get(MARA, "/api/v1/weeks/pending").await.0, 403);
    let pending = w.json(LEAD, "/api/v1/weeks/pending").await;
    assert_eq!(pending.as_array().unwrap().len(), 1, "{pending}");
    assert_eq!(
        (pending[0]["user_id"].as_i64(), pending[0]["week"].as_str(), pending[0]["minutes"].as_i64()),
        (Some(3), Some("2026-W51"), Some(480))
    );

    // Sent back with a note: open again, note shown to the owner.
    let (s, returned) =
        w.send(LEAD, Method::POST, "/api/v1/weeks/2026-W51/users/3/return", json!({"note": "Tuesday is missing the project"})).await;
    assert_eq!(
        (s, returned["status"].as_str(), returned["return_note"].as_str()),
        (200, Some("open"), Some("Tuesday is missing the project"))
    );
    let (_, page) = w.get(MARA, "/week?week=2026-W51").await;
    assert!(page.contains("Tuesday is missing the project"), "the note shows on My week");

    // Submitted again and approved.
    w.send(MARA, Method::POST, "/api/v1/weeks/2026-W51/submit", json!({})).await;
    let (_, approvals) = w.get(LEAD, "/approvals").await;
    assert!(approvals.contains("/approvals/3/2026-W51/approve"), "{approvals}");
    let (s, _) = w.form(LEAD, "/approvals/3/2026-W51/approve", &[], false).await;
    assert_eq!(s, 303);
    let week = w.json(MARA, "/api/v1/weeks/2026-W51").await;
    assert_eq!((week["status"].as_str(), week["return_note"].as_str()), (Some("approved"), Some("")));
    assert_eq!(w.get(MARA, "/approvals").await.0, 403, "the approvals page is for approvers");
}

#[tokio::test]
async fn timer_records_an_entry() {
    let w = World::start("timer").await;
    assert_eq!(w.json(MARA, "/api/v1/timer").await, Value::Null);
    let (s, t) = w.send(MARA, Method::POST, "/api/v1/timer/start", json!({"description": "Call", "project_id": 4})).await;
    assert_eq!((s, t["project_id"].as_i64()), (200, Some(4)));
    assert_eq!(w.send(MARA, Method::POST, "/api/v1/timer/start", json!({})).await.0, 409, "one timer at a time");
    assert_eq!(w.json(OLE, "/api/v1/timer").await, Value::Null, "timers are per person");
    let (s, e) = w.send(MARA, Method::POST, "/api/v1/timer/stop", json!({})).await;
    assert_eq!(
        (s, e["minutes"].as_i64(), e["description"].as_str(), e["project_id"].as_i64()),
        (200, Some(1), Some("Call"), Some(4)),
        "{e}"
    );
    assert!(e["start_time"].is_string() && e["end_time"].is_string());
    assert_eq!(w.send(MARA, Method::POST, "/api/v1/timer/stop", json!({})).await.0, 404);

    // From the web: start, page shows it, discard.
    let (s, _) = w
        .form(MARA, "/timer/start", &[("work", "p4t-"), ("description", "Planning"), ("billable", "on"), ("week", "2026-W51")], false)
        .await;
    assert_eq!(s, 303);
    let (_, page) = w.get(MARA, "/week").await;
    assert!(page.contains("/timer/stop") && page.contains("Planning"));
    w.form(MARA, "/timer/discard", &[("week", "2026-W51")], false).await;
    assert_eq!(w.json(MARA, "/api/v1/timer").await, Value::Null);
}

#[tokio::test]
async fn the_week_grid_saves_cells() {
    let w = World::start("grid").await;
    // A typed cell creates an entry; HTMX gets the grid back.
    let (s, html) = w.form(MARA, "/week", &[("week", "2026-W50"), ("c_p7t-_2026-12-09", "2:15")], true).await;
    assert_eq!(s, 200);
    assert!(html.contains("id=\"rt-p7t-\" hx-swap-oob=\"true\">2:15<"), "HTMX gets the row total: {html}");
    assert!(!html.contains("<input class"), "and leaves the cells alone");
    let (_, page) = w.get(MARA, "/week?week=2026-W50").await;
    assert!(page.contains("value=\"2:15\""), "the cell shows the saved value");
    let list = w.json(MARA, "/api/v1/entries").await;
    assert_eq!(
        (list[0]["minutes"].as_i64(), list[0]["project_id"].as_i64(), list[0]["date"].as_str()),
        (Some(135), Some(7), Some("2026-12-09"))
    );

    // Changing it updates the same entry; a bad value keeps what was typed.
    w.form(MARA, "/week", &[("week", "2026-W50"), ("c_p7t-_2026-12-09", "3")], true).await;
    let list = w.json(MARA, "/api/v1/entries").await;
    assert_eq!((list.as_array().unwrap().len(), list[0]["minutes"].as_i64()), (1, Some(180)));
    let (s, html) = w.form(MARA, "/week", &[("week", "2026-W50"), ("c_p7t-_2026-12-10", "soon")], true).await;
    assert_eq!(s, 422);
    assert!(html.contains("can&#x27;t be read") || html.contains("can't be read"), "{html}");
    let (s, html) = w.form(MARA, "/week", &[("week", "2026-W50"), ("c_p7t-_2026-12-10", "soon")], false).await;
    assert_eq!(s, 422);
    assert!(html.contains("value=\"soon\""), "without HTMX the page keeps what was typed");

    // A second entry in that cell makes it read-only.
    w.send(MARA, Method::POST, "/api/v1/entries", json!({"date": "2026-12-09", "minutes": 30, "project_id": 7})).await;
    let (_, page) = w.get(MARA, "/week?week=2026-W50").await;
    assert!(!page.contains("name=\"c_p7t-_2026-12-09\""), "cell with two entries is not an input");
    assert!(page.contains("3:30"));

    // Emptying a single-entry cell deletes it.
    w.form(MARA, "/week", &[("week", "2026-W50"), ("c_p7t-_2026-12-11", "1")], true).await;
    assert_eq!(w.json(MARA, "/api/v1/entries").await.as_array().unwrap().len(), 3);
    w.form(MARA, "/week", &[("week", "2026-W50"), ("c_p7t-_2026-12-11", "")], true).await;
    assert_eq!(w.json(MARA, "/api/v1/entries").await.as_array().unwrap().len(), 2);

    // Copying last week brings the rows without hours.
    let (_, next) = w.get(MARA, "/week?week=2026-W51&copy=1").await;
    assert!(next.contains("name=\"c_p7t-_2026-12-14\" value=\"\""), "row from last week, empty");

    // Rows added from "Add row" stay while more are added.
    let (s, two) = w.get(MARA, "/week?week=2026-W51&add=p3t-&add=p8t9&add=p3t-").await;
    assert_eq!(s, 200);
    assert!(two.contains("name=\"c_p3t-_2026-12-14\"") && two.contains("name=\"c_p8t9_2026-12-14\""));

    // Other people's cells can't be written through the form.
    w.form(OLE, "/week", &[("week", "2026-W50"), ("c_p7t-_2026-12-09", "8")], true).await;
    assert_eq!(w.json(MARA, "/api/v1/entries").await.as_array().unwrap().len(), 2);
    assert_eq!(w.json(OLE, "/api/v1/entries").await.as_array().unwrap().len(), 1, "Ole wrote his own entry");
}

#[tokio::test]
async fn reports_and_mcp_tools() {
    let w = World::start("report").await;
    let out =
        w.mcp(MARA, "log_time", json!({"duration": "2h 15m", "date": "2026-12-14", "project_id": 7, "description": "Workshop"})).await;
    assert!(out.contains("\\\"minutes\\\":135") || out.contains("\"minutes\":135"), "{out}");
    w.mcp(MARA, "log_time", json!({"duration": "45m", "date": "2026-12-15", "billable": false})).await;
    w.mcp(OLE, "log_time", json!({"duration": "1", "date": "2026-12-15", "project_id": 7})).await;
    let bad = w.mcp(MARA, "log_time", json!({"duration": "x"})).await;
    assert!(bad.contains("error"), "{bad}");

    let own = w.json(MARA, "/api/v1/report?from=2026-12-14&to=2026-12-20").await;
    assert_eq!((own["minutes"].as_i64(), own["billable_minutes"].as_i64()), (Some(180), Some(135)), "{own}");
    assert_eq!(own["rows"][0]["key"], "project:7");
    let by_user = w.json(LEAD, "/api/v1/report?from=2026-12-14&to=2026-12-20&group_by=user").await;
    assert_eq!(by_user["rows"].as_array().unwrap().len(), 2);
    assert_eq!(by_user["minutes"], 240);
    assert_eq!(w.get(LEAD, "/api/v1/report?from=2026-12-20&to=2026-12-14").await.0, 400);

    let listed = w.mcp(OLE, "list_time", json!({})).await;
    assert!(listed.contains("2026-12-15") && !listed.contains("Workshop"), "Ole sees only his own: {listed}");
    let report = w.mcp(LEAD, "time_report", json!({"from": "2026-12-14", "to": "2026-12-20", "group_by": "day"})).await;
    assert!(report.contains("2026-12-14") && report.contains("2026-12-15"), "{report}");

    // The entries page: approvers pick a person, members don't.
    let (_, lead) = w.get(LEAD, "/entries?from=2026-12-14&to=2026-12-20").await;
    assert!(lead.contains("name=\"user\"") && lead.contains("Workshop"));
    let (_, ole) = w.get(OLE, "/entries?from=2026-12-14&to=2026-12-20").await;
    assert!(!ole.contains("name=\"user\"") && !ole.contains("Workshop"));
}

/// The form shows a duration that the clock times don't say themselves,
/// and keeps what it has no field for.
#[tokio::test]
async fn saving_the_entry_form_keeps_a_break_and_the_customer() {
    let w = World::start("entry-form").await;
    let entry = json!({"date": "2026-12-08", "start_time": "9:00", "end_time": "17:00", "minutes": 450, "crm_company_id": 5});
    let (s, e) = w.send(MARA, Method::POST, "/api/v1/entries", entry).await;
    assert_eq!((s, e["minutes"].as_i64()), (200, Some(450)), "{e}");
    let path = format!("/entries/{}/edit", e["id"]);
    let (_, page) = w.get(MARA, &path).await;
    assert!(page.contains("value=\"7:30\""), "{page}");

    let form = |end: &'static str| {
        [("date", "2026-12-08"), ("start_time", "09:00"), ("end_time", end), ("duration", "7:30"), ("description", "Fair")]
    };
    for (end, minutes) in [("17:00", 450), ("18:00", 510)] {
        let (s, body) = w.form(MARA, &path, &form(end), false).await;
        assert_eq!(s, 303, "{body}");
        let saved = w.json(MARA, "/api/v1/entries").await[0].clone();
        assert_eq!((saved["minutes"].as_i64(), saved["crm_company_id"].as_i64()), (Some(minutes), Some(5)), "{saved}");
        w.send(
            MARA,
            Method::PUT,
            &format!("/api/v1/entries/{}", e["id"]),
            json!({"date": "2026-12-08", "start_time": "9:00", "end_time": "17:00", "minutes": 450, "crm_company_id": 5}),
        )
        .await;
    }

    // Stopped or started in another tab: back to the week, no error page.
    assert_eq!(w.form(MARA, "/timer/stop", &[("week", "2026-W50")], false).await.0, 303);
    assert_eq!(w.form(MARA, "/timer/start", &[("week", "2026-W50"), ("work", "p-t-")], false).await.0, 303);
    assert_eq!(w.form(MARA, "/timer/start", &[("week", "2026-W50"), ("work", "p-t-")], false).await.0, 303);
}
