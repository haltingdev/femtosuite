//! The shift roster end to end (ADR 99): planning, publishing, who sees
//! what, and the mails. tiny-auth is faked by a local server.

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use axum::http::{HeaderMap, StatusCode};
use reqwest::Method;
use serde_json::{json, Value};

const SECRET: &str = "stack-secret-of-the-test";
/// In a week far enough away that it isn't over.
const WEEK: &str = "2098-W10";

/// `a` admin, `b` planner, `c` Mara, `d` Ole, `e` a guest: tokens are hex.
async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
    let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
    let (id, name, role, caps) = match token.chars().next() {
        Some('a') => (1, "Ada", "admin", vec![]),
        Some('b') => (2, "Pia", "member", vec!["time.roster.manage"]),
        Some('c') => (3, "Mara", "member", vec![]),
        Some('d') => (5, "Ole", "member", vec![]),
        Some('e') => (4, "Gast", "guest", vec![]),
        _ => return Err(StatusCode::UNAUTHORIZED),
    };
    Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": name, "role": role,
        "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps, "time_zone": "Europe/Berlin"},
        "expires_at": "2099-01-01T00:00:00Z"})))
}

struct World {
    base: String,
    http: reqwest::Client,
    state: tiny_time::AppState,
    mails: Arc<Mutex<Vec<Value>>>,
    /// What tiny-auth answers to a mail.
    answer: Arc<AtomicU16>,
}

impl World {
    async fn start(name: &str) -> World {
        use axum::routing::{get, post};
        let (mails, answer) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicU16::new(200)));
        let users = || async {
            let user = |id: i64, name: &str| json!({"id": id, "email": format!("u{id}@example.com"), "name": name, "guest": id == 4});
            axum::Json(json!([user(1, "Ada"), user(2, "Pia"), user(3, "Mara"), user(4, "Gast"), user(5, "Ole")]))
        };
        let (kept, status) = (mails.clone(), answer.clone());
        let notice = move |headers: HeaderMap, axum::Json(n): axum::Json<Value>| async move {
            assert_eq!(headers["authorization"], format!("Bearer {SECRET}"));
            let status = status.load(Ordering::SeqCst);
            if status == 200 {
                kept.lock().unwrap().push(n);
            }
            (StatusCode::from_u16(status).unwrap(), axum::Json(json!({"sent": 1})))
        };
        let auth = axum::Router::new()
            .route("/api/v1/session", get(session))
            .route("/api/v1/users", get(users))
            .route("/api/v1/user-notice", post(notice));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, auth).await });

        let db = std::env::temp_dir().join(format!("tiny-time-roster-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_time::migrator()).await.unwrap();
        let auth = tiny_auth_client::AuthClient::new(&url, &url).with_stack_secret(SECRET);
        let state = tiny_time::AppState { auth: auth.clone(), ..tiny_time::AppState::new(pool, "http://127.0.0.1:1") };
        let (addr, _h) = tiny_time::spawn_ephemeral_with_auth(state.clone(), auth).await.unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        World { base: format!("http://{addr}"), http, state, mails, answer }
    }

    async fn get(&self, who: &str, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).bearer_auth(who.repeat(64)).header("accept-language", "en");
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn send(&self, who: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.request(method, format!("{}/api/v1/roster{path}", self.base)).bearer_auth(who.repeat(64));
        let r = r.json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    async fn week(&self, who: &str, query: &str) -> Value {
        let (status, body) = self.send(who, Method::GET, &format!("/weeks/{WEEK}{query}"), Value::Null).await;
        assert_eq!(status, 200, "{body}");
        body
    }

    /// The page after a form, or where it leads.
    async fn form(&self, who: &str, path: &str, form: &[(&str, &str)]) -> (u16, String) {
        let r = self.http.post(format!("{}{path}", self.base)).bearer_auth(who.repeat(64)).header("accept-language", "en").form(form);
        let r = r.send().await.unwrap();
        let to = r.headers().get("location").map(|l| l.to_str().unwrap().to_string());
        (r.status().as_u16(), to.unwrap_or(r.text().await.unwrap()))
    }

    /// What an assistant gets for a tool call.
    async fn mcp(&self, who: &str, call: Value) -> String {
        let post = |body: Value, session: Option<String>| {
            let req = self.http.post(format!("{}/mcp", self.base)).bearer_auth(who.repeat(64));
            let req = req.header("accept", "application/json, text/event-stream").json(&body);
            let req = if let Some(s) = session { req.header("mcp-session-id", s) } else { req };
            async move { req.send().await.unwrap() }
        };
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "roster-test", "version": "1"}}});
        let init = post(hello, None).await;
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        init.text().await.unwrap();
        post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await;
        post(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": call}), session).await.text().await.unwrap()
    }

    async fn plan(&self, user: Option<i64>, day: usize, start: &str, end: &str) -> i64 {
        let input = json!({"user_id": user, "date": date(day), "start_time": start, "end_time": end});
        let (status, shift) = self.send("b", Method::POST, "/shifts", input).await;
        assert_eq!(status, 201, "{shift}");
        shift["id"].as_i64().unwrap()
    }

    /// Publishes the draft as it is and sends the mails.
    async fn publish(&self) {
        let revision = self.week("b", "?draft=true").await["revision"].clone();
        let (status, body) = self.send("b", Method::POST, &format!("/weeks/{WEEK}/publish"), json!({"revision": revision})).await;
        assert_eq!(status, 200, "{body}");
        tiny_time::roster::send_notices(&self.state).await.unwrap();
    }

    /// Lets people take and swap shifts, and publishes the draft.
    async fn swapping(&self) {
        let settings = [("part", "roster"), ("roster_swaps", "on")];
        assert_eq!(self.form("a", "/settings", &settings).await.0, 303);
        self.publish().await;
        self.mailed();
    }

    /// Asks for a shift and says which request it became.
    async fn ask(&self, who: &str, shift: i64, in_return: Option<i64>) -> i64 {
        let input = json!({"shift_id": shift, "return_shift_id": in_return});
        let (status, seen) = self.send(who, Method::POST, "/swaps/requests", input).await;
        assert_eq!(status, 200, "{seen}");
        let id = seen["requests"].as_array().unwrap().iter().filter(|r| r["shift"]["id"] == shift).map(|r| r["id"].as_i64().unwrap()).max();
        tiny_time::roster::swaps::send_messages(&self.state).await.unwrap();
        id.unwrap()
    }

    /// Something done to a request or an offer: the code if it is refused.
    async fn act(&self, who: &str, method: Method, path: &str) -> String {
        let (status, body) = self.send(who, method, &format!("/swaps/{path}"), Value::Null).await;
        for sent in [tiny_time::roster::send_notices(&self.state).await, tiny_time::roster::swaps::send_messages(&self.state).await] {
            sent.unwrap();
        }
        if status == 200 {
            "ok".into()
        } else {
            body["code"].as_str().map(String::from).unwrap_or(status.to_string())
        }
    }

    /// Whose each published shift is.
    async fn holders(&self) -> Vec<(i64, Option<i64>)> {
        let week = self.week("b", "").await;
        let mut all: Vec<_> =
            week["shifts"].as_array().unwrap().iter().map(|s| (s["id"].as_i64().unwrap(), s["user_id"].as_i64())).collect();
        all.sort();
        all
    }

    /// Who got a mail since the last time, with its English text.
    fn mailed(&self) -> Vec<(i64, String)> {
        let text = |m: &Value| {
            let texts = m["texts"].as_array().unwrap();
            assert_eq!((texts.len(), m["members_only"].as_bool()), (2, Some(true)));
            let en = texts.iter().find(|t| t["locale"] == "en").unwrap();
            format!("{}\n{}", en["subject"].as_str().unwrap(), en["body"].as_str().unwrap())
        };
        let mut all: Vec<_> = self.mails.lock().unwrap().drain(..).map(|m| (m["user_id"].as_i64().unwrap(), text(&m))).collect();
        all.sort();
        all
    }
}

