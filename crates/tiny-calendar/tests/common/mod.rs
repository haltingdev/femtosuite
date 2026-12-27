//! A server with a fake tiny-auth, and short ways to say things.
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};
use tiny_auth_client::api::{typed_password_key, Device, DeviceAdded, DeviceCheckInput, NewDevice};
use tiny_calendar::AppState;
use tiny_calendar_client::api::*;
use tiny_calendar_client::TinyCalendarClient;
use tiny_core::http::ApiError;

pub const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// In group 10, her zone is Berlin.
pub const MARA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// In no group, his zone is New York.
pub const OLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
/// In group 10.
pub const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
pub const STACK: &str = "test-stack-secret-0123456789-0123456789";

fn bearer(headers: &HeaderMap) -> &str {
    headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ")
}

/// What the fake tiny-auth was asked to mail, and how it behaves.
#[derive(Default)]
pub struct Post {
    /// Every attempt: to whom, subject, text.
    pub mails: Vec<(i64, String, String)>,
    /// Answer to a mail instead of 200.
    pub refuse: Option<u16>,
    /// Take the mail, but answer with something that is no answer.
    pub hang_up: bool,
    /// Answer to `GET /users/{id}` instead of the person.
    pub no_person: Option<(u16, &'static str)>,
    /// Devices: whose, and each with its password.
    pub passwords: Vec<(i64, DeviceAdded)>,
    /// Answer to any question about devices instead.
    pub no_passwords: Option<u16>,
    /// Nobody has told tiny-auth their zone yet.
    pub no_zones: bool,
}

fn who(token: &str) -> Option<i64> {
    [ADMIN, MARA, OLE, GUEST].iter().position(|t| *t == token).map(|i| i as i64 + 1)
}

type Shared = State<Arc<Mutex<Post>>>;

fn no_passwords(post: &Arc<Mutex<Post>>) -> Result<(), StatusCode> {
    post.lock().unwrap().no_passwords.map_or(Ok(()), |s| Err(StatusCode::from_u16(s).unwrap()))
}

async fn passwords(State(post): Shared, headers: HeaderMap) -> Result<axum::Json<Vec<Device>>, StatusCode> {
    no_passwords(&post)?;
    let who = who(bearer(&headers)).ok_or(StatusCode::UNAUTHORIZED)?;
    let post = post.lock().unwrap();
    Ok(axum::Json(post.passwords.iter().filter(|(p, _)| *p == who).map(|(_, a)| a.device.clone()).collect()))
}

async fn new_password(
    State(post): Shared,
    headers: HeaderMap,
    axum::Json(new): axum::Json<NewDevice>,
) -> Result<axum::Json<DeviceAdded>, StatusCode> {
    no_passwords(&post)?;
    let who = who(bearer(&headers)).ok_or(StatusCode::UNAUTHORIZED)?;
    let mut post = post.lock().unwrap();
    let id = post.passwords.len() as i64 + 1;
    let device = Device { id, name: new.name, purpose: new.purpose, created_at: "2026-06-01T08:00:00Z".into(), last_used_at: None };
    let made = DeviceAdded { device, password: format!("test-test-test-test-22{who}{}", id + 1) };
    let made = DeviceAdded { password: made.password.replace('1', "z"), ..made };
    post.passwords.push((who, made.clone()));
    Ok(axum::Json(made))
}

async fn no_password(State(post): Shared, headers: HeaderMap, Path(id): Path<i64>) -> Result<(), StatusCode> {
    let who = who(bearer(&headers)).ok_or(StatusCode::UNAUTHORIZED)?;
    post.lock().unwrap().passwords.retain(|(p, a)| *p != who || a.device.id != id);
    Ok(())
}

async fn check_password(state: Shared, headers: HeaderMap, axum::Json(asked): axum::Json<DeviceCheckInput>) -> Response {
    if bearer(&headers) != STACK {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if let Err(status) = no_passwords(&state.0) {
        return status.into_response();
    }
    let found = state.0.lock().unwrap().passwords.iter().find_map(|(who, a)| {
        let same = typed_password_key(&a.password) == typed_password_key(&asked.password) && a.device.purpose == asked.purpose;
        same.then_some((*who, a.device.clone()))
    });
    match found {
        Some((who, device)) => match user(state, headers, Path(who)).await {
            Ok(axum::Json(user)) => axum::Json(json!({"device_id": device.id, "device_name": device.name, "user": user})).into_response(),
            Err(refused) => refused,
        },
        None => (StatusCode::UNAUTHORIZED, "unknown device password").into_response(),
    }
}

async fn user(State(post): Shared, headers: HeaderMap, Path(id): Path<i64>) -> Result<axum::Json<Value>, Response> {
    if bearer(&headers) != STACK {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    }
    let no_zones = post.lock().unwrap().no_zones;
    if let Some((status, body)) = post.lock().unwrap().no_person {
        return Err((StatusCode::from_u16(status).unwrap(), body).into_response());
    }
    let (role, groups, zone, locale) = match id {
        1 => ("admin", vec![], "Europe/Berlin", "en"),
        2 => ("member", vec![10], "Europe/Berlin", "de"),
        3 => ("member", vec![], "America/New_York", "en"),
        _ => ("guest", vec![10], "Europe/Berlin", "en"),
    };
    let zone = (!no_zones).then_some(zone);
    Ok(axum::Json(json!({"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"), "role": role,
        "created_at": "2026-01-01T00:00:00Z", "groups": groups, "time_zone": zone, "locale": locale})))
}

async fn fake_auth(post: Arc<Mutex<Post>>) -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let (id, role, groups, zone) = match bearer(&headers) {
            ADMIN => (1, "admin", vec![], "Europe/Berlin"),
            MARA => (2, "member", vec![10], "Europe/Berlin"),
            OLE => (3, "member", vec![], "America/New_York"),
            GUEST => (4, "guest", vec![10], "Europe/Berlin"),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"), "role": role,
            "created_at": "2026-01-01T00:00:00Z", "groups": groups, "time_zone": zone}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    async fn users() -> axum::Json<Value> {
        axum::Json((1..=4).map(|id| json!({"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}")})).collect())
    }
    async fn mail(State(post): State<Arc<Mutex<Post>>>, headers: HeaderMap, axum::Json(n): axum::Json<Value>) -> Response {
        if bearer(&headers) != STACK {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let mut post = post.lock().unwrap();
        let text = |key: &str| n["texts"][0][key].as_str().unwrap().to_string();
        post.mails.push((n["user_id"].as_i64().unwrap(), text("subject"), text("body")));
        match post.refuse {
            Some(status) => StatusCode::from_u16(status).unwrap().into_response(),
            // A redirect to nowhere: the client gets no answer.
            None if post.hang_up => (StatusCode::TEMPORARY_REDIRECT, [("location", "http://127.0.0.1:1/")]).into_response(),
            None => axum::Json(json!({"sent": 1})).into_response(),
        }
    }
    async fn groups() -> axum::Json<Value> {
        axum::Json(json!([{"id": 10, "name": "Office"}, {"id": 20, "name": "Board"}]))
    }
    let app = axum::Router::new()
        .route("/api/v1/session", get(session))
        .route("/api/v1/users", get(users))
        .route("/api/v1/users/{id}", get(user))
        .route("/api/v1/user-notice", axum::routing::post(mail))
        .route("/api/v1/groups", get(groups))
        .route("/api/v1/me/devices", get(passwords).post(new_password))
        .route("/api/v1/me/devices/{id}", axum::routing::delete(no_password))
        .route("/api/v1/device-check", axum::routing::post(check_password))
        .with_state(post);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap()
}

