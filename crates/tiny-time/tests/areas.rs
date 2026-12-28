//! tiny-time while the org doesn't keep track of pay (ADR 97): salaries,
//! overtime and statements are gone, absences and working hours stay. And
//! while it doesn't plan shifts (ADR 99).
//!
//! The switches are one value per process, so one test does all of it.

use reqwest::Client;
use serde_json::{json, Value};
use tiny_core::features;

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

async fn session(headers: axum::http::HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
    let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
    let (id, role, caps) = match token.chars().next() {
        Some('a') => (1, "admin", vec![]),
        Some('b') => (2, "member", vec!["time.pay.read"]),
        Some('c') => (3, "member", vec![]),
        _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
    };
    Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"), "role": role,
        "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps, "time_zone": "Europe/Berlin"},
        "expires_at": "2099-01-01T00:00:00Z"})))
}

struct Time {
    base: String,
    http: Client,
}

impl Time {
    async fn get(&self, who: &str, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).bearer_auth(who.repeat(64)).header("accept-language", "en");
        let r = r.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// What an assistant is told at the start, and its tools.
    async fn mcp(&self, who: &str) -> String {
        let post = |body: Value, session: Option<String>| {
            let req = self.http.post(format!("{}/mcp", self.base)).bearer_auth(who.repeat(64));
            let req = req.header("accept", "application/json, text/event-stream").json(&body);
            let req = if let Some(s) = session { req.header("mcp-session-id", s) } else { req };
            async move { req.send().await.unwrap() }
        };
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "areas-test", "version": "1"}}});
        let init = post(hello, None).await;
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        let hello = init.text().await.unwrap();
        post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await;
        let list = post(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}), session).await;
        hello + &list.text().await.unwrap()
    }

    async fn form(&self, who: &str, path: &str, form: &[(&str, &str)]) -> (u16, String) {
        let r = self.http.post(format!("{}{path}", self.base)).bearer_auth(who.repeat(64)).form(form).send().await.unwrap();
        let to = r.headers().get("location").map(|l| l.to_str().unwrap().to_string());
        (r.status().as_u16(), to.unwrap_or(r.text().await.unwrap()))
    }
}

const PAY_PAGES: &[&str] = &[
    "/month",
    "/team",
    "/team/3",
    "/team/3/2026-11",
    "/api/v1/pay-models",
    "/api/v1/overtime",
    "/api/v1/statements/3/2026-11",
    "/api/v1/team",
];

