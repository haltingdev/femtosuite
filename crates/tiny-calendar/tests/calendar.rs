//! tiny-calendar end to end (ADR 79): who sees what on every path, the
//! three kinds of change to a series, clock changes, and the trash.
//! tiny-auth is a fake.

use axum::http::{HeaderMap, StatusCode};
use jiff::{SignedDuration, Timestamp};
use serde_json::{json, Value};
use tiny_calendar::{service, AppState};
use tiny_calendar_client::api::*;
use tiny_calendar_client::TinyCalendarClient;
use tiny_core::http::ApiError;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// In group 10, her zone is Berlin.
const MARA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// In no group, his zone is New York.
const OLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
/// In group 10.
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const STACK: &str = "test-stack-secret-0123456789-0123456789";

fn bearer(headers: &HeaderMap) -> &str {
    headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ")
}

async fn fake_auth() -> String {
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
    async fn groups() -> axum::Json<Value> {
        axum::Json(json!([{"id": 10, "name": "Office"}, {"id": 20, "name": "Board"}]))
    }
    let app =
        axum::Router::new().route("/api/v1/session", get(session)).route("/api/v1/users", get(users)).route("/api/v1/groups", get(groups));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

struct World {
    base: String,
    state: AppState,
}

impl World {
    async fn start(name: &str) -> World {
        let auth_url = fake_auth().await;
        let db = std::env::temp_dir().join(format!("tiny-calendar-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_calendar::migrator()).await.unwrap();
        let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
        let state = AppState::new(pool);
        let (addr, _h) = tiny_calendar::spawn_ephemeral_with_auth(state.clone(), auth).await.unwrap();
        World { base: format!("http://{addr}"), state }
    }

    fn client(&self, token: &str) -> TinyCalendarClient {
        TinyCalendarClient::new(&self.base).with_token(token)
    }

    /// Everything a person gets from every way to read, as one text.
    async fn everything(&self, token: &str, event: i64) -> String {
        let http = reqwest::Client::new();
        let mut all = String::new();
        for path in [
            "/api/v1/calendars".to_string(),
            "/api/v1/entries?from=2026-01-01&to=2027-01-01".into(),
            "/api/v1/trash".into(),
            format!("/api/v1/events/{event}"),
            format!("/api/v1/events/{event}/ics"),
            format!("/api/v1/events/{event}/occurrences/2026-06-01T09:00:00"),
        ] {
            all += &http.get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap().text().await.unwrap();
        }
        all += &self.mcp(token, "list_calendars", json!({})).await;
        all += &self.mcp(token, "list_entries", json!({"from": "2026-01-01", "to": "2027-01-01"})).await;
        all += &self.mcp(token, "read_event", json!({"id": event})).await;
        all
    }

    async fn mcp(&self, token: &str, tool: &str, args: Value) -> String {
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

fn fields(title: &str, start: &str, end: &str) -> EventFields {
    EventFields {
        title: title.into(),
        location: "Room 5".into(),
        notes: "Bring notes".into(),
        time: EventTime { start: start.into(), end: end.into(), ..Default::default() },
        ..Default::default()
    }
}

fn weekly(title: &str, start: &str, end: &str) -> EventFields {
    EventFields { repeat: Some(EventRepeat { frequency: "weekly".into(), ..Default::default() }), ..fields(title, start, end) }
}

fn own(event: EventFields) -> NewEvent {
    NewEvent { calendar_id: None, event }
}

fn window(from: &str, to: &str) -> EntriesParams {
    EntriesParams { from: from.into(), to: to.into(), ..Default::default() }
}

fn change(scope: &str, occurrence: Option<&str>, event: EventFields) -> EventChange {
    EventChange { target: Target { scope: Some(scope.into()), occurrence: occurrence.map(Into::into), etag: None }, event }
}

/// Titles with the start on the clock; `-` for taken time.
fn shown(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Event(e) => format!("{} {}", e.title, e.time.start),
            Entry::Busy(b) => format!("- {}", b.starts_at),
        })
        .collect()
}

#[track_caller]
fn refused<T: std::fmt::Debug>(r: Result<T, ApiError>, status: u16, code: &str) {
    match r {
        Err(ApiError::Status { status: s, body }) => assert!(s == status && body.contains(code), "{s} {body}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn colleagues_see_only_that_someone_is_busy_until_more_is_shared() {
    let w = World::start("share").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(weekly("Dentist", "2026-06-01T09:00", "2026-06-01T10:00"))).await.unwrap();
    let free = EventFields { free: true, ..fields("Birthday", "2026-06-02T09:00", "2026-06-02T10:00") };
    mara.create_event(&own(free)).await.unwrap();
    let calendar = event.calendar_id;

    for who in [OLE, ADMIN, STACK] {
        let all = w.everything(who, event.id).await;
        for secret in ["Dentist", "Room 5", "Bring notes", "Birthday", &event.uid, "Europe/Berlin"] {
            assert!(!all.contains(secret), "{secret}: {all}");
        }
        let seen = w.client(who).entries(&window("2026-06-01T00:00:00Z", "2026-06-08T00:00:00Z")).await.unwrap();
        assert_eq!(shown(&seen), ["- 2026-06-01T07:00:00Z"], "a free event takes no time");
        refused(w.client(who).get_event(event.id).await, 404, "event not found");
        refused(w.client(who).delete_event(event.id, &Target::default()).await, 404, "event not found");
        let entry = NewEvent { calendar_id: Some(calendar), event: fields("X", "2026-06-01T09:00", "2026-06-01T10:00") };
        refused(w.client(who).create_event(&entry).await, 403, "edit access");
    }
    let guest = w.everything(GUEST, event.id).await;
    assert!(!guest.contains("Dentist") && !guest.contains("starts_at"), "{guest}");
    assert!(w.client(GUEST).list_calendars().await.unwrap().is_empty(), "guests have no calendar of their own");

    // Reading.
    let share = |s: &str| CalendarAccess { share: Some(s.into()), group_ids: None };
    refused(ole.set_calendar_access(calendar, &share("read")).await, 403, "manage");
    refused(w.client(ADMIN).set_calendar_access(calendar, &share("read")).await, 403, "manage");
    refused(mara.set_calendar_access(calendar, &share("all")).await, 400, "calendar-access-invalid");
    mara.set_calendar_access(calendar, &share("read")).await.unwrap();
    let secret = EventFields { private: true, ..fields("Interview", "2026-06-03T09:00", "2026-06-03T10:00") };
    let secret = mara.create_event(&own(secret)).await.unwrap();
    assert!(w.everything(OLE, event.id).await.contains("Bring notes"));
    let seen = ole.entries(&window("2026-06-01T00:00:00Z", "2026-06-08T00:00:00Z")).await.unwrap();
    assert_eq!(shown(&seen), ["Dentist 2026-06-01T09:00:00", "Birthday 2026-06-02T09:00:00", "- 2026-06-03T07:00:00Z"]);
    assert!(!w.everything(OLE, secret.id).await.contains("Interview"));
    assert!(!ole.get_event(event.id).await.unwrap().can_edit);
    refused(ole.delete_event(event.id, &Target::default()).await, 403, "edit access");

    // Editing. A private event stays out of reach, in the trash too.
    mara.set_calendar_access(calendar, &share("edit")).await.unwrap();
    let mut moved = fields("Dentist", "2026-06-01T11:00", "2026-06-01T12:00");
    ole.update_event(event.id, &change(SCOPE_ALL, None, moved.clone())).await.unwrap();
    moved.private = true;
    refused(ole.update_event(event.id, &change(SCOPE_ALL, None, moved)).await, 400, "event-private-not-yours");
    refused(ole.update_event(secret.id, &change(SCOPE_ALL, None, fields("X", "2026-06-01T09:00", "2026-06-01T10:00"))).await, 404, "");
    mara.delete_event(secret.id, &Target::default()).await.unwrap();
    assert!(!w.everything(OLE, secret.id).await.contains("Interview"));
    refused(ole.restore_event(secret.id).await, 404, "");
    assert_eq!(mara.trash().await.unwrap().events.len(), 1);

    // One private occurrence makes the whole series private.
    let series = mara.create_event(&own(weekly("Therapy", "2026-07-01T09:00", "2026-07-01T10:00"))).await.unwrap();
    assert!(w.everything(OLE, series.id).await.contains("Therapy"));
    let one = EventFields { private: true, ..fields("Therapy, first talk", "2026-07-08T09:00", "2026-07-08T10:00") };
    mara.update_event(series.id, &change(SCOPE_ONE, Some("2026-07-08T09:00:00"), one)).await.unwrap();
    assert!(!w.everything(OLE, series.id).await.contains("Therapy"));
}

#[tokio::test]
async fn team_calendars_follow_the_groups() {
    let w = World::start("team").await;
    let (admin, mara, ole, guest) = (w.client(ADMIN), w.client(MARA), w.client(OLE), w.client(GUEST));
    let new = |name: &str, group_ids: Vec<i64>| NewCalendar { name: name.into(), color: None, group_ids };
    refused(guest.create_calendar(&new("Guest", vec![10])).await, 403, "guests");
    refused(mara.create_calendar(&new("Board", vec![20])).await, 400, "access-keep-own-group");
    refused(admin.create_calendar(&new("None", vec![99])).await, 400, "access-group-unknown");
    refused(mara.create_calendar(&new(" ", vec![])).await, 400, "calendar-name-required");
    let open = mara.create_calendar(&new("Holidays", vec![])).await.unwrap();
    let office = mara.create_calendar(&new("Office", vec![10])).await.unwrap();
    assert_eq!((open.access.as_str(), office.group_ids.as_slice()), (ACCESS_MANAGE, [10].as_slice()));

    let names = |all: Vec<Calendar>| all.into_iter().filter(|c| c.kind == KIND_TEAM).map(|c| c.name + " " + &c.access).collect::<Vec<_>>();
    assert_eq!(names(mara.list_calendars().await.unwrap()), ["Holidays manage", "Office manage"]);
    assert_eq!(names(ole.list_calendars().await.unwrap()), ["Holidays edit"]);
    assert_eq!(names(guest.list_calendars().await.unwrap()), ["Office edit"]);
    assert_eq!(names(admin.list_calendars().await.unwrap()), ["Holidays manage", "Office manage"]);

    let moving = NewEvent { calendar_id: Some(office.id), event: fields("Moving day", "2026-06-01T09:00", "2026-06-01T10:00") };
    let event = guest.create_event(&moving).await.unwrap();
    assert!(!w.everything(OLE, event.id).await.contains("Moving day"));
    refused(ole.entries(&EntriesParams { calendar_id: Some(office.id), ..window("2026-06-01", "2026-06-02") }).await, 404, "");
    refused(ole.create_event(&moving).await, 404, "calendar not found");
    assert!(mara.get_event(event.id).await.unwrap().can_edit);

    // Only whoever made it, and admins, may rename, share or delete it.
    let access = |groups: &[i64]| CalendarAccess { share: None, group_ids: Some(groups.to_vec()) };
    refused(ole.delete_calendar(open.id).await, 403, "manage");
    refused(guest.set_calendar_access(office.id, &access(&[])).await, 403, "manage");
    let input = CalendarInput { name: "Office and guests".into(), color: "#AA0000".into() };
    assert_eq!(mara.update_calendar(office.id, &input).await.unwrap().color, "#aa0000");
    admin.set_calendar_access(office.id, &access(&[20])).await.unwrap();
    refused(mara.get_event(event.id).await, 404, "");

    // The trash holds a calendar with its events.
    admin.delete_calendar(office.id).await.unwrap();
    refused(admin.get_event(event.id).await, 404, "");
    assert_eq!(admin.trash().await.unwrap().calendars.len(), 1);
    assert_eq!(mara.trash().await.unwrap(), Trash::default());
    refused(mara.restore_calendar(office.id).await, 404, "");
    admin.restore_calendar(office.id).await.unwrap();
    assert_eq!(admin.get_event(event.id).await.unwrap().event.title, "Moving day");
}

#[tokio::test]
async fn everyone_gets_one_calendar_of_their_own() {
    let w = World::start("own").await;
    let mara = w.client(MARA);
    let (a, b) = tokio::join!(mara.list_calendars(), mara.list_calendars());
    assert_eq!((a.unwrap().len(), b.unwrap().len()), (1, 1));
    w.client(OLE).list_calendars().await.unwrap();
    let all = mara.list_calendars().await.unwrap();
    let seen: Vec<_> = all.iter().map(|c| (c.own, c.owner_name.as_deref(), c.access.as_str())).collect();
    assert_eq!(seen, [(true, Some("User 2"), ACCESS_MANAGE), (false, Some("User 3"), SHARE_BUSY)]);
    refused(mara.delete_calendar(all[0].id).await, 400, "calendar-personal-stays");
    // Other apps are nobody: they get no calendar.
    w.client(STACK).list_calendars().await.unwrap();
    assert_eq!(mara.list_calendars().await.unwrap().len(), 2);
}

#[tokio::test]
async fn nine_oclock_stays_nine_oclock() {
    let w = World::start("clock").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&own(weekly("Monday", "2026-03-23T09:00", "2026-03-23T10:00"))).await.unwrap();
    assert_eq!(event.event.time.zone.as_deref(), Some("Europe/Berlin"));
    let starts = |all: Vec<Entry>| all.iter().map(|e| e.starts_at().to_string()).collect::<Vec<_>>();
    let spring = mara.entries(&window("2026-03-23", "2026-04-01")).await.unwrap();
    assert_eq!(shown(&spring), ["Monday 2026-03-23T09:00:00", "Monday 2026-03-30T09:00:00"]);
    assert_eq!(starts(spring), ["2026-03-23T08:00:00Z", "2026-03-30T07:00:00Z"]);
    let autumn = mara.entries(&window("2026-10-19", "2026-10-27")).await.unwrap();
    assert_eq!(starts(autumn), ["2026-10-19T07:00:00Z", "2026-10-26T08:00:00Z"]);
    // Years later, too.
    assert_eq!(mara.entries(&window("2036-01-01", "2036-02-01")).await.unwrap().len(), 4);

    // A whole day is the reader's own.
    let day = EventTime { all_day: true, start: "2026-06-05".into(), end: "2026-06-05".into(), ..Default::default() };
    mara.create_event(&own(EventFields { title: "Day off".into(), time: day.clone(), ..Default::default() })).await.unwrap();
    let day_off =
        |all: Vec<Entry>| all.into_iter().find_map(|e| if let Entry::Event(e) = e { (e.title == "Day off").then_some(e) } else { None });
    let e = day_off(mara.entries(&window("2026-06-05", "2026-06-06")).await.unwrap()).unwrap();
    assert_eq!((e.time, e.starts_at.as_str(), e.ends_at.as_str()), (day, "2026-06-04T22:00:00Z", "2026-06-05T22:00:00Z"));
    assert!(day_off(mara.entries(&window("2026-06-06", "2026-06-07")).await.unwrap()).is_none());
    let honolulu = EntriesParams { zone: Some("Pacific/Honolulu".into()), ..window("2026-06-05", "2026-06-06") };
    assert_eq!(day_off(mara.entries(&honolulu).await.unwrap()).unwrap().starts_at, "2026-06-05T10:00:00Z");

    refused(mara.entries(&window("2026-06-05", "2026-06-05")).await, 400, "entries-window-invalid");
    refused(mara.entries(&window("2026-01-01", "2028-01-01")).await, 400, "entries-window-invalid");
    refused(mara.entries(&window("yesterday", "2028-01-01")).await, 400, "event-date-invalid");
}

#[tokio::test]
async fn one_following_or_all() {
    let w = World::start("changes").await;
    let mara = w.client(MARA);
    let may = window("2026-05-01", "2026-06-01");
    let event = mara.create_event(&own(weekly("Team", "2026-05-04T09:00", "2026-05-04T10:00"))).await.unwrap();
    let id = event.id;

    let one = fields("Team, later", "2026-05-11T14:00", "2026-05-11T15:00");
    mara.update_event(id, &change(SCOPE_ONE, Some("2026-05-11T09:00:00"), one)).await.unwrap();
    assert_eq!(
        shown(&mara.entries(&may).await.unwrap()),
        ["Team 2026-05-04T09:00:00", "Team, later 2026-05-11T14:00:00", "Team 2026-05-18T09:00:00", "Team 2026-05-25T09:00:00"]
    );
    let read = mara.get_occurrence(id, "2026-05-11T09:00:00").await.unwrap();
    assert_eq!((read.event.title.as_str(), read.event.time.start.as_str()), ("Team, later", "2026-05-11T14:00:00"));

    let following = weekly("New team", "2026-05-18T08:00", "2026-05-18T09:00");
    let new = mara.update_event(id, &change(SCOPE_FOLLOWING, Some("2026-05-18T09:00:00"), following)).await.unwrap();
    assert_ne!((new.id, &new.uid), (id, &event.uid));
    mara.delete_event(new.id, &Target { scope: Some("one".into()), occurrence: Some("2026-05-25T08:00:00".into()), etag: None })
        .await
        .unwrap();
    assert_eq!(
        shown(&mara.entries(&may).await.unwrap()),
        ["Team 2026-05-04T09:00:00", "Team, later 2026-05-11T14:00:00", "New team 2026-05-18T08:00:00"]
    );
    assert_eq!(mara.entries(&window("2026-06-01", "2026-07-01")).await.unwrap().len(), 5);

    // Read, changed and sent back: only the title is new.
    let mut read = mara.get_event(id).await.unwrap();
    read.event.title = "Old team".into();
    let target = Target { etag: Some(read.etag.clone()), ..Default::default() };
    let saved = mara.update_event(id, &EventChange { target: target.clone(), event: read.event.clone() }).await.unwrap();
    assert_eq!(saved.event, read.event);
    assert_eq!(shown(&mara.entries(&may).await.unwrap())[..2], ["Old team 2026-05-04T09:00:00", "Team, later 2026-05-11T14:00:00"]);
    // The same again, but it isn't the event that was read any more.
    refused(mara.update_event(id, &EventChange { target, event: read.event }).await, 409, "changed since");

    let x = || fields("X", "2026-05-04T09:00", "2026-05-04T10:00");
    refused(mara.update_event(id, &change("some", None, x())).await, 400, "event-scope-invalid");
    refused(mara.update_event(id, &change(SCOPE_ONE, None, x())).await, 400, "event-occurrence-required");
    refused(mara.update_event(id, &change(SCOPE_ONE, Some("2026-05-05T09:00:00"), x())).await, 404, "occurrence not found");
    let backwards = fields("X", "2026-05-04T09:00", "2026-05-04T08:00");
    refused(mara.update_event(id, &change(SCOPE_ALL, None, backwards)).await, 400, "ical-end-before-start");
    let hourly = EventRepeat { frequency: "custom".into(), rule: Some("FREQ=HOURLY".into()), ..Default::default() };
    let hourly = EventFields { repeat: Some(hourly), ..x() };
    refused(mara.create_event(&own(hourly)).await, 400, "ical-rule-unsupported");

    // Every change counts once, for phones later; deleting is one.
    mara.delete_event(id, &Target::default()).await.unwrap();
    let changes: Vec<(String, i64, bool)> =
        sqlx::query_as("SELECT uid, seq, deleted FROM event_changes ORDER BY seq").fetch_all(&w.state.pool).await.unwrap();
    assert_eq!(changes, [(new.uid.clone(), 5, false), (event.uid.clone(), 7, true)]);

    // Without its last occurrence the event itself goes to the trash.
    let all = Target { scope: Some("following".into()), occurrence: Some("2026-05-18T08:00:00".into()), etag: None };
    mara.delete_event(new.id, &all).await.unwrap();
    assert_eq!(mara.trash().await.unwrap().events.len(), 2);
}

#[tokio::test]
async fn the_trash_gives_back_and_is_emptied() {
    let w = World::start("trash").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&own(fields("Lunch", "2026-05-04T12:00", "2026-05-04T13:00"))).await.unwrap();
    mara.delete_event(event.id, &Target::default()).await.unwrap();
    refused(mara.get_event(event.id).await, 404, "");
    assert!(mara.entries(&window("2026-05-01", "2026-06-01")).await.unwrap().is_empty());
    let soon = Timestamp::now() + SignedDuration::from_hours(29 * 24);
    service::purge(&w.state, soon).await.unwrap();
    assert_eq!(mara.restore_event(event.id).await.unwrap().event.title, "Lunch");
    refused(mara.restore_event(event.id).await, 404, "");

    mara.delete_event(event.id, &Target::default()).await.unwrap();
    service::purge(&w.state, soon + SignedDuration::from_hours(48)).await.unwrap();
    assert_eq!(mara.trash().await.unwrap(), Trash::default());
    refused(mara.restore_event(event.id).await, 404, "");
}

#[tokio::test]
async fn assistants_read_and_add() {
    let w = World::start("mcp").await;
    let added = w.mcp(MARA, "create_event", json!({"title": "Call", "start": "2026-05-04T12:00", "end": "2026-05-04T13:00"})).await;
    assert!(added.contains("Europe/Berlin") && !added.contains("\"error\""), "{added}");
    let listed = w.mcp(MARA, "list_entries", json!({"from": "2026-05-04", "to": "2026-05-05"})).await;
    assert!(listed.contains("Call") && listed.contains("2026-05-04T10:00:00Z"), "{listed}");
    let refused = w.mcp(MARA, "create_event", json!({"title": "", "start": "2026-05-04T12:00", "end": "2026-05-04T13:00"})).await;
    assert!(refused.contains("needs a title"), "{refused}");
}