pub struct World {
    pub base: String,
    pub state: AppState,
    pub post: Arc<Mutex<Post>>,
}

impl World {
    /// Alone: no other app is there to ask.
    pub async fn start(name: &str) -> World {
        Self::among(name, Vec::new()).await
    }

    pub async fn among(name: &str, apps: Vec<tiny_core::config::SuiteApp>) -> World {
        Self::prepared(name, |state| state.apps = apps.into()).await
    }

    /// Alone, with a state of one's own making.
    pub async fn prepared(name: &str, prepare: impl FnOnce(&mut AppState)) -> World {
        let post = Arc::new(Mutex::new(Post::default()));
        let auth_url = fake_auth(post.clone()).await;
        let db = std::env::temp_dir().join(format!("tiny-calendar-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_calendar::migrator()).await.unwrap();
        let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
        let mut state = AppState { auth: auth.clone(), apps: Vec::new().into(), ..AppState::new(pool) };
        prepare(&mut state);
        let (addr, _h) = tiny_calendar::spawn_ephemeral_with_auth(state.clone(), auth).await.unwrap();
        World { base: format!("http://{addr}"), state, post }
    }

    pub fn client(&self, token: &str) -> TinyCalendarClient {
        TinyCalendarClient::new(&self.base).with_token(token)
    }

    /// A page: its status, where it leads to, and its text.
    pub async fn page(&self, token: &str, path: &str) -> (u16, String) {
        let r = http().get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// Sends a form; the text is that of the answer, or where it leads to.
    pub async fn send(&self, token: &str, path: &str, form: &[(&str, &str)]) -> (u16, String) {
        let r = http().post(format!("{}{path}", self.base)).bearer_auth(token).form(form).send().await.unwrap();
        let to = r.headers().get("location").map(|l| l.to_str().unwrap().to_string());
        (r.status().as_u16(), to.unwrap_or(r.text().await.unwrap()))
    }

    /// Everything a person gets from every way to read, as one text.
    pub async fn everything(&self, token: &str, event: i64) -> String {
        // With every calendar switched on, or the pages would be empty.
        let on: Vec<String> = (1..10).map(|id| format!("cal_{id}")).collect();
        self.send(token, "/shown", &on.iter().map(|k| (k.as_str(), "1")).collect::<Vec<_>>()).await;
        let http = reqwest::Client::new();
        let mut all = String::new();
        for path in [
            "/api/v1/calendars".to_string(),
            "/api/v1/entries?from=2026-01-01&to=2027-01-01".into(),
            "/api/v1/trash".into(),
            format!("/api/v1/events/{event}"),
            format!("/api/v1/events/{event}/ics"),
            format!("/api/v1/events/{event}/occurrences/2026-06-01T09:00:00"),
            // The words are the place and the notes of `fields`.
            "/api/v1/search?q=room".into(),
            "/api/v1/search?q=bring".into(),
            "/api/v1/linked?target=crm:contact:12".into(),
            "/week?date=2026-06-01".into(),
            "/month?date=2026-06-01".into(),
            "/calendars".into(),
            "/trash".into(),
            "/import".into(),
            format!("/events/{event}"),
            format!("/events/{event}/edit"),
        ] {
            all += &http.get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap().text().await.unwrap();
        }
        all += &self.mcp(token, "list_calendars", json!({})).await;
        all += &self.mcp(token, "list_entries", json!({"from": "2026-01-01", "to": "2027-01-01"})).await;
        all += &self.mcp(token, "search_events", json!({"q": "room"})).await;
        all += &self.mcp(token, "read_event", json!({"id": event})).await;
        all
    }

    pub async fn mcp(&self, token: &str, tool: &str, args: Value) -> String {
        let (http, url) = (reqwest::Client::new(), format!("{}/mcp", self.base));
        let post = |body: Value, session: Option<String>| {
            let mut req = http.post(&url).bearer_auth(token).header("accept", "application/json, text/event-stream").json(&body);
            if let Some(s) = session {
                req = req.header("mcp-session-id", s);
            }
            req.send()
        };
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}});
        let init = post(init, None).await.unwrap();
        assert!(init.status().is_success(), "initialize: {}", init.status());
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        let _ = init.text().await;
        let _ = post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await.unwrap();
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args}});
        post(call, session).await.unwrap().text().await.unwrap()
    }
}

