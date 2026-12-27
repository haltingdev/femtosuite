//! The calendar and the rest of the suite (ADR 94): dates of other apps
//! in the week and the month, events linked with their records, and events
//! in the search. The other apps are faked; what each of them answers to
//! whom is tested there.

#[expect(dead_code, reason = "the other tests use the rest")]
mod common;

use std::sync::{Arc, Mutex};

use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use common::*;
use serde_json::{json, Value};
use tiny_calendar_client::api::*;
use tiny_core::config::SuiteApp;
use tiny_core::search::SearchParams;

/// What the other apps were asked: app, path with its query, token.
type Asked = Arc<Mutex<Vec<(&'static str, String, String)>>>;

/// An app that answers everyone but guests, whom only projects lets in.
async fn fake(id: &'static str, asked: Asked) -> SuiteApp {
    let answer = move |uri: Uri, headers: HeaderMap| {
        let asked = asked.clone();
        async move { reply(id, &uri, &headers, &asked) }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, axum::Router::new().fallback(answer)).await });
    app(id, url)
}

fn app(id: &'static str, url: String) -> SuiteApp {
    let name = match id {
        "crm" => "CRM",
        "projects" => "Projects",
        "orders" => "Orders",
        _ => "Time",
    };
    SuiteApp { id, name, url, public_url: format!("https://{id}.test"), icon: "i-file" }
}

fn reply(id: &'static str, uri: &Uri, headers: &HeaderMap, asked: &Asked) -> Response {
    let path = uri.path();
    if path == "/api/v1/health" {
        return "{}".into_response();
    }
    let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ").to_string();
    asked.lock().unwrap().push((id, uri.to_string(), token.clone()));
    if id != "projects" && token == GUEST {
        return StatusCode::FORBIDDEN.into_response();
    }
    let date = |kind: &str, date: &str, title: &str| json!({"kind": kind, "date": date, "title": title});
    let at = "2026-01-01T00:00:00Z";
    let body: Value = match (id, path) {
        ("time", "/api/v1/dates") => json!({"app": "time", "dates": [
            date("holiday", "2026-06-04", "Corpus Christi"),
            {"kind": "shift", "date": "2026-06-03", "title": "08:00–16:00 · Bar", "path": "/roster?week=2026-W23"},
            date("absence", "2026-06-04", "Ole"),
            {"kind": "absence", "date": "2026-06-05", "title": "Mara", "half_day": true},
        ]}),
        ("projects", "/api/v1/dates") => json!({"app": "projects", "dates": [
            {"kind": "task", "date": "2026-06-02", "title": "Print <posters>", "path": "/tasks/5/edit"},
            // Not theirs to say.
            date("absence", "2026-06-02", "Smuggled"),
        ]}),
        ("orders", "/api/v1/dates") => json!({"app": "orders", "dates": [
            {"kind": "invoice", "date": "2026-06-02", "title": "RE-1 · Acme", "path": "/invoices/9"},
            {"kind": "invoice", "date": "2026-06-03", "title": "RE-2", "path": "https://elsewhere.test/"},
        ]}),
        ("projects", "/api/v1/projects") => {
            json!([{"id": 7, "name": "Website", "description": "", "status": "active", "created_at": at}])
        }
        ("crm", "/api/v1/deals") => {
            json!([{"id": 4, "contact_id": 12, "title": "Relaunch", "value_cents": 1, "currency": "EUR", "stage": "lead", "created_at": at}])
        }
        ("crm" | "projects", "/api/v1/search") => {
            let hit = |kind: &str, id: i64, title: &str| json!({"kind": kind, "id": id, "title": title, "title_parts": [], "snippet": [], "path": "/"});
            let all = match id {
                "crm" => vec![hit("contact", 12, "Anna Lindqvist"), hit("deal", 4, "Relaunch")],
                _ => vec![hit("project", 7, "Website")],
            };
            json!({"app": id, "hits": all})
        }
        ("crm", "/api/v1/contacts") => json!([{"id": 12, "company_id": 1, "company_name": "Acme", "name": "Anna Lindqvist",
            "email": "", "phone": "", "notes": "", "created_at": at}]),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    axum::Json(body).into_response()
}

/// All four apps, and what they were asked.
async fn suite(name: &str) -> (World, Asked) {
    let asked = Asked::default();
    let mut apps = Vec::new();
    for id in ["crm", "projects", "orders", "time"] {
        apps.push(fake(id, asked.clone()).await);
    }
    (World::among(name, apps).await, asked)
}

fn target(text: &str) -> LinkTarget {
    LinkTarget { target: text.into() }
}

/// The part of the page for a day in the month or the week.
fn day<'a>(page: &'a str, long: &str) -> &'a str {
    let from = page.find(&format!("{long}</span>")).unwrap_or_else(|| panic!("no {long}: {page}"));
    let rest = &page[from..];
    &rest[..rest.find("</section>").unwrap()]
}