/// Monday is 0.
fn date(day: usize) -> String {
    tiny_time::clock::days(tiny_time::clock::week_bounds(WEEK).unwrap().0)[day].to_string()
}

fn users(week: &Value) -> Vec<Option<i64>> {
    week["shifts"].as_array().unwrap().iter().map(|s| s["user_id"].as_i64()).collect()
}

#[tokio::test]
async fn people_see_their_own_published_shifts_unless_the_settings_say_more() {
    let w = World::start("sight").await;
    w.plan(Some(3), 0, "08:00", "16:00").await;
    w.plan(Some(5), 0, "22:00", "06:00").await;
    w.plan(None, 1, "09:00", "12:00").await;

    let (_, page) = w.get("b", "/roster?week=2098-W20").await;
    assert!(page.contains("Nothing is planned") && page.contains("/roster/shifts/new"), "{page}");

    // A draft is for planners, and nothing is published yet.
    assert_eq!(w.send("c", Method::GET, &format!("/weeks/{WEEK}?draft=true"), Value::Null).await.0, 403);
    assert_eq!((users(&w.week("c", "").await), users(&w.week("a", "?draft=true").await).len()), (vec![], 3));
    let (_, page) = w.get("c", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("published yet") && !page.contains("08:00") && !page.contains("/roster/shifts/"), "{page}");

    w.publish().await;
    let own = w.week("c", "").await;
    assert_eq!((users(&own), own["everyone"].as_bool(), &own["changed"]), (vec![Some(3)], Some(false), &Value::Null));
    let (_, page) = w.get("c", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("08:00–16:00") && !page.contains("22:00") && !page.contains("Ole") && !page.contains("09:00"), "{page}");
    assert!(!page.contains("/roster/shifts/") && !page.contains("/roster/publish"), "nothing to edit: {page}");
    assert_eq!(users(&w.week("b", "").await), [Some(3), Some(5), None], "planners see all of it");

    let (_, page) = w.get("a", &format!("/roster?week={WEEK}&view=published")).await;
    assert!(page.contains("Ole"), "{page}");
    sqlx::query("DELETE FROM published_shifts WHERE user_id = 3").execute(&w.state.pool).await.unwrap();
    let (_, page) = w.get("c", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("You have no shift in this week") && !page.contains("roster-days"), "{page}");
    sqlx::query("INSERT INTO published_shifts SELECT * FROM shifts WHERE user_id = 3").execute(&w.state.pool).await.unwrap();

    // Everyone sees everything once that is set, and still can't edit.
    let settings = [("part", "roster"), ("roster_for_everyone", "on")];
    assert_eq!(w.form("c", "/settings", &settings).await.0, 403);
    assert_eq!(w.form("a", "/settings", &settings).await.0, 303);
    assert_eq!(users(&w.week("c", "").await), [Some(3), Some(5), None]);
    let (_, page) = w.get("c", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("22:00–06:00 (next day)") && page.contains("Ole") && page.contains("09:00–12:00"), "{page}");
    assert!(!page.contains("/roster/shifts/"), "{page}");
    // The other settings keep out of it.
    assert_eq!(w.form("a", "/settings", &[("part", "weeks"), ("rounding_minutes", "15")]).await.0, 303);
    let (_, page) = w.get("a", "/settings").await;
    assert!(page.contains("name=\"roster_for_everyone\" checked") && page.contains("value=\"15\" selected"), "{page}");

    // Guests never (pages send them back to tiny-auth), and another person's absence only without its reason.
    assert_eq!((w.get("e", "/roster").await.0, w.send("e", Method::GET, &format!("/weeks/{WEEK}"), Value::Null).await.0), (303, 403));
    let sick = "INSERT INTO absences (user_id, date, kind, half_day, note) VALUES (5, ?, 'sick', 0, 'flu')";
    sqlx::query(sick).bind(date(3)).execute(&w.state.pool).await.unwrap();
    let (_, page) = w.get("c", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("Ole: away") && !page.contains("flu") && !page.to_lowercase().contains("sick"), "{page}");
    assert_eq!(w.form("a", "/settings", &[("part", "roster")]).await.0, 303);
    let (_, page) = w.get("c", &format!("/roster?week={WEEK}")).await;
    assert!(!page.contains("Ole") && !page.contains("away"), "{page}");
}