pub fn fields(title: &str, start: &str, end: &str) -> EventFields {
    EventFields {
        title: title.into(),
        location: "Room 5".into(),
        notes: "Bring notes".into(),
        time: EventTime { start: start.into(), end: end.into(), ..Default::default() },
        ..Default::default()
    }
}

pub fn weekly(title: &str, start: &str, end: &str) -> EventFields {
    EventFields { repeat: Some(EventRepeat { frequency: "weekly".into(), ..Default::default() }), ..fields(title, start, end) }
}

pub fn own(event: EventFields) -> NewEvent {
    NewEvent { event, ..Default::default() }
}

pub fn window(from: &str, to: &str) -> EntriesParams {
    EntriesParams { from: from.into(), to: to.into(), ..Default::default() }
}

pub fn change(scope: &str, occurrence: Option<&str>, event: EventFields) -> EventChange {
    EventChange {
        target: Target { scope: Some(scope.into()), occurrence: occurrence.map(Into::into), etag: None },
        calendar_id: None,
        event,
    }
}

/// Titles with the start on the clock; `-` for taken time.
pub fn shown(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Event(e) => format!("{} {}", e.title, e.time.start),
            Entry::Busy(b) => format!("- {}", b.starts_at),
        })
        .collect()
}

#[track_caller]
pub fn refused<T: std::fmt::Debug>(r: Result<T, ApiError>, status: u16, code: &str) {
    match r {
        Err(ApiError::Status { status: s, body }) => assert!(s == status && body.contains(code), "{s} {body}"),
        other => panic!("{other:?}"),
    }
}