#[tokio::test]
async fn the_suites_dates_stand_next_to_the_events() {
    let (w, asked) = suite("dates").await;
    for view in ["week", "month"] {
        let (status, page) = w.page(MARA, &format!("/{view}?date=2026-06-02")).await;
        assert_eq!(status, 200);
        let tuesday = day(&page, "Tuesday, 2 June 2026");
        assert!(tuesday.contains("href=\"https://projects.test/tasks/5/edit\"") && tuesday.contains("Print &lt;posters&gt;"), "{tuesday}");
        assert!(tuesday.contains("href=\"https://orders.test/invoices/9\""), "{tuesday}");
        let thursday = day(&page, "Thursday, 4 June 2026");
        assert!(thursday.find("Corpus Christi").unwrap() < thursday.find("Ole is away").unwrap(), "{thursday}");
        let wednesday = day(&page, "Wednesday, 3 June 2026");
        assert!(
            wednesday.contains("href=\"https://time.test/roster?week=2026-W23\"") && wednesday.contains("08:00–16:00 · Bar"),
            "{wednesday}"
        );
        assert!(day(&page, "Friday, 5 June 2026").contains("Mara is away for half the day"));
        assert!(!page.contains("Smuggled") && !page.contains("elsewhere.test"), "an app speaks for itself only");
        assert!(!page.contains("Some dates are missing") && !page.contains("There is nothing"), "{page}");
    }
    // Asked as the person, for the days on the page.
    let first = asked.lock().unwrap().clone();
    assert!(first.iter().all(|(_, _, token)| token == MARA), "{first:?}");
    let paths = |app: &str| first.iter().filter(|a| a.0 == app).map(|a| a.1.clone()).collect::<Vec<_>>();
    let query = |from: &str, to: &str| format!("/api/v1/dates?from={from}&to={to}&lang=en");
    assert_eq!(paths("time"), [query("2026-06-01", "2026-06-07"), query("2026-06-01", "2026-07-05")], "one question for three layers");

    // Switched off, an app isn't even asked, and it stays that way.
    let own = w.client(MARA).list_calendars().await.unwrap()[0].id;
    let form = [(format!("cal_{own}"), "1"), ("layer_absence".into(), "1"), ("view".into(), "week"), ("date".into(), "2026-06-02")];
    let form: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(w.send(MARA, "/shown", &form).await.0, 303);
    asked.lock().unwrap().clear();
    let (_, page) = w.page(MARA, "/week?date=2026-06-02").await;
    assert!(page.contains("Ole is away") && !page.contains("Corpus Christi") && !page.contains("posters"), "{page}");
    assert!(page.contains("name=\"layer_task\" value=\"1\" data-submit-on-change>"), "{page}");
    assert_eq!(asked.lock().unwrap().iter().map(|a| a.0).collect::<Vec<_>>(), ["time"]);
    assert!(w.page(OLE, "/week?date=2026-06-02").await.1.contains("Corpus Christi"), "each for themselves");

    // Guests get what is due in their projects; the other apps are closed
    // to them, so they aren't asked, offered, or missing.
    asked.lock().unwrap().clear();
    let (_, page) = w.page(GUEST, "/week?date=2026-06-02").await;
    assert!(page.contains("posters") && !page.contains("is away") && !page.contains("layer_invoice"), "{page}");
    assert_eq!(asked.lock().unwrap().iter().map(|a| a.0).collect::<Vec<_>>(), ["projects"]);
    assert!(!page.contains("Some dates are missing"), "{page}");
}