#[tokio::test]
async fn only_those_whose_shifts_changed_get_a_mail() {
    let w = World::start("mails").await;
    let mara = w.plan(Some(3), 0, "08:00", "16:00").await;
    w.plan(Some(5), 1, "22:00", "06:00").await;
    w.plan(Some(2), 2, "10:00", "12:00").await;
    w.plan(None, 3, "10:00", "12:00").await;
    w.publish().await;
    let mails = w.mailed();
    assert_eq!(mails.iter().map(|m| m.0).collect::<Vec<_>>(), [3, 5], "not the planner who published it");
    assert!(mails[0].1.contains("08:00–16:00") && !mails[0].1.contains("22:00"), "{}", mails[0].1);
    assert!(mails[0].1.contains(&format!("/roster?week={WEEK}")) && !mails[0].1.contains("have changed"), "{}", mails[0].1);
    assert!(mails[1].1.contains("22:00–06:00 (next day)"), "{}", mails[1].1);

    // Published as it was: refused, and no mail.
    let revision = w.week("b", "?draft=true").await["revision"].clone();
    let path = format!("/weeks/{WEEK}/publish");
    assert_eq!(w.send("b", Method::POST, &path, json!({"revision": revision})).await.1["code"], "roster-nothing-to-publish");
    // Planned again the same way: nothing has changed.
    assert_eq!(w.send("b", Method::DELETE, &format!("/shifts/{mara}"), Value::Null).await.0, 204);
    assert_eq!(w.week("b", "?draft=true").await["changed"], true);
    assert_eq!(users(&w.week("c", "").await), [Some(3)], "published until it is published again");
    let mara = w.plan(Some(3), 0, "8:00", "16:00").await;
    assert_eq!(w.week("b", "?draft=true").await["changed"], false);

    // Given to Ole: both hear of it, Mara that there is nothing left.
    let shift = json!({"user_id": 5, "date": date(0), "start_time": "08:00", "end_time": "16:00", "break_minutes": 30});
    assert_eq!(w.send("b", Method::PUT, &format!("/shifts/{mara}"), shift).await.0, 200);
    let (_, page) = w.get("b", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("is-gone") && page.contains("is-new") && page.contains("2 people get an email"), "{page}");
    // tiny-auth can't send right now.
    w.answer.store(503, Ordering::SeqCst);
    w.publish().await;
    let waiting = "SELECT COUNT(*) FROM roster_notices WHERE tries = 1";
    assert_eq!(sqlx::query_scalar::<_, i64>(waiting).fetch_one(&w.state.pool).await.unwrap(), 2);
    w.answer.store(200, Ordering::SeqCst);
    tiny_time::roster::send_notices(&w.state).await.unwrap();
    assert!(w.mailed().is_empty(), "not at once again");
    sqlx::query("UPDATE roster_notices SET next_at = '2026-01-01T00:00:00Z'").execute(&w.state.pool).await.unwrap();
    tiny_time::roster::send_notices(&w.state).await.unwrap();
    let mails = w.mailed();
    assert_eq!(mails.iter().map(|m| m.0).collect::<Vec<_>>(), [3, 5]);
    assert!(mails[0].1.contains("have changed") && mails[0].1.contains("no shift in this week"), "{}", mails[0].1);
    assert!(mails[1].1.contains("30 min break") && mails[1].1.contains("22:00"), "{}", mails[1].1);
    tiny_time::roster::send_notices(&w.state).await.unwrap();
    assert!(w.mailed().is_empty(), "once each");

    // An account that is gone isn't tried again.
    w.plan(Some(3), 4, "08:00", "16:00").await;
    w.answer.store(404, Ordering::SeqCst);
    w.publish().await;
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM roster_notices").fetch_one(&w.state.pool).await.unwrap(), 0);
}

#[tokio::test]
async fn nobody_publishes_what_they_have_not_seen() {
    let w = World::start("revision").await;
    w.plan(Some(3), 0, "08:00", "16:00").await;
    let seen = w.week("b", "?draft=true").await["revision"].to_string();
    w.plan(Some(5), 0, "08:00", "16:00").await;
    let (status, page) = w.form("b", "/roster/publish", &[("week", WEEK), ("revision", &seen)]).await;
    assert!(status == 409 && page.contains("changed after you opened"), "{page}");
    assert_eq!(users(&w.week("b", "").await), []);
    let revision = page.split("name=\"revision\" value=\"").nth(1).unwrap().split('"').next().unwrap();
    assert_eq!(w.form("c", "/roster/publish", &[("week", WEEK), ("revision", revision)]).await.0, 403);
    assert_eq!(w.form("b", "/roster/publish", &[("week", WEEK), ("revision", revision)]).await, (303, format!("/roster?week={WEEK}")));
    assert_eq!(users(&w.week("b", "").await).len(), 2);

    // A shift that moves to another week changes both.
    let id = w.week("b", "?draft=true").await["shifts"][0]["id"].clone();
    let moved = json!({"user_id": 3, "date": "2098-03-20", "start_time": "08:00", "end_time": "16:00"});
    assert_eq!(w.send("b", Method::PUT, &format!("/shifts/{id}"), moved).await.0, 200);
    let next = tiny_time::clock::week_of("2098-03-20".parse().unwrap());
    let (_, other) = w.send("b", Method::GET, &format!("/weeks/{next}?draft=true"), Value::Null).await;
    assert_eq!((other["changed"].as_bool(), other["revision"].as_i64(), users(&other)), (Some(true), Some(1), vec![Some(3)]));
    assert_eq!(w.week("b", "?draft=true").await["changed"], true);

    // Only the usual way to write a week: another would have no revision.
    assert_eq!(w.send("b", Method::POST, "/weeks/2098-W9/publish", json!({"revision": 0})).await.0, 404);
}