#[tokio::test]
async fn without_pay_absences_stay() {
    let auth = axum::Router::new().route("/api/v1/session", axum::routing::get(session));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let auth_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, auth).await });
    let path = std::env::temp_dir().join(format!("tiny-time-areas-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_time::migrator()).await.unwrap();
    // Mara works four days a week.
    sqlx::query(
        "INSERT INTO pay_models (user_id, valid_from, kind, currency, monthly_salary_cents, weekly_minutes, working_days, state)
         VALUES (3, '2026-01-01', 'fixed', 'EUR', 400000, 1920, '1234', 'BY')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = tiny_time::AppState::new(pool, "http://127.0.0.1:1");
    let (addr, _server) =
        tiny_time::spawn_ephemeral_with_auth(state, tiny_auth_client::AuthClient::new(&auth_url, &auth_url)).await.unwrap();
    let app = Time { base: format!("http://{addr}"), http: Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap() };

    for pay in [true, false] {
        switch_off(if pay { &[] } else { &["time.pay"] });
        for path in PAY_PAGES {
            let (status, body) = app.get("a", path).await;
            assert_eq!(status, if pay { 200 } else { 404 }, "{path}: {body}");
        }
        for path in ["/week", "/entries", "/worktime", "/absences", "/reports", "/settings"] {
            let (status, html) = app.get("a", path).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!((html.contains("href=\"/month\""), html.contains("href=\"/team\"")), (pay, pay), "{path}");
            assert!(html.contains("href=\"/absences\""), "{path}");
            assert!(pay || !html.to_lowercase().contains("overtime"), "{path} mentions overtime: {html}");
        }
        assert_eq!(app.get("c", "/week?week=2026-W46").await.1.contains("id=\"week-target\""), pay, "hours to work come from the pay");
        let commands = app.get("a", "/api/v1/commands?lang=en").await.1;
        assert_eq!((commands.contains("\"/month\""), commands.contains("\"/team\"")), (pay, pay), "{commands}");
        assert!(commands.contains("\"/absences\""));

        // An admin records them, by the days the person works.
        let (from, to) = if pay { ("2026-11-02", "2026-11-08") } else { ("2026-11-09", "2026-11-15") };
        let form = [("user_id", "3"), ("from", from), ("to", to), ("kind", "vacation")];
        assert_eq!(app.form("a", "/absences", &form).await, (303, "/absences?user=3&year=2026".into()));
        assert_eq!(app.form("c", "/absences", &form).await.0, 403, "only admins");
        assert_eq!(
            app.get("a", "/api/v1/absences?user_id=3&from=2026-01-01&to=2026-12-31").await.1.matches("vacation").count(),
            if pay { 4 } else { 8 }
        );
    }

    // Everyone sees their own, and others' only with the right to.
    let (status, own) = app.get("c", "/absences?year=2026").await;
    assert_eq!((status, own.matches(">Vacation<").count()), (200, 8), "{own}");
    assert!(!own.contains("name=\"user\"") && !own.contains("method=\"post\" action=\"/absences\""), "no one else, and no form");
    assert_eq!(app.get("c", "/absences?user=1").await.0, 404);
    let (status, page) = app.get("b", "/absences?user=3&year=2026").await;
    assert!(status == 200 && page.contains("name=\"user\"") && !page.contains("method=\"post\" action=\"/absences\""), "{page}");

    // A period that makes no sense brings the page back with a reason.
    let (status, page) =
        app.form("a", "/absences", &[("user_id", "3"), ("from", "2026-11-14"), ("to", "2026-11-15"), ("kind", "sick")]).await;
    assert!(status == 422 && page.contains("no working day") && page.contains("value=\"3\""), "{page}");
    let id = page.split("/absences/").nth(1).unwrap().split('/').next().unwrap();
    let gone = format!("/absences/{id}/delete");
    assert_eq!(app.form("c", &gone, &[]).await.0, 403);
    assert_eq!(app.form("a", &gone, &[]).await, (303, "/absences?user=3&year=2026".into()));

    // Without shifts there is no trace of the roster.
    assert_eq!(app.form("a", "/settings", &[("part", "roster"), ("roster_swaps", "on")]).await.0, 303);
    for roster in [true, false] {
        switch_off(if roster { &[] } else { &["time.roster"] });
        for path in [
            "/roster",
            "/roster/usual",
            "/roster/swaps",
            "/roster/fill?week=2026-W46",
            "/roster/positions",
            "/roster/shifts/new",
            "/api/v1/roster/weeks/2026-W46",
            "/api/v1/roster/positions",
            "/api/v1/roster/swaps",
        ] {
            assert_eq!(app.get("a", path).await.0, if roster { 200 } else { 404 }, "{path}");
        }
        let settings = app.get("a", "/settings").await.1;
        assert_eq!((settings.contains("href=\"/roster\""), settings.contains("roster_for_everyone")), (roster, roster), "{settings}");
        assert_eq!(app.get("a", "/api/v1/commands?lang=en").await.1.contains("\"/roster\""), roster);
        let tools = app.mcp("a").await;
        assert!(tools.contains("log_time") && tools.contains("my_shifts") == roster, "{tools}");
    }

    switch_off(&[]);
    assert!(app.get("a", "/team/3").await.1.contains("4,000.00"), "back again, with its data");
    let _ = std::fs::remove_file(&path);
}

/// The registry names paths as text, so nothing but this notices when a
/// route is renamed or a new one is forgotten.
#[test]
fn the_registry_matches_the_routes() {
    let routes = |source: &'static str, base: &'static str| {
        source.split(".route(\"").skip(1).map(move |r| format!("{base}{}", r.split('"').next().unwrap()))
    };
    let all: Vec<String> = routes(include_str!("../src/web.rs"), "").chain(routes(include_str!("../src/api.rs"), "/api/v1")).collect();
    let area = |route: &str| features::area_of_path("time", route).map(|a| a.id);
    for prefix in features::areas_of("time").flat_map(|a| a.paths) {
        let own = |r: &&String| r.split(prefix).nth(1).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        assert!(all.iter().filter(own).any(|r| area(r).is_some()), "no route for {prefix}");
    }
    for route in &all {
        let pay = ["/month", "/team", "pay", "overtime", "statement"].iter().any(|w| route.contains(w));
        let expected = if route.contains("roster") { Some("time.roster") } else { pay.then_some("time.pay") };
        assert_eq!(area(route), expected, "{route}");
    }
}