#[tokio::test]
async fn a_full_day_in_the_month_says_how_much_more_there_is() {
    let (w, _) = suite("full").await;
    for hour in 9..13 {
        w.client(MARA)
            .create_event(&own(fields(&format!("Talk {hour}"), &format!("2026-06-02T{hour:02}:00"), &format!("2026-06-02T{hour:02}:30"))))
            .await
            .unwrap();
    }
    // Four events and two dates; the events go first.
    let (_, page) = w.page(MARA, "/month?date=2026-06-02").await;
    let tuesday = day(&page, "Tuesday, 2 June 2026");
    assert!(tuesday.contains("Talk 12") && !tuesday.contains("posters") && tuesday.contains("2 more"), "{tuesday}");
    // Two dates above and the four below fit into no more places either.
    for hour in 9..13 {
        let e = fields(&format!("Walk {hour}"), &format!("2026-06-04T{hour:02}:00"), &format!("2026-06-04T{hour:02}:30"));
        w.client(MARA).create_event(&own(e)).await.unwrap();
    }
    let (_, page) = w.page(MARA, "/month?date=2026-06-02").await;
    let thursday = day(&page, "Thursday, 4 June 2026");
    assert!(thursday.contains("Ole is away") && thursday.contains("Walk 10") && !thursday.contains("Walk 11"), "{thursday}");
    assert!(thursday.contains("2 more"), "{thursday}");
}

#[tokio::test]
async fn an_app_that_is_down_is_named() {
    let asked = Asked::default();
    let apps = vec![
        fake("projects", asked.clone()).await,
        app("orders", "http://127.0.0.1:1".into()),
        app("crm", "http://127.0.0.1:1".into()),
        fake("time", asked).await,
    ];
    let w = World::among("down", apps).await;
    let event = own(fields("Kick-off", "2026-06-02T09:00", "2026-06-02T10:00"));
    let links = vec!["crm:contact:12".into(), "projects:project:7".into(), "projects:project:8".into()];
    let id = w.client(MARA).create_event(&NewEvent { links, ..event }).await.unwrap().id;
    let (status, page) = w.page(MARA, "/week?date=2026-06-02").await;
    assert_eq!(status, 200);
    assert!(page.contains("there is no answer at the moment from Orders."), "{page}");
    assert!(page.contains("posters") && page.contains("Kick-off"), "the rest is there: {page}");

    // A linked record without an answer keeps its number and its way.
    let (_, page) = w.page(MARA, &format!("/events/{id}")).await;
    assert!(page.contains("<a href=\"https://crm.test/contacts/12\">#12</a>"), "{page}");
    assert!(page.contains("<a href=\"https://projects.test/projects/7\">Website</a>"), "{page}");
    assert!(page.contains("<a href=\"https://projects.test/projects/8\">#8</a>"), "gone or hidden: {page}");
}

