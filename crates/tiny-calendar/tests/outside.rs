//! Calendars kept elsewhere (ADR 95): their hours count as taken, and
//! nothing else about them gets out.

#[expect(dead_code, reason = "the other tests use the rest")]
mod common;

use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use common::*;
use jiff::{SignedDuration, Timestamp};
use serde_json::{json, Value};
use tiny_calendar::outside::{self, Settings};
use tiny_calendar_client::api::*;
use tiny_core::net::InternalHosts;

/// Stands in for the servers elsewhere.
#[derive(Default)]
struct There {
    /// What `/cal.ics` answers.
    status: u16,
    file: String,
    /// Refuses this refresh token's successor and everything else.
    signed_out: bool,
    /// How often a refresh token was used.
    refreshed: usize,
    /// Answers of the calendars instead.
    refuse: Option<(u16, &'static str)>,
    asked: Vec<String>,
}

type Shared = Arc<Mutex<There>>;

async fn elsewhere() -> (String, Shared) {
    async fn file(State(t): State<Shared>) -> Response {
        let t = t.lock().unwrap();
        (StatusCode::from_u16(t.status).unwrap(), t.file.clone()).into_response()
    }
    async fn moved(Path(to): Path<String>) -> Response {
        (StatusCode::FOUND, [("location", format!("/{to}"))]).into_response()
    }
    async fn token(State(t): State<Shared>, body: String) -> Response {
        let mut t = t.lock().unwrap();
        t.asked.push(body.clone());
        if t.signed_out {
            return (StatusCode::BAD_REQUEST, axum::Json(json!({"error": "invalid_grant"}))).into_response();
        }
        t.refreshed += 1;
        let who = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"email":"mara@elsewhere.example"}"#);
        axum::Json(json!({"access_token": "short-lived", "refresh_token": format!("long-lived-{}", t.refreshed), "expires_in": 3600, "id_token": format!("h.{who}.s")}))
            .into_response()
    }
    fn refusal(t: &Shared, headers: &HeaderMap) -> Option<Response> {
        assert_eq!(headers["authorization"], "Bearer short-lived");
        t.lock().unwrap().refuse.map(|(status, body)| (StatusCode::from_u16(status).unwrap(), body).into_response())
    }
    async fn google(State(t): State<Shared>, headers: HeaderMap, axum::Json(q): axum::Json<Value>) -> Response {
        if let Some(no) = refusal(&t, &headers) {
            return no;
        }
        let at = |key: &str| q[key].as_str().unwrap().parse::<Timestamp>().unwrap();
        assert!(at("timeMax").duration_since(at("timeMin")) <= SignedDuration::from_hours(60 * 24));
        // Two hours from tomorrow noon, clipped to what was asked.
        let (start, end) = (noon(1), noon(1) + SignedDuration::from_hours(2));
        let (from, to) = (start.max(at("timeMin")), end.min(at("timeMax")));
        let busy = if from < to { json!([{"start": from.to_string(), "end": to.to_string()}]) } else { json!([]) };
        axum::Json(json!({"calendars": {"primary": {"busy": busy}}})).into_response()
    }
    async fn microsoft(State(t): State<Shared>, headers: HeaderMap, uri: Uri) -> Response {
        if let Some(no) = refusal(&t, &headers) {
            return no;
        }
        assert_eq!(headers["prefer"], "outlook.timezone=\"UTC\"");
        let event = |day: i64, show_as: &str| {
            let at = |t: Timestamp| json!({"dateTime": format!("{}.0000000", t.to_string().trim_end_matches('Z')), "timeZone": "UTC"});
            json!({"start": at(noon(day)), "end": at(noon(day) + SignedDuration::from_hours(1)), "showAs": show_as, "isAllDay": false, "subject": "Salary talk"})
        };
        if uri.query().unwrap().contains("page=2") {
            return axum::Json(json!({"value": [event(5, "oof"), event(6, "workingElsewhere")]})).into_response();
        }
        assert!(uri.query().unwrap().contains("%24select=start%2Cend%2CshowAs"), "{uri}");
        let next = format!("http://{}/v1.0/me/calendarView?page=2", headers["host"].to_str().unwrap());
        axum::Json(json!({"value": [event(3, "busy"), event(4, "free")], "@odata.nextLink": next})).into_response()
    }
    use axum::routing::{get, post};
    let there = Shared::default();
    let app = axum::Router::new()
        .route("/cal.ics", get(file))
        .route("/moved/{to}", get(moved))
        .route("/token", post(token))
        .route("/calendar/v3/freeBusy", post(google))
        .route("/v1.0/me/calendarView", get(microsoft))
        .with_state(there.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (url, there)
}

/// Noon in UTC some days from now.
fn noon(days: i64) -> Timestamp {
    let day = 24 * 3600;
    Timestamp::from_second((Timestamp::now().as_second() / day + days) * day + 12 * 3600).unwrap()
}

fn file(days: &[i64]) -> String {
    let event = |d: &i64| {
        let compact = |t: Timestamp| t.to_string().replace(['-', ':'], "");
        let (start, end) = (compact(noon(*d)), compact(noon(*d) + SignedDuration::from_hours(1)));
        format!("BEGIN:VEVENT\r\nUID:{d}@there\r\nSUMMARY:Dentist\r\nLOCATION:Clinic\r\nDTSTART:{start}\r\nDTEND:{end}\r\nEND:VEVENT\r\n")
    };
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:there\r\n{}END:VCALENDAR\r\n", days.iter().map(event).collect::<String>())
}

const KEY: &str = "0123456789abcdef0123456789abcdef-test";

async fn world(name: &str, hosts: InternalHosts, stand_in: Option<String>) -> World {
    let mut settings = Settings::with_key(KEY, hosts).unwrap();
    settings.stand_in = stand_in;
    World::prepared(name, |state| state.outside = settings).await
}

fn private(address: &str) -> NewOutsideCalendar {
    NewOutsideCalendar { name: "Private life".into(), address: address.into() }
}

impl World {
    /// The taken hours in someone's own calendar, as seen by `token`.
    async fn taken(&self, token: &str, owner: i64) -> Vec<BusyEntry> {
        let client = self.client(token);
        let id = client.list_calendars().await.unwrap().into_iter().find(|c| c.owner_id == Some(owner)).unwrap().id;
        let day = |n: i64| noon(n).to_string()[..10].to_string();
        let all = client.entries(&EntriesParams { calendar_id: Some(id), ..window(&day(-20), &day(20)) }).await.unwrap();
        all.into_iter().filter_map(|e| if let Entry::Busy(b) = e { Some(b) } else { None }).collect()
    }

