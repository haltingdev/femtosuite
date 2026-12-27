//! Pay data end to end (plan time-tracking.md step 2, ADR 38): pay
//! models, absences, overtime paid out, statements, closing months, and
//! who may see and change what. tiny-auth is faked by a local server.

use axum::http::HeaderMap;
use reqwest::Method;
use serde_json::{json, Value};

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Member of a group holding `time.entries.approve`.
const LEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MARA: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const OLE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
/// Member of a group holding `time.pay.read`.
const PAYROLL: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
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
            GUEST => (4, "guest", vec![]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": [10], "capabilities": caps,
            "time_zone": "Europe/Berlin"},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    // User 5 has no account any more.
    let users = || async {
        axum::Json(json!([{"id": 1, "email": "u1@example.com", "name": "User 1"}, {"id": 3, "email": "u3@example.com", "name": ""}]))
    };
    let app = axum::Router::new().route("/api/v1/session", get(session)).route("/api/v1/users", get(users));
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
        Self::start_with(name, None).await
    }

    /// With the stack secret tiny-time learns the names of people.
    async fn start_with(name: &str, secret: Option<&str>) -> World {
        let auth_url = fake_auth().await;
        let db = std::env::temp_dir().join(format!("tiny-time-pay-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_time::migrator()).await.unwrap();
        let state = tiny_time::AppState::new(pool, fake_projects().await);
        let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
        let auth = if let Some(secret) = secret { auth.with_stack_secret(secret) } else { auth };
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
async fn pay_models_absences_and_month_close() {
    let w = World::start("close").await;

    // Pay data is private: own yes, others' only with time.pay.read.
    assert_eq!(w.json(MARA, "/api/v1/pay-models").await, json!([]));
    assert_eq!(w.get(OLE, "/api/v1/pay-models?user_id=3").await.0, 404);
    assert_eq!(w.get(PAYROLL, "/api/v1/pay-models?user_id=3").await.0, 200);
    assert_eq!(w.get(MARA, "/team").await.0, 403);
    assert_eq!(w.get(GUEST, "/api/v1/pay-models").await.0, 403);

    // Only admins change it.
    let fixed = json!({"user_id": 3, "valid_from": "2026-11-01", "kind": "fixed", "monthly_salary_cents": 400000,
        "weekly_minutes": 2400, "state": "BY"});
    assert_eq!(w.send(PAYROLL, Method::POST, "/api/v1/pay-models", fixed.clone()).await.0, 403);
    let (s, bad) =
        w.send(ADMIN, Method::POST, "/api/v1/pay-models", json!({"user_id": 3, "valid_from": "2026-11-01", "kind": "fixed"})).await;
    assert_eq!((s, bad["code"].as_str()), (400, Some("pay-salary-required")));
    let (s, model) = w.send(ADMIN, Method::POST, "/api/v1/pay-models", fixed).await;
    assert_eq!((s, model["working_days"].as_str()), (200, Some("12345")), "{model}");

    // A week of vacation skips the weekend; half a sick day.
    let (s, vac) = w
        .send(ADMIN, Method::POST, "/api/v1/absences", json!({"user_id": 3, "from": "2026-11-02", "to": "2026-11-08", "kind": "vacation"}))
        .await;
    assert_eq!((s, vac.as_array().map(Vec::len)), (200, Some(5)), "{vac}");
    w.send(ADMIN, Method::POST, "/api/v1/absences", json!({"user_id": 3, "from": "2026-11-09", "kind": "sick", "half_day": true})).await;
    assert_eq!(w.json(MARA, "/api/v1/absences?from=2026-11-01&to=2026-11-30").await.as_array().unwrap().len(), 6);
    assert_eq!(w.get(OLE, "/api/v1/absences?user_id=3").await.0, 404, "absences are pay data too");

    // Hours: two counted days, one still open.
    for (d, m) in [("2026-11-10", 480), ("2026-11-11", 600)] {
        w.send(MARA, Method::POST, "/api/v1/entries", json!({"date": d, "minutes": m, "project_id": 7})).await;
    }
    w.send(MARA, Method::POST, "/api/v1/weeks/2026-W46/submit", json!({})).await;
    let (_, open) = w.send(MARA, Method::POST, "/api/v1/entries", json!({"date": "2026-11-20", "minutes": 60})).await;
    w.send(ADMIN, Method::POST, "/api/v1/overtime", json!({"user_id": 3, "month": "2026-11", "duration": "1"})).await;

    // November in Bavaria: 21 working days, 5 vacation, half sick → 15.5 × 8 h.
    let s = w.json(MARA, "/api/v1/statements/3/2026-11").await;
    assert_eq!(
        (s["kind"].as_str(), s["target_minutes"].as_i64(), s["worked_minutes"].as_i64(), s["pending_minutes"].as_i64()),
        (Some("fixed"), Some(7440), Some(1080), Some(60)),
        "{s}"
    );
    assert_eq!((s["paid_out_minutes"].as_i64(), s["closing_balance_minutes"].as_i64()), (Some(60), Some(1080 - 7440 - 60)));
    assert_eq!(s["cost_per_hour_cents"], Value::Null, "only pay readers see the cost per hour");
    let p = w.json(PAYROLL, "/api/v1/statements/3/2026-11").await;
    assert_eq!(p["cost_per_hour_cents"].as_i64(), Some((400000 * 60 + 3720) / 7440));
    assert_eq!(w.get(OLE, "/api/v1/statements/3/2026-11").await.0, 404);

    // CSV for the payroll accountant.
    let (s, csv) = w.get(PAYROLL, "/api/v1/statements/3/2026-11/csv").await;
    assert_eq!(s, 200);
    assert!(csv.contains("Target hours,124.00") && csv.contains("2026-11-02,0.00,0.00,Vacation"), "{csv}");

    // Closing: not while hours don't count, not by pay readers, not before the month is over.
    assert_eq!(w.send(PAYROLL, Method::POST, "/api/v1/statements/3/2026-11/close", json!({})).await.0, 403);
    let (s, e) = w.send(ADMIN, Method::POST, "/api/v1/statements/3/2026-11/close", json!({})).await;
    assert_eq!((s, e["code"].as_str()), (400, Some("month-pending")), "{e}");
    let (s, e) = w.send(ADMIN, Method::POST, "/api/v1/statements/3/2099-01/close", json!({"force": true})).await;
    assert_eq!((s, e["code"].as_str()), (400, Some("month-not-over")));
    let (s, closed) = w.send(ADMIN, Method::POST, "/api/v1/statements/3/2026-11/close", json!({"force": true})).await;
    assert_eq!((s, closed["closed"].as_bool(), closed["closed_by"].as_str()), (200, Some(true), Some("u1@example.com")), "{closed}");

    // The month is locked now.
    let id = open["id"].as_i64().unwrap();
    assert_eq!(w.send(MARA, Method::PUT, &format!("/api/v1/entries/{id}"), json!({"date": "2026-11-20", "minutes": 90})).await.0, 409);
    assert_eq!(w.send(MARA, Method::POST, "/api/v1/entries", json!({"date": "2026-11-21", "minutes": 30})).await.0, 409);
    assert_eq!(
        w.send(ADMIN, Method::POST, "/api/v1/absences", json!({"user_id": 3, "from": "2026-11-23", "kind": "vacation"})).await.0,
        409
    );
    assert_eq!(
        w.send(
            ADMIN,
            Method::POST,
            "/api/v1/pay-models",
            json!({"user_id": 3, "valid_from": "2026-11-15", "kind": "hourly", "hourly_rate_cents": 1})
        )
        .await
        .0,
        409
    );
    let (_, week) = w.get(MARA, "/week?week=2026-W47").await;
    assert!(!week.contains("name=\"c_p-t-_2026-11-20\""), "closed days aren't typed into");

    // The stored statement stays even when hours change around it; December opens with its balance.
    let dec = w.json(MARA, "/api/v1/statements/3/2026-12").await;
    assert_eq!(dec["opening_balance_minutes"], closed["closing_balance_minutes"]);

    // Months close in order and reopen from the latest.
    let (s, e) = w.send(ADMIN, Method::POST, "/api/v1/statements/3/2026-10/close", json!({"force": true})).await;
    assert_eq!((s, e["code"].as_str()), (400, Some("month-later-closed")));
    assert_eq!(w.send(ADMIN, Method::POST, "/api/v1/statements/3/2026-11/reopen", json!({})).await.0, 204);
    assert_eq!(w.send(MARA, Method::PUT, &format!("/api/v1/entries/{id}"), json!({"date": "2026-11-20", "minutes": 90})).await.0, 200);

    // None is left out in between: its hours would be missing from the balance.
    assert_eq!(w.send(ADMIN, Method::POST, "/api/v1/statements/3/2026-09/close", json!({})).await.0, 200);
    let (s, e) = w.send(ADMIN, Method::POST, "/api/v1/statements/3/2026-11/close", json!({"force": true})).await;
    assert_eq!((s, e["code"].as_str()), (400, Some("month-earlier-open")), "{e}");
    let (_, page) = w.get(ADMIN, "/team/3/2026-11").await;
    assert!(page.contains("October 2026") && !page.contains("/close\""), "it names the month to close first: {page}");
    assert_eq!(w.send(ADMIN, Method::POST, "/api/v1/statements/3/2026-10/close", json!({})).await.0, 200);
    assert_eq!(w.send(ADMIN, Method::POST, "/api/v1/statements/3/2026-11/close", json!({"force": true})).await.0, 200);
}

#[tokio::test]
async fn hourly_pay_team_page_and_web_forms() {
    let w = World::start("web").await;
    // An admin sets Ole up as hourly from the web form, with a German amount.
    let (s, _) = w
        .form(
            ADMIN,
            "/team/5/pay-models",
            &[
                ("valid_from", "2026-11-01"),
                ("kind", "hourly"),
                ("amount", "32,50"),
                ("currency", "eur"),
                ("day", "1"),
                ("day", "2"),
                ("day", "3"),
            ],
            false,
        )
        .await;
    assert_eq!(s, 303);
    let models = w.json(OLE, "/api/v1/pay-models").await;
    assert_eq!(
        (models[0]["hourly_rate_cents"].as_i64(), models[0]["working_days"].as_str(), models[0]["currency"].as_str()),
        (Some(3250), Some("123"), Some("EUR"))
    );
    let (s, page) =
        w.form(ADMIN, "/team/5/pay-models", &[("valid_from", "2026-12-01"), ("kind", "fixed"), ("amount", "lots")], false).await;
    assert_eq!(s, 422);
    assert!(page.contains("can&#x27;t be read") || page.contains("can't be read"), "{page}");
    assert!(page.contains("value=\"lots\"") && page.contains("value=\"2026-12-01\""), "what was typed stays: {page}");
    let (s, page) = w.form(ADMIN, "/team/5/overtime", &[("month", "2026-11"), ("hours", "many"), ("note", "bonus")], false).await;
    assert_eq!(s, 422);
    assert!(page.contains("value=\"many\"") && page.contains("value=\"bonus\""), "{page}");
    let absence = [("user_id", "5"), ("from", "2026-12-24"), ("to", "2026-12-01"), ("kind", "sick"), ("note", "flu")];
    let (s, page) = w.form(ADMIN, "/absences", &absence, false).await;
    assert_eq!(s, 422);
    assert!(page.contains("value=\"2026-12-24\"") && page.contains("value=\"flu\"") && page.contains("value=\"sick\" selected"), "{page}");

    w.send(OLE, Method::POST, "/api/v1/entries", json!({"date": "2026-11-03", "minutes": 150})).await;
    w.send(OLE, Method::POST, "/api/v1/weeks/2026-W45/submit", json!({})).await;
    let s = w.json(OLE, "/api/v1/statements/5/2026-11").await;
    assert_eq!((s["kind"].as_str(), s["pay_cents"].as_i64(), s["target_minutes"].as_i64()), (Some("hourly"), Some(8125), Some(0)));

    // Team page: pay readers see everyone, members their own month only.
    let (s, team) = w.get(PAYROLL, "/team").await;
    assert_eq!(s, 200);
    assert!(team.contains("/team/5") && team.contains("32.50 EUR"), "{team}");
    let (s, person) = w.get(PAYROLL, "/team/5").await;
    assert_eq!(s, 200);
    assert!(!person.contains("/team/5/pay-models\""), "only admins get the forms");
    let (_, person) = w.get(ADMIN, "/team/5").await;
    assert!(person.contains("action=\"/team/5/pay-models\""));
    let (s, mine) = w.get(OLE, "/month?month=2026-11").await;
    assert_eq!(s, 200);
    assert!(mine.contains("81.25 EUR") && !mine.contains("/team"), "own pay, no team link: {mine}");
    let (_, statement) = w.get(PAYROLL, "/team/5/2026-11").await;
    assert!(statement.contains("81.25 EUR") && !statement.contains("/close\""), "pay readers can't close");
    let (_, statement) = w.get(ADMIN, "/team/5/2026-11").await;
    assert!(statement.contains("/team/5/2026-11/close"));

    // Absences from the web, and the holiday list.
    let (s, _) =
        w.form(ADMIN, "/absences", &[("user_id", "5"), ("from", "2026-12-21"), ("to", "2026-12-31"), ("kind", "vacation")], false).await;
    assert_eq!(s, 303);
    let days = w.json(OLE, "/api/v1/absences?from=2026-12-01&to=2026-12-31").await;
    // Mon–Wed only, without Christmas holidays: 21, 22, 23, 28, 29, 30.
    assert_eq!(days.as_array().unwrap().len(), 6, "{days}");
    let hol = w.json(OLE, "/api/v1/holidays?year=2026&state=SN").await;
    assert!(hol.as_array().unwrap().iter().any(|h| h["id"] == "repentance_day" && h["date"] == "2026-11-18"));
}

#[tokio::test]
async fn working_time_sheet_and_who_sees_it() {
    let w = World::start("worktime").await;
    // Mara works 7 h without a break, then starts 9 h later; Sunday too.
    for (date, from, to) in [("2026-11-02", "08:00", "15:00"), ("2026-11-03", "00:00", "04:00"), ("2026-11-08", "10:00", "11:00")] {
        let (s, e) = w.send(MARA, Method::POST, "/api/v1/entries", json!({"date": date, "start_time": from, "end_time": to})).await;
        assert_eq!(s, 200, "{e}");
    }
    let ws = w.json(MARA, "/api/v1/worktime/3/2026-11").await;
    assert_eq!(
        (ws["worked_minutes"].as_i64(), ws["warning_days"].as_i64(), ws["days"].as_array().map(Vec::len)),
        (Some(720), Some(3), Some(30))
    );
    assert_eq!(ws["days"][1]["warnings"], json!(["wt-over-6h-straight", "wt-break-30"]));
    assert_eq!((ws["days"][2]["rest_minutes"].as_i64(), &ws["days"][2]["warnings"]), (Some(540), &json!(["wt-rest-11h"])));
    assert_eq!(ws["days"][7]["warnings"], json!(["wt-sunday"]));

    // Approvers and pay readers see it; other members and other apps don't.
    assert_eq!(w.get(LEAD, "/api/v1/worktime/3/2026-11").await.0, 200);
    assert_eq!(w.get(PAYROLL, "/api/v1/worktime/3/2026-11").await.0, 200);
    assert_eq!(w.get(OLE, "/api/v1/worktime/3/2026-11").await.0, 404);
    assert_eq!(w.get(OLE, "/worktime?user=3").await.0, 404);
    assert_eq!(w.get(MARA, "/api/v1/worktime/3/2026-13").await.0, 400);

    // The page and the CSV.
    let (s, page) = w.get(MARA, "/worktime?month=2026-11").await;
    assert_eq!(s, 200);
    assert!(page.contains("over 6 h without a break") && page.contains("rest under 11 h") && !page.contains("name=\"user\""), "{page}");
    let (_, page) = w.get(LEAD, "/worktime?month=2026-11&user=3").await;
    assert!(page.contains("name=\"user\"") && page.contains("Sunday work"));
    let (s, csv) = w.get(PAYROLL, "/api/v1/worktime/3/2026-11/csv").await;
    assert_eq!(s, 200);
    assert!(csv.contains("2026-11-03,00:00,04:00,0:00,4.00,9:00,rest under 11 h"), "{csv}");
}

/// The suite's dates (ADR 94): that someone is away is for every
/// colleague, why they are is not.
#[tokio::test]
async fn colleagues_learn_who_is_away_and_never_why() {
    const STACK: &str = "test-stack-secret-0123456789-0123456789";
    let w = World::start_with("dates", Some(STACK)).await;
    for absence in [
        json!({"user_id": 3, "from": "2026-11-05", "to": "2026-11-06", "kind": "sick", "note": "Grippe"}),
        json!({"user_id": 3, "from": "2026-11-09", "kind": "vacation", "half_day": true, "note": "Umzug"}),
        json!({"user_id": 5, "from": "2026-11-05", "kind": "overtime_off"}),
    ] {
        assert_eq!(w.send(ADMIN, Method::POST, "/api/v1/absences", absence).await.0, 200);
    }
    let november = "/api/v1/dates?from=2026-11-01&to=2026-11-30&lang=de";
    let away = |date: &str| json!({"kind": "absence", "date": date, "title": "u3@example.com"});
    let mut half = away("2026-11-09");
    half["half_day"] = json!(true);
    // The very same for everyone, with nothing else in it. Who has no
    // account any more isn't away.
    for token in [OLE, MARA, LEAD, PAYROLL, ADMIN] {
        assert_eq!(w.json(token, november).await["dates"], json!([away("2026-11-05"), away("2026-11-06"), half]), "{token:.1}");
        let (_, text) = w.get(token, november).await;
        assert!(!["sick", "vacation", "overtime", "Grippe", "Umzug", "note"].iter().any(|t| text.contains(t)), "{text}");
    }
    assert_eq!(w.get(GUEST, november).await.0, 403);
    assert_eq!(w.json(STACK, november).await["dates"], json!([]), "absences are for people, not for other apps");

    // Holidays in the person's own state from the day it holds, in the
    // language asked for.
    let model = json!({"user_id": 5, "valid_from": "2026-06-01", "kind": "fixed", "monthly_salary_cents": 300000,
        "weekly_minutes": 2400, "state": "BY"});
    let (s, v) = w.send(ADMIN, Method::POST, "/api/v1/pay-models", model).await;
    assert_eq!(s, 200, "{v}");
    let titles = |v: Value| v["dates"].as_array().unwrap().iter().map(|d| d["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let all_saints = "/api/v1/dates?from=2026-11-01&to=2026-11-01";
    assert_eq!(titles(w.json(OLE, &format!("{all_saints}&lang=de")).await), ["Allerheiligen"]);
    assert_eq!(titles(w.json(OLE, &format!("{all_saints}&lang=en")).await), ["All Saints' Day"]);
    assert_eq!(titles(w.json(MARA, all_saints).await), [""; 0]);
    let epiphany = "/api/v1/dates?from=2026-01-06&to=2026-01-06";
    assert_eq!(titles(w.json(OLE, epiphany).await), [""; 0], "before the model");

    // For booking pages: only the days, and only for the suite's apps.
    let off = |user: i64| format!("/api/v1/days-off/{user}?from=2026-11-01&to=2026-11-09");
    assert_eq!(w.json(STACK, &off(3)).await, json!({"days": ["2026-11-05", "2026-11-06", "2026-11-09"]}));
    assert_eq!(w.json(STACK, &off(5)).await["days"][0], "2026-11-01", "a holiday in their state");
    for token in [ADMIN, OLE, GUEST] {
        assert_eq!(w.get(token, &off(3)).await.0, 403);
    }
}