#[tokio::test]
async fn events_are_linked_with_records() {
    let (w, asked) = suite("links").await;
    let mara = w.client(MARA);

    // From the page of a contact: chosen already, and changeable.
    let (_, page) = w.page(MARA, "/events/new?link=crm:contact:12&date=2026-06-02").await;
    assert!(page.contains("value=\"crm:contact:12\" checked> <span>Anna Lindqvist (Acme)"), "{page}");
    let form = [
        ("title", "Call"),
        ("start_date", "2026-06-02"),
        ("start_time", "09:00"),
        ("end_date", "2026-06-02"),
        ("end_time", "10:00"),
        ("zone", "Europe/Berlin"),
        ("repeat", "weekly"),
        ("every", "1"),
        ("link", "crm:contact:12"),
    ];
    assert_eq!(w.send(MARA, "/events", &form).await.0, 303);
    let event = mara.get_event(1).await.unwrap();
    assert_eq!(event.links, ["crm:contact:12"]);

    // On its page: one more, by hand, and away again.
    let link = |target: &'static str, remove: &'static str| [("target", target), ("remove", remove), ("view", "month")];
    let (status, to) = w.send(MARA, "/events/1/link", &link("crm:deal:4", "")).await;
    assert_eq!((status, to.as_str()), (303, "/events/1?view=month"));
    let (_, page) = w.page(MARA, "/events/1").await;
    assert!(page.contains("<a href=\"https://crm.test/deals/4/edit\">Relaunch</a>"), "{page}");
    assert!(!page.contains("projects:project:7"), "nothing is offered unasked: {page}");
    // Typing asks for a part of the page; without a script it is the page.
    for path in ["/records?event=1&q=we", "/events/1?q=we"] {
        let (_, found) = w.page(MARA, path).await;
        assert!(found.contains("name=\"target\" value=\"projects:project:7\" required> Website"), "{found}");
        assert!(!found.contains("type=\"radio\" name=\"target\" value=\"crm:"), "both are linked already: {found}");
    }
    assert!(asked.lock().unwrap().iter().any(|a| a.1 == "/api/v1/search?q=we&limit=20&kinds=contact,deal" && a.2 == MARA));
    assert!(!w.page(MARA, "/records?event=1&q=w").await.1.contains("radio"), "one letter is too little");
    assert_eq!(w.page(OLE, "/records?event=1&q=we").await.0, 404);
    // For a new event, what was chosen stays chosen.
    let (_, found) = w.page(MARA, "/records?q=we&link=crm:deal:4").await;
    assert!(found.contains("name=\"link\" value=\"crm:deal:4\" checked"), "{found}");
    assert!(found.contains("name=\"link\" value=\"crm:contact:12\"> Anna Lindqvist (Acme)"), "{found}");
    assert_eq!(found.matches("crm:deal:4").count(), 1, "{found}");
    let (status, page) = w.send(MARA, "/events/1/link", &link("orders:invoice:9", "")).await;
    assert!(
        status == 422 && page.contains("“orders:invoice:9” isn&#x27;t a contact") | page.contains("isn't a contact"),
        "{status} {page}"
    );
    assert_eq!(w.send(MARA, "/events/1/link", &link("crm:deal:4", "1")).await.0, 303);
    assert_eq!(mara.get_event(1).await.unwrap().links, ["crm:contact:12"]);

    // A series that is cut in two stays linked in both parts.
    let etag = mara.get_event(1).await.unwrap().etag;
    assert_eq!(etag, event.etag, "a link is no change of the event");
    let later = weekly("Call later", "2026-06-16T11:00", "2026-06-16T12:00");
    let after = mara.update_event(1, &change(SCOPE_FOLLOWING, Some("2026-06-16T09:00:00"), later)).await.unwrap();
    assert_eq!(after.links, ["crm:contact:12"]);

    // Limits, and what isn't a record.
    for bad in ["crm:contact:0", "crm:contact", "crm:contact:1:2", "crm:ticket:1", "wiki:contact:1", ""] {
        refused(mara.add_link(1, &target(bad)).await, 400, "link-target-invalid");
    }
    for id in 100..119 {
        mara.add_link(1, &target(&format!("projects:project:{id}"))).await.unwrap();
    }
    mara.add_link(1, &target("projects:project:100")).await.unwrap();
    refused(mara.add_link(1, &target("projects:project:200")).await, 400, "links-too-many");
    assert_eq!(mara.get_event(1).await.unwrap().links.len(), 20);
}