#[tokio::test]
async fn shifts_and_positions_are_kept_by_planners() {
    let w = World::start("forms").await;
    let monday = date(0);
    // One form, three days.
    let form = [
        ("user", "3"),
        ("date", monday.as_str()),
        ("start_time", "09:00"),
        ("end_time", "17:30"),
        ("break_minutes", "30"),
        ("position", ""),
        ("note", "Keys"),
        ("repeat", "1"),
        ("repeat", "3"),
        ("repeat", "5"),
    ];
    assert_eq!(w.form("c", "/roster/shifts/new", &form).await.0, 403);
    assert_eq!(w.form("b", "/roster/shifts/new", &form).await, (303, format!("/roster?week={WEEK}")));
    let week = w.week("b", "?draft=true").await;
    let days: Vec<&str> = week["shifts"].as_array().unwrap().iter().map(|s| s["date"].as_str().unwrap()).collect();
    assert_eq!(days, [date(0), date(2), date(4)]);
    let (_, page) = w.get("b", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("24:00") && page.contains("30 min break · Keys"), "three times eight hours: {page}");

    // What is wrong comes back with what was typed.
    for (user, end, message) in [("3", "09:00", "Start and end"), ("4", "17:00", "is a guest"), ("77", "17:00", "no account")] {
        let form = [("user", user), ("date", monday.as_str()), ("start_time", "09:00"), ("end_time", end), ("note", "Typed")];
        let (status, page) = w.form("b", "/roster/shifts/new", &form).await;
        assert!(status == 422 && page.contains(message) && page.contains("value=\"Typed\""), "{user}: {page}");
    }
    assert_eq!(w.week("b", "?draft=true").await["shifts"].as_array().unwrap().len(), 3);

    // Positions: one that is used keeps its name on the shift.
    assert_eq!(w.get("c", "/roster/positions").await.0, 403);
    assert_eq!(w.form("b", "/roster/positions", &[("name", " Bar ")]).await.0, 303);
    let (status, page) = w.form("b", "/roster/positions", &[("name", "bar")]).await;
    assert!(status == 422 && page.contains("already a position"), "{page}");
    let bar = w.send("b", Method::GET, "/positions", Value::Null).await.1[0]["id"].clone();
    let id = week["shifts"][0]["id"].to_string();
    assert_eq!(w.form("b", "/roster/positions", &[("name", "Kitchen")]).await.0, 303);
    let (status, page) = w.form("b", &format!("/roster/positions/{bar}"), &[("name", "kitchen")]).await;
    assert!(status == 422 && page.contains("value=\"kitchen\"") && page.contains("value=\"Kitchen\""), "{page}");
    let kitchen = w.send("b", Method::GET, "/positions", Value::Null).await.1[1]["id"].clone();
    assert_eq!(w.send("b", Method::DELETE, &format!("/positions/{kitchen}"), Value::Null).await.0, 204);
    let with =
        |position: &Value| json!({"user_id": 3, "date": date(0), "start_time": "09:00", "end_time": "17:30", "position_id": position});
    assert_eq!(w.send("b", Method::PUT, &format!("/shifts/{id}"), with(&bar)).await.0, 200);
    assert_eq!(w.form("b", &format!("/roster/positions/{bar}/delete"), &[]).await.0, 303);
    assert_eq!(w.week("b", "?draft=true").await["shifts"][0]["position_name"], "Bar");
    assert!(w.get("b", &format!("/roster/shifts/{id}/edit")).await.1.contains(">Bar</option>"));
    assert_eq!(w.send("b", Method::PUT, &format!("/shifts/{id}"), with(&bar)).await.0, 200, "it may keep it");
    assert!(!w.get("b", "/roster/shifts/new").await.1.contains(">Bar</option>"));
    let new = with(&bar);
    assert_eq!(w.send("b", Method::POST, "/shifts", new).await.1["code"], "shift-position-unknown");
    // Added again, it is the same one.
    assert_eq!(w.send("b", Method::POST, "/positions", json!({"name": "Bar"})).await.1["id"], bar);

    assert_eq!(w.form("b", &format!("/roster/shifts/{id}/delete"), &[]).await, (303, format!("/roster?week={WEEK}")));
    assert_eq!(w.form("b", &format!("/roster/positions/{bar}/delete"), &[]).await.0, 303);
    assert_eq!(w.send("b", Method::GET, "/positions", Value::Null).await.1, json!([]), "unused ones are gone for good");
}