    async fn starts(&self, token: &str, owner: i64) -> Vec<String> {
        self.taken(token, owner).await.into_iter().map(|b| b.starts_at).collect()
    }
}

fn at(days: &[i64]) -> Vec<String> {
    days.iter().map(|d| noon(*d).to_string()).collect()
}

fn later(minutes: i64) -> Timestamp {
    Timestamp::now() + SignedDuration::from_mins(minutes)
}

#[tokio::test]
async fn hours_from_an_address_are_taken_time_and_nothing_more() {
    let (url, there) = elsewhere().await;
    *there.lock().unwrap() = There { status: 200, file: file(&[2]), ..Default::default() };
    let w = world("outside-address", InternalHosts::Allow, None).await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    mara.list_calendars().await.unwrap();
    let address = format!("{url}/moved/cal.ics");
    let added = mara.add_outside(&private(&address)).await.unwrap();
    assert_eq!((added.kind.as_str(), added.name.as_str(), added.problem.as_deref(), added.skipped), ("address", "Private life", None, 0));

    // She sees where it comes from, a colleague only that she is busy.
    let hers = w.taken(MARA, 2).await;
    assert_eq!((hers.len(), hers[0].starts_at.clone(), hers[0].outside.as_deref()), (1, noon(2).to_string(), Some("Private life")));
    let seen = w.taken(OLE, 2).await;
    assert_eq!((seen.len(), seen[0].outside.as_deref()), (1, None));
    let day = noon(2).to_string()[..10].to_string();
    let html = w.page(MARA, &format!("/week?date={day}")).await.1;
    assert!(html.contains("Belegt (Private life)") || html.contains("Busy (Private life)"), "{html}");
    let free = w.page(OLE, &format!("/free?date={day}&with_2=1")).await.1;
    let feed = ole.create_feed(seen[0].calendar_id).await.unwrap().url.unwrap();
    let (_, feed) = w.page(OLE, &feed[feed.find("/feed/").unwrap()..]).await;
    assert!(feed.contains(&noon(2).to_string().replace(['-', ':'], "")), "{feed}");
    let raw = serde_json::to_string(&seen).unwrap();
    for text in [&free, &feed, &raw] {
        for word in ["Private life", "Dentist", "Clinic", "2@there", &url] {
            assert!(!text.contains(word), "{word}");
        }
    }
    // Her own subscription doesn't bring them back to where they came from.
    let own = mara.create_feed(hers[0].calendar_id).await.unwrap().url.unwrap();
    assert!(!w.page(MARA, &own[own.find("/feed/").unwrap()..]).await.1.contains("VEVENT"));
    // The address is stored sealed, and no page or answer has it.
    let stored: String = sqlx::query_scalar("SELECT secret FROM outside_calendars").fetch_one(&w.state.pool).await.unwrap();
    assert!(stored.starts_with("v1:") && !stored.contains("cal.ics"));
    let page = w.page(MARA, "/outside").await.1;
    assert!(page.contains("Private life") && !page.contains("cal.ics"));

    // It is nobody else's business.
    assert_eq!(ole.list_outside().await.unwrap(), []);
    refused(ole.refresh_outside(added.id).await, 404, "outside calendar not found");
    refused(ole.remove_outside(added.id).await, 404, "outside calendar not found");
    refused(w.client(GUEST).list_outside().await, 403, "calendar of one's own");

    // The job looks again after an hour.
    there.lock().unwrap().file = file(&[2, 3]);
    outside::run(&w.state, later(50)).await.unwrap();
    assert_eq!(w.starts(OLE, 2).await, at(&[2]));
    outside::run(&w.state, later(70)).await.unwrap();
    assert_eq!(w.starts(OLE, 2).await, at(&[2, 3]));
    // Out of reach: what is known still counts.
    there.lock().unwrap().status = 500;
    assert_eq!(mara.refresh_outside(added.id).await.unwrap().problem.as_deref(), Some("outside-unreachable"));
    assert_eq!(w.starts(OLE, 2).await, at(&[2, 3]));
    *there.lock().unwrap() = There { status: 200, file: file(&[]), ..Default::default() };
    outside::run(&w.state, later(6)).await.unwrap();
    assert_eq!((w.starts(OLE, 2).await, mara.list_outside().await.unwrap()[0].problem.clone()), (at(&[]), None));

    there.lock().unwrap().file = file(&[4]);
    mara.refresh_outside(added.id).await.unwrap();
    assert_eq!(w.starts(OLE, 2).await, at(&[4]));
    mara.remove_outside(added.id).await.unwrap();
    assert_eq!(w.starts(OLE, 2).await, at(&[]));
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM outside_times").fetch_one(&w.state.pool).await.unwrap();
    assert_eq!(left, 0);

    // An account that is gone takes its calendars along.
    mara.add_outside(&private(&address)).await.unwrap();
    w.post.lock().unwrap().no_person = Some((503, "later"));
    outside::run(&w.state, later(70)).await.unwrap();
    assert_eq!(mara.list_outside().await.unwrap().len(), 1, "tiny-auth is only out of reach");
    w.post.lock().unwrap().no_person = Some((404, "user not found"));
    outside::run(&w.state, later(200)).await.unwrap();
    assert_eq!(mara.list_outside().await.unwrap(), []);
}

#[tokio::test]
async fn an_address_has_to_lead_to_a_calendar_out_there() {
    let (url, there) = elsewhere().await;
    *there.lock().unwrap() = There { status: 200, file: "<html>Sign in</html>".into(), ..Default::default() };
    let w = world("outside-refused", InternalHosts::Allow, None).await;
    let mara = w.client(MARA);
    refused(mara.add_outside(&private(&format!("{url}/cal.ics"))).await, 400, "outside-no-calendar");
    refused(mara.add_outside(&private(&format!("{url}/nothing"))).await, 400, "outside-gone");
    refused(mara.add_outside(&private("ftp://example.com/a.ics")).await, 400, "outside-address-invalid");
    refused(mara.add_outside(&NewOutsideCalendar { name: " ".into(), ..private(&url) }).await, 400, "calendar-name-required");
    // Our own subscriptions would go round in circles.
    let own = format!("{}/feed/x.ics", tiny_calendar::public_url());
    refused(mara.add_outside(&private(&own)).await, 400, "outside-own");
    there.lock().unwrap().file = file(&[1]);
    for _ in 0..MAX_OUTSIDE {
        mara.add_outside(&private(&format!("{url}/cal.ics"))).await.unwrap();
    }
    refused(mara.add_outside(&private(&format!("{url}/cal.ics"))).await, 400, "outside-too-many");

    // The form keeps what was typed and says what is wrong.
    let w = world("outside-internal", InternalHosts::Refuse, None).await;
    let form = [("name", "Private life"), ("address", "https://169.254.169.254/latest")];
    let (status, html) = w.send(MARA, "/outside", &form).await;
    assert_eq!(status, 422);
    assert!(html.contains("169.254.169.254/latest") && html.contains("role=\"alert\""), "{html}");
    for internal in ["https://127.0.0.1/a.ics", "webcal://localhost/a.ics", "https://[::1]/a.ics", "https://10.0.0.1/a.ics"] {
        refused(w.client(MARA).add_outside(&private(internal)).await, 400, "outside-internal");
    }
    refused(w.client(MARA).add_outside(&private("http://example.com/a.ics")).await, 400, "outside-address-invalid");
    assert_eq!(w.client(MARA).list_outside().await.unwrap(), []);

    // Without a key there is nowhere to keep it.
    let w = World::start("outside-no-key").await;
    refused(w.client(MARA).add_outside(&private("https://example.com/a.ics")).await, 400, "outside-no-key");
    assert!(w.page(MARA, "/outside").await.1.contains("TINY_CALENDAR_SECRET_KEY"));
}

fn switch(ids: &[&str]) {
    let ids = ids.iter().map(|id| id.to_string()).collect();
    tiny_core::org::set(Some(tiny_core::org::OrgDefaults::parse("en", "UTC", "EUR").with_integrations(ids)));
}

impl World {
    async fn state_of(&self, id: &str) -> String {
        let r = http().get(format!("{}/api/v1/integrations/{id}", self.base)).bearer_auth(STACK).send().await.unwrap();
        r.json::<Value>().await.unwrap()["state"].as_str().unwrap().to_string()
    }