#[tokio::test]
async fn a_record_shows_only_events_its_reader_may_read() {
    let (w, _) = suite("linked").await;
    let (mara, ole, guest) = (w.client(MARA), w.client(OLE), w.client(GUEST));
    let contact = target("crm:contact:12");
    let linked = |event: EventFields| NewEvent { links: vec![contact.target.clone()], ..own(event) };
    let titles = |l: LinkedEvents| l.events.into_iter().map(|e| e.title).collect::<Vec<_>>();

    mara.create_event(&linked(fields("Long ago", "2020-01-01T09:00", "2020-01-01T10:00"))).await.unwrap();
    mara.create_event(&linked(fields("Yesterday's talk", "2025-01-01T09:00", "2025-01-01T10:00"))).await.unwrap();
    mara.create_event(&linked(fields("Far off", "2090-01-01T09:00", "2090-01-01T10:00"))).await.unwrap();
    let call = mara.create_event(&linked(weekly("Weekly call", "2026-01-05T09:00", "2026-01-05T10:00"))).await.unwrap();
    mara.create_event(&own(fields("Something else", "2090-01-01T09:00", "2090-01-01T10:00"))).await.unwrap();

    // The next first, then what is over, the last first.
    let mine = mara.linked(&contact).await.unwrap();
    assert!(mine.can_add);
    let next = mine.events[0].clone();
    assert!(next.repeating && !next.over && next.starts_at.as_str() > "2026-12", "the next occurrence, not the first: {next:?}");
    assert!(next.path.starts_with(&format!("/events/{}?occurrence=20", call.id)), "to that date: {}", next.path);
    assert_eq!(titles(mine), ["Weekly call", "Far off", "Yesterday's talk", "Long ago"]);

    // Colleagues who only see that she is busy learn nothing.
    assert!(titles(ole.linked(&contact).await.unwrap()).is_empty());
    refused(ole.add_link(call.id, &contact).await, 404, "event not found");
    mara.set_calendar_access(call.calendar_id, &CalendarAccess { share: Some("read".into()), group_ids: None }).await.unwrap();
    assert_eq!(titles(ole.linked(&contact).await.unwrap()).len(), 4);
    refused(ole.remove_link(call.id, &contact).await, 403, "edit access");
    mara.update_event(
        call.id,
        &change(SCOPE_ALL, None, EventFields { private: true, ..weekly("Weekly call", "2026-01-05T09:00", "2026-01-05T10:00") }),
    )
    .await
    .unwrap();
    assert!(!titles(ole.linked(&contact).await.unwrap()).contains(&"Weekly call".to_string()));

    // A guest has no calendar here, and doesn't see the CRM's records on an
    // event shared with them.
    assert_eq!(guest.linked(&contact).await.unwrap(), LinkedEvents::default());
    let team = NewCalendar { name: "Team".into(), color: None, group_ids: vec![10] };
    let team = mara.create_calendar(&team).await.unwrap();
    let shared = NewEvent {
        calendar_id: Some(team.id),
        links: vec!["crm:contact:12".into(), "projects:project:7".into()],
        event: fields("With guests", "2090-01-01T09:00", "2090-01-01T10:00"),
        ..Default::default()
    };
    let shared = mara.create_event(&shared).await.unwrap();
    let (_, page) = w.page(GUEST, &format!("/events/{}", shared.id)).await;
    assert!(page.contains(">Website</a>") && !page.contains("crm.test") && !page.contains("Anna"), "{page}");

    // Nothing from the trash, and it comes back with its links.
    mara.delete_event(call.id, &Target::default()).await.unwrap();
    assert!(!titles(mara.linked(&contact).await.unwrap()).contains(&"Weekly call".to_string()));
    assert_eq!(mara.restore_event(call.id).await.unwrap().links, ["crm:contact:12"]);
}