/// `2098-W10` is filled from the usual week and from the week before it.
#[tokio::test]
async fn a_week_is_filled_and_what_is_left_out_is_named() {
    let w = World::start("fill").await;
    assert_eq!(w.get("c", "/roster/usual").await.0, 403);
    assert_eq!(w.send("c", Method::GET, "/usual", Value::Null).await.0, 403);
    let (_, page) = w.get("b", &format!("/roster/fill?week={WEEK}")).await;
    assert!(page.contains("There is nothing yet") && !page.contains("name=\"from\""), "{page}");

    // Monday, Tuesday and Thursday for Mara, one form. The dates stand for weekdays.
    let form = [("user", "3"), ("date", "2024-01-01"), ("start_time", "8:00"), ("end_time", "16:30"), ("break_minutes", "30")];
    let form: Vec<_> = form.into_iter().chain([("repeat", "2"), ("repeat", "4")]).collect();
    assert_eq!(w.form("b", "/roster/usual/new", &form).await, (303, "/roster/usual".into()));
    let usual = |user: Option<i64>, weekday: i64, start: &str, end: &str| json!({"user_id": user, "weekday": weekday, "start_time": start, "end_time": end});
    for shift in [usual(Some(5), 1, "20:00", "02:00"), usual(None, 6, "10:00", "14:00"), usual(Some(5), 7, "10:00", "12:00")] {
        assert_eq!(w.send("b", Method::POST, "/usual", shift).await.0, 201);
    }
    assert_eq!(w.send("b", Method::POST, "/usual", usual(Some(4), 1, "10:00", "12:00")).await.1["code"], "shift-person-unknown");
    assert_eq!(w.send("b", Method::POST, "/usual", usual(Some(5), 8, "10:00", "12:00")).await.0, 400);
    let (_, page) = w.get("b", "/roster/usual").await;
    assert!(page.contains("20:00–02:00 (next day)") && page.contains("30 min break") && !page.contains("2024</span>"), "{page}");
    assert!(page.contains("24:00"), "three times eight hours: {page}");
    let id = w.send("b", Method::GET, "/usual", Value::Null).await.1[0]["id"].clone();
    let (_, page) = w.get("b", &format!("/roster/usual/{id}/edit")).await;
    assert!(page.contains("value=\"2024-01-01\" selected>Mon") && page.contains("href=\"/roster/usual\""), "{page}");

    // Mara is away on Thursday and has something else on Tuesday.
    let away = "INSERT INTO absences (user_id, date, kind, half_day, note) VALUES (3, ?, 'sick', 0, 'flu')";
    sqlx::query(away).bind(date(3)).execute(&w.state.pool).await.unwrap();
    w.plan(Some(3), 1, "12:00", "14:00").await;
    let (_, page) = w.get("b", &format!("/roster/fill?week={WEEK}")).await;
    assert!(page.contains("value=\"usual\"") && page.contains("not planned but listed"), "{page}");
    assert_eq!(w.form("c", "/roster/fill", &[("week", WEEK), ("from", "usual")]).await.0, 403);
    let to = format!("/roster?week={WEEK}&filled=usual&added=4");
    assert_eq!(w.form("b", "/roster/fill", &[("week", WEEK), ("from", "usual")]).await, (303, to.clone()));
    let week = w.week("b", "?draft=true").await;
    let on = |week: &Value| -> Vec<(Option<i64>, String)> {
        week["shifts"].as_array().unwrap().iter().map(|s| (s["user_id"].as_i64(), s["start_time"].as_str().unwrap().into())).collect()
    };
    let expected = [(Some(3), "08:00"), (Some(5), "20:00"), (Some(3), "12:00"), (None, "10:00"), (Some(5), "10:00")];
    assert_eq!(on(&week), expected.map(|(u, t)| (u, t.to_string())));
    let (_, page) = w.get("b", &to).await;
    assert!(page.contains("4 shifts have been added") && page.contains("08:00–16:30 (away)") && !page.contains("flu"), "{page}");
    // Once more: nothing new. An unknown source is no page.
    let (_, again) = w.send("b", Method::POST, &format!("/weeks/{WEEK}/fill"), json!({})).await;
    assert_eq!(
        (again["added"].as_i64(), again["left_out"][0]["reason"].as_str(), again["left_out"].as_array().unwrap().len()),
        (Some(0), Some("away"), 1)
    );
    assert_eq!(w.form("b", "/roster/fill", &[("week", WEEK), ("from", "2098-W99")]).await.0, 404);
    // Given a shift anyway, Mara is no longer on the list, but there is a warning.
    w.plan(Some(3), 3, "10:00", "12:00").await;
    let (_, page) = w.get("b", &to).await;
    assert!(!page.contains("(away)") && page.contains("shift despite absence"), "{page}");

    // The week after it, as a copy.
    let next = tiny_time::clock::shift_week(WEEK, 1).unwrap();
    assert!(w.get("b", &format!("/roster/fill?week={next}")).await.1.contains(&format!("value=\"{WEEK}\"")));
    let (_, done) = w.send("b", Method::POST, &format!("/weeks/{next}/fill"), json!({"from": WEEK})).await;
    assert_eq!((done["added"].as_i64(), done["left_out"].as_array().unwrap().len()), (Some(6), 0));
    assert_eq!(on(&w.send("b", Method::GET, &format!("/weeks/{next}?draft=true"), Value::Null).await.1).len(), 6);

    // A position that only the usual week has keeps its name.
    let bar = w.send("b", Method::POST, "/positions", json!({"name": "Bar"})).await.1["id"].clone();
    let mut shift = usual(Some(5), 2, "10:00", "12:00");
    shift["position_id"] = bar.clone();
    assert_eq!(w.send("b", Method::PUT, &format!("/usual/{id}"), shift).await.0, 200);
    assert_eq!(w.send("b", Method::DELETE, &format!("/positions/{bar}"), Value::Null).await.0, 204);
    assert!(w.get("b", "/roster/usual").await.1.contains(">Bar</span>"));
    assert_eq!(w.form("b", &format!("/roster/usual/{id}/delete"), &[]).await, (303, "/roster/usual".into()));
    assert_eq!(w.send("b", Method::GET, "/usual", Value::Null).await.1.as_array().unwrap().len(), 5);
}