    /// Off to the provider: the address, and the state in it.
    async fn connect(&self, token: &str, kind: &str) -> (String, String) {
        let (status, to) = self.send(token, &format!("/outside/connect/{kind}"), &[]).await;
        assert_eq!(status, 303, "{to}");
        let state = to.split("&state=").nth(1).unwrap().split('&').next().unwrap().to_string();
        (to, state)
    }

    async fn back(&self, token: &str, state: &str) -> String {
        let r = http().get(format!("{}/outside/callback?code=abc&state={state}", self.base)).bearer_auth(token).send().await.unwrap();
        r.headers().get("location").map(|l| l.to_str().unwrap().to_string()).unwrap_or_default()
    }
}

/// One test, since the switches of the integrations are shared.
#[tokio::test]
async fn an_account_is_connected_by_signing_in_there() {
    let (url, there) = elsewhere().await;
    let w = world("outside-accounts", InternalHosts::Refuse, Some(url)).await;
    let mara = w.client(MARA);
    mara.list_calendars().await.unwrap();
    assert_eq!(w.state_of("google_calendar").await, "off");
    switch(&["google_calendar", "microsoft_calendar"]);
    assert_eq!(w.state_of("google_calendar").await, "setup");
    assert_eq!(w.send(MARA, "/outside/connect/google", &[]).await.0, 404, "not set up");

    // Only admins set it up, and the secret doesn't come back.
    let form = [("client_id", "our-app"), ("client_secret", "app-secret"), ("tenant", "")];
    assert_eq!(w.page(MARA, "/settings/google").await.0, 403);
    assert_eq!(w.send(MARA, "/settings/google", &form).await.0, 403);
    assert_eq!(w.send(ADMIN, "/settings/google", &[("client_id", "our-app")]).await.0, 422);
    assert_eq!(w.send(ADMIN, "/settings/microsoft", &[form[0], form[1], ("tenant", "a/b")]).await.0, 422);
    for kind in ["google", "microsoft"] {
        assert_eq!(w.send(ADMIN, &format!("/settings/{kind}"), &form).await.1, format!("/settings/{kind}?done=1"));
    }
    assert_eq!(w.send(ADMIN, "/settings/google", &[("client_id", "our-app")]).await.0, 303, "keeps the secret");
    assert!(!w.page(ADMIN, "/settings/google").await.1.contains("app-secret"));
    assert_eq!(w.state_of("google_calendar").await, "on");

    // Google: hours only, in one piece where our questions cut them.
    let (to, state) = w.connect(MARA, "google").await;
    assert!(to.starts_with("https://accounts.google.com/") && to.contains("calendar.freebusy%20openid"), "{to}");
    assert_eq!(w.back(OLE, &state).await, "/outside?error=outside-state-invalid", "someone else's");
    let (_, state) = w.connect(MARA, "google").await;
    assert_eq!(w.back(MARA, &state).await, "/outside?done=1#connected");
    assert_eq!(w.back(MARA, &state).await, "/outside?error=outside-state-invalid", "only once");
    let list = mara.list_outside().await.unwrap();
    assert_eq!((list[0].name.as_str(), list[0].problem.as_deref()), ("mara@elsewhere.example", None));
    let taken = w.taken(OLE, 2).await;
    assert_eq!(
        (taken.len(), &taken[0].starts_at, &taken[0].ends_at),
        (1, &noon(1).to_string(), &(noon(1) + SignedDuration::from_hours(2)).to_string())
    );

    // Each refresh hands out another token, and the next uses that one.
    outside::run(&w.state, later(16)).await.unwrap();
    outside::run(&w.state, later(32)).await.unwrap();
    let asked = there.lock().unwrap().asked.clone();
    assert!(asked.last().unwrap().contains("refresh_token=long-lived-3"), "{asked:?}");
    let stored: Vec<(String, String)> = tiny_calendar::db::sealed(&w.state.pool).await.unwrap();
    assert!(stored.iter().all(|(_, s)| s.starts_with("v1:") && !s.contains("long-lived")));
    outside::startup_check(&w.state).await.unwrap();
    let other = Settings::with_key("another-key-0123456789abcdef01234567", InternalHosts::Refuse).unwrap();
    assert!(outside::startup_check(&tiny_calendar::AppState { outside: other, ..w.state.clone() }).await.is_err());

    // Asked too often is a pause; signed out is the person's turn.
    there.lock().unwrap().refuse = Some((403, "{\"error\":{\"errors\":[{\"domain\":\"usageLimits\"}]}}"));
    assert_eq!(mara.refresh_outside(list[0].id).await.unwrap().problem.as_deref(), Some("outside-unreachable"));
    there.lock().unwrap().refuse = Some((403, "{\"error\":{\"status\":\"PERMISSION_DENIED\"}}"));
    assert_eq!(mara.refresh_outside(list[0].id).await.unwrap().problem.as_deref(), Some("outside-denied"));
    there.lock().unwrap().refuse = None;
    there.lock().unwrap().signed_out = true;
    assert_eq!(mara.refresh_outside(list[0].id).await.unwrap().problem.as_deref(), Some("outside-signed-out"));
    assert_eq!(w.starts(OLE, 2).await, at(&[1]));
    assert!(w.page(MARA, "/outside").await.1.contains("/outside/connect/google\" class=\"inline-form\""));
    there.lock().unwrap().signed_out = false;
    let (_, state) = w.connect(MARA, "google").await;
    w.back(MARA, &state).await;
    let again = mara.list_outside().await.unwrap();
    assert_eq!((again.len(), again[0].id, again[0].problem.as_deref()), (1, list[0].id, None), "the same one");

    // Microsoft, over two pages and without what is free.
    let (to, state) = w.connect(MARA, "microsoft").await;
    assert!(to.starts_with("https://login.microsoftonline.com/organizations/") && to.contains("Calendars.ReadBasic"), "{to}");
    w.back(MARA, &state).await;
    assert_eq!(w.starts(OLE, 2).await, at(&[1, 3, 5]));

    // Declined there.
    let r = http().get(format!("{}/outside/callback?error=access_denied", w.base)).bearer_auth(MARA).send().await.unwrap();
    assert_eq!(r.headers()["location"], "/outside?error=outside-cancelled");
    assert!(!w.page(MARA, "/outside?error=%3Cscript%3Ex").await.1.contains("script&gt;x"), "only our own words");

    // Switched off, an account neither counts nor is asked.
    switch(&["google_calendar"]);
    assert_eq!(w.starts(OLE, 2).await, at(&[1]));
    let before = there.lock().unwrap().refreshed;
    outside::run(&w.state, later(20)).await.unwrap();
    assert_eq!(there.lock().unwrap().refreshed, before + 1);
    switch(&[]);
}