#[tokio::test]
async fn the_search_finds_what_someone_may_read() {
    let (w, _) = suite("search").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let find = |who: &str, q: &str| {
        let (client, q) = (w.client(who), q.to_string());
        async move {
            let answer = client.search(&SearchParams { q, ..Default::default() }).await.unwrap();
            assert_eq!(answer.app, "calendar");
            answer.hits.into_iter().map(|h| h.title).collect::<Vec<_>>()
        }
    };
    let event = mara.create_event(&own(weekly("Jour fixe", "2026-06-01T09:00", "2026-06-01T10:00"))).await.unwrap();
    let one = EventFields { location: "Café Zürich".into(), ..fields("Farewell party", "2026-06-08T09:00", "2026-06-08T10:00") };
    mara.update_event(event.id, &change(SCOPE_ONE, Some("2026-06-08T09:00:00"), one)).await.unwrap();

    // By title, place, notes, and what differs in one occurrence.
    for q in ["jour", "room", "bring notes", "farewell", "zurich"] {
        assert_eq!(find(MARA, q).await, ["Jour fixe"], "{q}");
        for other in [OLE, ADMIN, GUEST, STACK] {
            assert!(find(other, q).await.is_empty(), "{q}: only that she is busy");
        }
    }
    let hit = mara.search(&SearchParams { q: "jour".into(), ..Default::default() }).await.unwrap().hits.remove(0);
    assert_eq!(hit.kind, "event");
    assert!(hit.path.starts_with(&format!("/events/{}?occurrence=20", event.id)), "to its next date: {}", hit.path);
    let (status, page) = w.page(MARA, &hit.path).await;
    assert!(status == 200 && page.contains("name=\"occurrence\" value=\"20"), "{page}");
    assert!(!hit.snippet[0].text.is_empty(), "says when it is");

    // Shared, a private one still isn't found, nor does it take a place.
    mara.set_calendar_access(event.calendar_id, &CalendarAccess { share: Some("read".into()), group_ids: None }).await.unwrap();
    for i in 0..5 {
        let secret = EventFields { private: true, ..fields(&format!("Jour {i}"), "2026-06-03T09:00", "2026-06-03T10:00") };
        mara.create_event(&own(secret)).await.unwrap();
    }
    let few = ole.search(&SearchParams { q: "jour".into(), limit: Some(1), ..Default::default() }).await.unwrap();
    assert_eq!(few.hits.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Jour fixe"]);
    assert_eq!(find(MARA, "jour").await.len(), 6);

    // As it is now, not as it was; and not from the trash.
    mara.update_event(event.id, &change(SCOPE_ALL, None, weekly("Stand-up", "2026-06-01T09:00", "2026-06-01T10:00"))).await.unwrap();
    assert_eq!(find(OLE, "jour").await, [""; 0]);
    assert_eq!(find(OLE, "stand").await, ["Stand-up"]);
    mara.delete_event(event.id, &Target::default()).await.unwrap();
    assert!(find(MARA, "stand").await.is_empty());
    mara.restore_event(event.id).await.unwrap();
    assert_eq!(find(MARA, "stand").await, ["Stand-up"]);

    // Gone for good, nothing of it is left in the index.
    mara.delete_event(event.id, &Target::default()).await.unwrap();
    let later = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(40 * 24);
    tiny_calendar::service::purge(&w.state, later).await.unwrap();
    let left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM search_index WHERE record_id = ?1").bind(event.id).fetch_one(&w.state.pool).await.unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn events_from_before_the_search_are_filled_in() {
    let (w, _) = suite("fill").await;
    let mara = w.client(MARA);
    let id = mara.create_event(&own(fields("Old", "2026-06-01T09:00", "2026-06-01T10:00"))).await.unwrap().id;
    let broken = mara.create_event(&own(fields("Broken", "2026-06-01T09:00", "2026-06-01T10:00"))).await.unwrap().id;
    let before = mara.get_event(id).await.unwrap();
    // As they were when the search came.
    let pool = &w.state.pool;
    sqlx::query("UPDATE events SET search_text = ''").execute(pool).await.unwrap();
    sqlx::query("UPDATE events SET source = 'x' WHERE id = ?1").bind(broken).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO search_to_fill SELECT id FROM events").execute(pool).await.unwrap();
    let find = || async { mara.search(&SearchParams { q: "notes".into(), ..Default::default() }).await.unwrap().hits.len() };
    assert_eq!(find().await, 0);

    tiny_calendar::service::fill_search(&w.state).await.unwrap();
    assert_eq!(find().await, 1);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM search_to_fill").fetch_one(pool).await.unwrap();
    assert_eq!(left, 0, "one that can't be read doesn't hold up the rest");
    assert_eq!(mara.get_event(id).await.unwrap().etag, before.etag, "no change of the event");
}