#[tokio::test]
async fn planners_are_warned_and_see_contracted_hours_without_pay() {
    let w = World::start("warnings").await;
    sqlx::query(
        "INSERT INTO pay_models (user_id, valid_from, kind, currency, monthly_salary_cents, weekly_minutes, working_days, state)
         VALUES (3, '2026-01-01', 'fixed', 'EUR', 432100, 2400, '12345', 'BY')",
    )
    .execute(&w.state.pool)
    .await
    .unwrap();
    w.plan(Some(3), 0, "08:00", "19:00").await;
    w.plan(Some(3), 1, "05:00", "09:00").await;
    w.plan(Some(5), 6, "10:00", "12:00").await;
    let week = w.week("b", "?draft=true").await;
    let codes: Vec<String> =
        week["warnings"].as_array().unwrap().iter().map(|x| format!("{} {}", x["user_id"], x["code"].as_str().unwrap())).collect();
    assert_eq!(codes, ["3 wt-over-10h", "3 wt-break-45", "3 wt-rest-11h", "5 wt-sunday"]);
    let hours = json!([
        {"user_id": 3, "user_name": "Mara", "planned_minutes": 900, "contracted_minutes": 2400},
        {"user_id": 5, "user_name": "Ole", "planned_minutes": 120, "contracted_minutes": null},
    ]);
    assert_eq!(week["hours"], hours);
    let (_, page) = w.get("b", &format!("/roster?week={WEEK}")).await;
    for text in
        ["There are 4 things to check", "more than 10 h", "class=\"roster-warn\">rest", "of 40:00", "-25:00", "collective agreements"]
    {
        assert!(page.contains(text), "{text}: {page}");
    }
    assert!(!page.contains("4,321") && !page.contains("4321"), "no pay");

    // They don't keep the week from being published, and only planners see them.
    w.publish().await;
    let settings = [("part", "roster"), ("roster_for_everyone", "on")];
    assert_eq!(w.form("a", "/settings", &settings).await.0, 303);
    let own = w.week("c", "").await;
    assert!(own.get("warnings").is_none() && own.get("hours").is_none(), "{own}");
    let (_, page) = w.get("c", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("Ole") && !page.contains("roster-warn") && !page.contains("40:00"), "{page}");
}

#[tokio::test]
async fn shifts_reach_the_calendar_the_assistant_and_a_file() {
    let w = World::start("suite").await;
    let bar = w.send("b", Method::POST, "/positions", json!({"name": "=Bar"})).await.1["id"].clone();
    let shift = json!({"user_id": 3, "date": date(0), "start_time": "22:00", "end_time": "06:00", "break_minutes": 30, "position_id": bar});
    assert_eq!(w.send("b", Method::POST, "/shifts", shift).await.0, 201);
    w.plan(Some(2), 1, "09:00", "12:00").await;
    let query = format!("/api/v1/dates?from={}&to={}&lang=en", date(0), date(6));
    let shifts = |body: String| {
        let all: Value = serde_json::from_str(&body).unwrap();
        all["dates"].as_array().unwrap().iter().filter(|d| d["kind"] == "shift").cloned().collect::<Vec<_>>()
    };
    let my = json!({"name": "my_shifts", "arguments": {"from": date(0), "to": date(6)}});
    assert!(shifts(w.get("c", &query).await.1).is_empty(), "a draft is nobody's");
    assert!(!w.mcp("c", my.clone()).await.contains("22:00"));

    w.publish().await;
    let path = format!("/roster?week={WEEK}");
    assert_eq!(
        shifts(w.get("c", &query).await.1),
        [json!({"kind": "shift", "date": date(0), "title": "22:00–06:00 (next day) · =Bar", "path": path})]
    );
    assert_eq!(shifts(w.get("b", &query).await.1)[0]["path"], format!("{path}&view=published"));
    assert!(shifts(w.get("d", &query).await.1).is_empty(), "only one's own");
    let mine = w.mcp("c", my.clone()).await;
    assert!(mine.contains("22:00") && mine.contains("=Bar") && !mine.contains("09:00"), "{mine}");
    assert!(w.mcp("c", json!({"name": "my_shifts", "arguments": {"from": "soon"}})).await.contains("must be dates"));

    let csv = format!("/api/v1/roster/weeks/{WEEK}/csv");
    let (status, file) = w.get("c", &csv).await;
    assert_eq!((status, file.lines().count()), (200, 2), "{file}");
    assert_eq!(file.lines().nth(1).unwrap(), format!("{},Mon,Mara,22:00,06:00,30,7.50,'=Bar,", date(0)));
    assert_eq!(w.get("c", &format!("{csv}?draft=true")).await.0, 403);
    assert_eq!(w.get("b", &csv).await.1.lines().count(), 3);
}

#[tokio::test]
async fn a_past_shift_becomes_hours_only_when_its_person_saves_it() {
    let w = World::start("hours").await;
    // Monday, 28 September 2026: over for good.
    let published =
        "INSERT INTO published_shifts (id, user_id, date, start_time, end_time, break_minutes, note) VALUES (?, ?, ?, ?, ?, ?, '')";
    for (id, user, day, start, end, pause) in
        [(1, 3, "2026-09-28", "08:00", "16:30", 30), (2, 3, "2026-09-29", "22:00", "06:00", 45), (3, 5, "2026-09-28", "07:00", "11:00", 0)]
    {
        sqlx::query(published).bind(id).bind(user).bind(day).bind(start).bind(end).bind(pause).execute(&w.state.pool).await.unwrap();
    }
    let week = "/week?week=2026-W40";
    let (_, page) = w.get("c", week).await;
    assert!(page.contains("Past shifts without hours") && page.contains("08:00–16:30") && !page.contains("07:00"), "{page}");
    assert!(
        page.contains("href=\"/entries/new?shift=1&#38;on=2026-09-28\"")
            || page.contains("href=\"/entries/new?shift=1&amp;on=2026-09-28\""),
        "{page}"
    );
    assert_eq!(w.get("c", "/entries/new?shift=3&on=2026-09-28").await.0, 404, "Ole's");
    let (_, form) = w.get("c", "/entries/new?shift=1&on=2026-09-28").await;
    assert!(form.contains("value=\"12:00\"") && form.contains("value=\"12:30\"") && !form.contains("name=\"duration\""), "{form}");
    let entries = "SELECT date, start_time, end_time, minutes FROM entries WHERE user_id = 3 ORDER BY date, start_time";
    let entries = || async { sqlx::query_as::<_, (String, String, String, i64)>(entries).fetch_all(&w.state.pool).await.unwrap() };
    assert!(entries().await.is_empty(), "looking books nothing");

    // Mara stayed longer. A break that makes no sense keeps what was typed.
    let typed = |from, to| {
        [
            ("from_shift", "on"),
            ("date", "2026-09-28"),
            ("start_time", "08:00"),
            ("end_time", "17:00"),
            ("break_start", from),
            ("break_end", to),
            ("work", ""),
        ]
    };
    let (status, page) = w.form("c", "/entries/new", &typed("18:00", "18:30")).await;
    assert!(status == 422 && page.contains("The break has to lie") && page.contains("value=\"18:00\""), "{page}");
    assert_eq!(w.form("c", "/entries/new", &typed("12:00", "12:30")).await, (303, "/week?week=2026-W40".into()));
    let row = |a: &str, b: &str, minutes| ("2026-09-28".to_string(), a.to_string(), b.to_string(), minutes);
    assert_eq!(entries().await, [row("08:00", "12:00", 240), row("12:30", "17:00", 270)]);
    let (_, page) = w.get("c", week).await;
    assert!(!page.contains("08:00–16:30") && page.contains("22:00–06:00"), "only the other one is left: {page}");
}

#[tokio::test]
async fn an_open_shift_goes_to_whom_a_planner_agrees_to() {
    let w = World::start("take").await;
    let open = w.plan(None, 0, "08:00", "16:00").await;
    let ole = w.plan(Some(5), 0, "18:00", "22:00").await;
    w.publish().await;
    w.mailed();
    // Off at first: nobody but the planner knows of the open shift.
    assert_eq!(w.send("c", Method::GET, "/swaps", Value::Null).await.0, 404);
    assert_eq!(w.get("c", "/roster/swaps").await.0, 404);
    assert!(!w.get("c", &format!("/roster?week={WEEK}")).await.1.contains("/roster/swaps"));
    let settings = [("part", "roster"), ("roster_swaps", "on")];
    assert_eq!(w.form("a", "/settings", &settings).await.0, 303);
    assert!(w.get("a", "/settings").await.1.contains("name=\"roster_swaps\" checked"));

    // Only open shifts; Ole's is his own affair.
    let seen = w.send("c", Method::GET, "/swaps", Value::Null).await.1;
    assert_eq!((seen["available"].as_array().unwrap().len(), &seen["available"][0]["id"]), (1, &json!(open)));
    assert!(!seen.to_string().contains("Ole"), "{seen}");
    let refused = |body: Value| w.send("c", Method::POST, "/swaps/requests", body);
    assert_eq!(refused(json!({"shift_id": ole})).await.1["code"], "swap-gone");
    assert_eq!(refused(json!({"shift_id": open, "return_shift_id": ole})).await.1["code"], "swap-open-no-return");
    assert_eq!(w.send("e", Method::GET, "/swaps", Value::Null).await.0, 403, "guests stay out");

    let mara = w.ask("c", open, None).await;
    let oles = w.ask("d", open, None).await;
    let mails = w.mailed();
    assert_eq!(mails.iter().map(|m| m.0).collect::<Vec<_>>(), [2, 2], "who published the week hears of it");
    assert!(
        mails[0].1.contains("Mara would like to take") && mails[0].1.contains("08:00–16:00") && mails[0].1.contains("/roster/swaps"),
        "{mails:?}"
    );
    assert_eq!(w.send("c", Method::GET, "/swaps", Value::Null).await.1["requests"].as_array().unwrap().len(), 1, "not Ole's");
    assert_eq!(w.act("c", Method::POST, &format!("requests/{mara}/approve")).await, "403");
    assert_eq!(w.act("c", Method::DELETE, &format!("requests/{oles}")).await, "swap-gone", "not hers to decline");
    assert_eq!(w.holders().await, [(open, None), (ole, Some(5))], "asking changes nothing");

    // The planner sees both, and that Ole would work too long.
    let (_, page) = w.get("b", &format!("/roster?week={WEEK}")).await;
    assert!(page.contains("2 requests about shifts"), "{page}");
    let (_, page) = w.get("b", "/roster/swaps").await;
    assert!(page.contains("Mara would like to take this open shift") && page.contains("Ole, Mon, "), "{page}");
    assert!(
        page.matches("more than 10 h").count() == 1 && page.contains("Mara, Mon, ") && page.matches("break under").count() == 1,
        "{page}"
    );

    // Another change of the draft stays a draft.
    let secret = w.plan(Some(5), 4, "10:00", "12:00").await;
    assert_eq!(w.form("b", &format!("/roster/swaps/requests/{mara}/approve"), &[]).await, (303, "/roster/swaps".into()));
    assert_eq!(w.holders().await, [(open, Some(3)), (ole, Some(5))]);
    let draft = w.week("b", "?draft=true").await;
    assert_eq!((draft["changed"].as_bool(), users(&draft)), (Some(true), vec![Some(3), Some(5), Some(5)]));
    assert!(!w.week("d", "").await.to_string().contains(&format!("\"id\":{secret},")));
    tiny_time::roster::send_notices(&w.state).await.unwrap();
    tiny_time::roster::swaps::send_messages(&w.state).await.unwrap();
    let mails = w.mailed();
    assert_eq!(mails.iter().map(|m| m.0).collect::<Vec<_>>(), [3, 5]);
    assert!(mails[0].1.contains("08:00–16:00") && mails[1].1.contains("no longer applies"), "{mails:?}");
    assert_eq!(w.act("b", Method::POST, &format!("requests/{oles}/approve")).await, "swap-gone");
}

#[tokio::test]
async fn a_swap_needs_both_and_a_planner() {
    let w = World::start("swap").await;
    let mara = w.plan(Some(3), 0, "08:00", "16:00").await;
    let ole = w.plan(Some(5), 2, "09:00", "12:00").await;
    w.swapping().await;
    // What isn't offered can't be asked for, and only one's own is offered.
    assert_eq!(w.send("d", Method::POST, "/swaps/offers", json!({"shift_id": mara})).await.1["code"], "swap-gone");
    assert_eq!(w.form("c", "/roster/swaps/offers", &[("shift_id", &mara.to_string())]).await.0, 303);
    let (_, page) = w.get("d", "/roster/swaps").await;
    assert!(page.contains("Mara is offering this shift") && page.contains("In exchange for Wed, "), "{page}");

    let first = w.ask("d", mara, Some(ole)).await;
    let mails = w.mailed();
    assert!(mails.len() == 1 && mails[0].0 == 3 && mails[0].1.contains("swap a shift with you"), "{mails:?}");
    assert!(mails[0].1.contains("09:00–12:00") && mails[0].1.contains("given for it"), "{mails:?}");
    assert_eq!(w.act("b", Method::POST, &format!("requests/{first}/approve")).await, "swap-gone", "Mara comes first");
    assert_eq!(w.act("d", Method::POST, &format!("requests/{first}/agree")).await, "swap-gone", "not for her");
    // Declined, and asked again.
    assert_eq!(w.act("c", Method::DELETE, &format!("requests/{first}")).await, "ok");
    assert!(w.mailed()[0].1.contains("was declined"));
    let second = w.ask("d", mara, Some(ole)).await;
    let (_, page) = w.get("c", "/roster/swaps").await;
    assert!(page.contains("Ole would like to take this shift from you") && page.contains("Accept the swap"), "{page}");
    w.mailed();
    assert_eq!(w.act("c", Method::POST, &format!("requests/{second}/agree")).await, "ok");
    assert_eq!(w.mailed().iter().map(|m| m.0).collect::<Vec<_>>(), [2]);

    // While the draft plans it differently, nobody can tell what is meant.
    let change = |user: i64| json!({"user_id": user, "date": date(2), "start_time": "09:00", "end_time": "12:00"});
    assert_eq!(w.send("b", Method::PUT, &format!("/shifts/{ole}"), change(2)).await.0, 200);
    let (status, page) = w.form("b", &format!("/roster/swaps/requests/{second}/approve"), &[]).await;
    assert!(status == 422 && page.contains("The draft plans this shift differently"), "{page}");
    assert_eq!(w.send("b", Method::PUT, &format!("/shifts/{ole}"), change(5)).await.0, 200);
    assert_eq!(w.act("b", Method::POST, &format!("requests/{second}/approve")).await, "ok");
    assert_eq!(w.holders().await, [(mara, Some(5)), (ole, Some(3))]);
    assert_eq!(w.week("b", "?draft=true").await["changed"], false);
    let mails = w.mailed();
    assert_eq!(mails.iter().map(|m| m.0).collect::<Vec<_>>(), [3, 5], "one mail each");
    assert!(mails[0].1.contains("09:00–12:00") && mails[1].1.contains("08:00–16:00"), "{mails:?}");
    let seen = w.send("d", Method::GET, "/swaps", Value::Null).await.1;
    assert!(seen["requests"].as_array().unwrap().is_empty() && seen["own"][0]["offered"] == false, "{seen}");
}

#[tokio::test]
async fn a_request_ends_when_its_shift_changes() {
    let w = World::start("lapse").await;
    let mara = w.plan(Some(3), 0, "08:00", "16:00").await;
    let open = w.plan(None, 1, "08:00", "16:00").await;
    w.swapping().await;
    let offer = || w.send("c", Method::POST, "/swaps/offers", json!({"shift_id": mara}));
    assert_eq!(offer().await.0, 200);
    let kept = w.ask("d", open, None).await;
    w.ask("d", mara, None).await;
    w.mailed();
    // Withdrawing an offer ends what was asked for it, and only that.
    assert_eq!(w.act("c", Method::DELETE, &format!("offers/{mara}")).await, "ok");
    let mails = w.mailed();
    assert!(mails.len() == 1 && mails[0].0 == 5 && mails[0].1.contains("no longer applies"), "{mails:?}");
    let requests = |seen: Value| seen["requests"].as_array().unwrap().iter().map(|r| r["id"].as_i64().unwrap()).collect::<Vec<_>>();
    assert_eq!(requests(w.send("d", Method::GET, "/swaps", Value::Null).await.1), [kept]);

    // Published with other times, the shift isn't the one Ole asked for.
    let change = json!({"date": date(1), "start_time": "06:00", "end_time": "16:00"});
    assert_eq!(w.send("b", Method::PUT, &format!("/shifts/{open}"), change).await.0, 200);
    w.publish().await;
    tiny_time::roster::swaps::send_messages(&w.state).await.unwrap();
    assert!(w.mailed().iter().any(|m| m.0 == 5 && m.1.contains("no longer applies") && m.1.contains("08:00–16:00")));
    assert!(requests(w.send("d", Method::GET, "/swaps", Value::Null).await.1).is_empty());

    // One taken back before anyone was mailed leaves no mail behind.
    let (_, seen) = w.send("d", Method::POST, "/swaps/requests", json!({"shift_id": open})).await;
    assert_eq!(w.act("d", Method::DELETE, &format!("requests/{}", seen["requests"][0]["id"])).await, "ok");
    assert!(w.mailed().is_empty());
    // What has begun can't change hands.
    sqlx::query("UPDATE published_shifts SET date = '2026-01-05' WHERE id = ?").bind(mara).execute(&w.state.pool).await.unwrap();
    assert_eq!(offer().await.1["code"], "swap-gone");
}
