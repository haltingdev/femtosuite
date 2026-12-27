//! Booking pages (ADR 96): someone outside takes a free time and learns
//! nothing else, nobody gets a time that is taken, and the page is no way
//! to send mail to strangers.

#[expect(dead_code, reason = "the other tests use the rest")]
mod common;

use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use common::*;
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, ToSpan};
use serde_json::{json, Value};
use tiny_calendar_client::api::*;
use tiny_core::config::SuiteApp;

/// Stands in for tiny-crm and tiny-time.
#[derive(Default)]
struct There {
    /// Address, subject and text.
    mails: Vec<(String, String, String)>,
    contacts: Vec<Value>,
    down: bool,
    days_off: Vec<String>,
}

type Shared = Arc<Mutex<There>>;

async fn suite() -> (Vec<SuiteApp>, Shared) {
    async fn senders() -> axum::Json<Value> {
        axum::Json(json!([{"id": 7, "name": "Office", "address": "office@example.com", "ready": true}]))
    }
    async fn send(State(t): State<Shared>, axum::Json(m): axum::Json<Value>) -> axum::Json<Value> {
        let text = |v: &Value| v.as_str().unwrap().to_string();
        t.lock().unwrap().mails.push((text(&m["to"][0]), text(&m["subject"]), text(&m["body"])));
        axum::Json(json!({"message_id": "1@example.com", "from": "office@example.com"}))
    }
    async fn find(State(t): State<Shared>, Query(q): Query<Value>) -> Response {
        let t = t.lock().unwrap();
        if t.down {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        let found: Vec<_> = t.contacts.iter().filter(|c| q["email"].is_null() || c["email"] == q["email"]).cloned().collect();
        axum::Json(found).into_response()
    }
    async fn create(State(t): State<Shared>, axum::Json(mut c): axum::Json<Value>) -> axum::Json<Value> {
        let mut t = t.lock().unwrap();
        c["id"] = json!(t.contacts.len() + 40);
        c["created_at"] = json!("2026-01-01T00:00:00Z");
        c["updated_at"] = json!("2026-01-01T00:00:00Z");
        t.contacts.push(c.clone());
        axum::Json(c)
    }
    async fn off(State(t): State<Shared>, Path(user): Path<i64>) -> axum::Json<Value> {
        assert_eq!(user, 2);
        axum::Json(json!({"days": t.lock().unwrap().days_off}))
    }
    async fn health() -> axum::Json<Value> {
        axum::Json(json!({"status": "ok"}))
    }
    let there = Shared::default();
    let app = axum::Router::new()
        .route("/api/v1/health", axum::routing::get(health))
        .route("/api/v1/mailboxes/senders", axum::routing::get(senders))
        .route("/api/v1/mailboxes/{id}/send", axum::routing::post(send))
        .route("/api/v1/contacts", axum::routing::get(find).post(create))
        .route("/api/v1/days-off/{user}", axum::routing::get(off))
        .with_state(there.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let one = |id, name| SuiteApp { id, name, public_url: url.clone(), url: url.clone(), icon: "i-file" };
    (vec![one("crm", "CRM"), one("time", "Time")], there)
}

/// The next Monday that is at least a week away.
fn monday() -> Date {
    let day = tiny_core::fmt::parse_time_zone("Europe/Berlin").unwrap().to_datetime(Timestamp::now()).date();
    let to_monday = 7 - i64::from(day.weekday().to_monday_zero_offset());
    day.saturating_add((to_monday + 7).days())
}

/// An hour of that Monday in Berlin.
fn at(clock: &str) -> String {
    let local = format!("{}T{clock}", monday()).parse::<jiff::civil::DateTime>().unwrap();
    tiny_core::fmt::parse_time_zone("Europe/Berlin").unwrap().to_timestamp(local).unwrap().to_string()
}

fn call() -> BookingPage {
    BookingPage {
        enabled: true,
        slug: "mara".into(),
        title: "First call".into(),
        intro: "We get to know each other.".into(),
        location: "https://meet.example.com/mara".into(),
        minutes: 30,
        notice_hours: 24,
        days_ahead: 30,
        make_contact: true,
        hours: vec![BookingHours { weekday: 1, starts: "09:00".into(), ends: "11:00".into() }],
        ..Default::default()
    }
}

/// The answer to a request without signing in, each from an address of its
/// own unless one is given.
async fn visit(w: &World, path: &str, form: Option<&[(&str, &str)]>, client: Option<&str>) -> (u16, String) {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let client = client.map_or_else(|| format!("198.51.{}.{}", n / 250, n % 250), str::to_string);
    let url = format!("{}{path}", w.base);
    let req = match form {
        Some(form) => http().post(url).form(form),
        None => http().get(url),
    };
    let r = req.header("x-forwarded-for", client).header("accept-language", "en").send().await.unwrap();
    let to = r.headers().get("location").map(|l| l.to_str().unwrap().to_string());
    (r.status().as_u16(), to.unwrap_or(r.text().await.unwrap()))
}

async fn book(w: &World, clock: &str, name: &str, email: &str) -> (u16, String) {
    visit(w, "/book/mara", Some(&[("at", &at(clock)), ("name", name), ("email", email), ("message", "About the garden")]), None).await
}

/// The times offered on that Monday, on Berlin's clock.
async fn offered(w: &World) -> Vec<String> {
    let (status, page) = visit(w, &format!("/book/mara?from={}", monday()), None, None).await;
    assert_eq!(status, 200, "{page}");
    let first = page.split("cal-book-times").nth(1).unwrap_or("").split("</ul>").next().unwrap_or("");
    first.split("</a>").filter_map(|a| a.rsplit_once('>')).map(|(_, t)| t.to_string()).filter(|t| t.contains(':')).collect()
}

async fn round(w: &World, minutes: i64) {
    let now = Timestamp::now() + SignedDuration::from_mins(minutes);
    tiny_calendar::booking::run(&w.state, now).await.unwrap();
    tiny_calendar::invitations::run(&w.state, now).await.unwrap();
}

async fn own_events(w: &World) -> Vec<EventEntry> {
    let to = monday().saturating_add(1.day());
    let all = w.client(MARA).entries(&window(&monday().to_string(), &to.to_string())).await.unwrap();
    all.into_iter().filter_map(|e| if let Entry::Event(e) = e { Some(e) } else { None }).collect()
}

/// How much of Mara's time a colleague sees taken.
async fn seen_by_ole(w: &World) -> usize {
    let all = w.client(OLE).entries(&window(&monday().to_string(), &monday().saturating_add(1.day()).to_string())).await.unwrap();
    all.iter().filter(|e| matches!(e, Entry::Busy(_))).count()
}

#[tokio::test]
async fn a_visitor_books_and_cancels() {
    let (apps, there) = suite().await;
    let w = World::among("book", apps).await;
    w.send(ADMIN, "/settings", &[("mailbox", "7")]).await;
    let mara = w.client(MARA);
    mara.save_booking_page(&call()).await.unwrap();
    assert_eq!(offered(&w).await, ["09:00", "09:30", "10:00", "10:30"]);
    let (_, page) = visit(&w, &format!("/book/mara?at={}", at("09:30")), None, None).await;
    assert!(page.contains("name=\"email\"") && page.contains("First call") && page.contains("User 2"));
    assert!(!page.contains("meet.example.com"), "only who has booked learns the place");

    let (status, to) = book(&w, "09:30", "Anna Weber", "Anna@Example.org").await;
    assert_eq!(status, 303, "{to}");
    assert!(to.starts_with("/invitation/"), "{to}");
    assert_eq!(offered(&w).await, ["09:00", "10:00", "10:30"]);
    let (_, page) = visit(&w, &to, None, None).await;
    for part in ["your appointment is booked", "https://meet.example.com/mara", "Cancel the appointment"] {
        assert!(page.contains(part), "{part} in {page}");
    }
    assert!(!page.contains("value=\"maybe\"") && !page.contains("garden"));

    round(&w, 0).await;
    let (email, subject, text) = there.lock().unwrap().mails[0].clone();
    assert_eq!((email.as_str(), subject.as_str()), ("anna@example.org", "Appointment: First call: Anna Weber"));
    assert!(text.contains("https://meet.example.com/mara") && text.contains("/invitation/"), "{text}");
    assert!(!text.contains("garden"), "what a visitor writes goes to nobody outside");
    let (to_whom, subject, text) = w.post.lock().unwrap().mails[0].clone();
    assert_eq!((to_whom, subject.as_str()), (2, "Neuer Termin: First call: Anna Weber"));
    assert!(text.contains("About the garden") && text.contains("anna@example.org") && text.contains("09:30"), "{text}");

    assert_eq!(seen_by_ole(&w).await, 1);
    let event = own_events(&w).await.remove(0);
    let full = mara.get_event(event.event_id).await.unwrap();
    assert_eq!((full.guests[0].answer.as_str(), full.links.as_slice()), ("accepted", ["crm:contact:40".to_string()].as_slice()));
    let (_, page) = w.page(MARA, &format!("/events/{}", event.event_id)).await;
    assert!(page.contains("Anna Weber") && page.contains("About the garden"));

    // Cancelled: the time is free again, and stays cancelled.
    let path = to.split('?').next().unwrap();
    assert_eq!(visit(&w, path, Some(&[("answer", "declined")]), None).await.0, 303);
    assert!(visit(&w, path, None, None).await.1.contains("href=\"/book/mara\""));
    assert_eq!(offered(&w).await.len(), 4);
    assert_eq!(seen_by_ole(&w).await, 0, "colleagues see that the time is free as well");
    assert!(own_events(&w).await[0].free, "it stays on its owner's page");
    w.post.lock().unwrap().mails.clear();
    round(&w, 1).await;
    assert_eq!(w.post.lock().unwrap().mails[0].1, "anna@example.org hat abgesagt: First call: Anna Weber");
    assert_eq!(book(&w, "09:30", "Ben", "ben@example.org").await.0, 303);
    let (status, text) = visit(&w, path, Some(&[("answer", "accepted")]), None).await;
    assert!(status == 400 && text.contains("<h1") && text.contains("has been cancelled"), "{status} {text}");
}

#[tokio::test]
async fn nobody_gets_a_time_that_is_taken() {
    let (apps, there) = suite().await;
    let w = World::among("book-taken", apps).await;
    let mara = w.client(MARA);
    mara.save_booking_page(&call()).await.unwrap();
    // All at once, and one of them has it.
    let names = ["Anna", "Ben", "Cem", "Dana", "Eli"];
    let emails: Vec<_> = names.iter().map(|n| format!("{n}@example.org")).collect();
    let (a, b, c, d, e) = tokio::join!(
        book(&w, "09:00", names[0], &emails[0]),
        book(&w, "09:00", names[1], &emails[1]),
        book(&w, "09:00", names[2], &emails[2]),
        book(&w, "09:00", names[3], &emails[3]),
        book(&w, "09:00", names[4], &emails[4]),
    );
    let mut all = [a, b, c, d, e].map(|r| r.0);
    all.sort_unstable();
    assert_eq!(all, [303, 422, 422, 422, 422]);
    assert_eq!(own_events(&w).await.len(), 1);

    // What is planned takes time, what is marked as free doesn't, and the
    // page never says why.
    let day = monday();
    let plan = |title: &str, from: &str, to: &str| fields(title, &format!("{day}T{from}"), &format!("{day}T{to}"));
    mara.create_event(&own(plan("Secret talk", "10:00", "10:15"))).await.unwrap();
    mara.create_event(&own(EventFields { free: true, ..plan("Reading", "10:30", "11:00") })).await.unwrap();
    assert_eq!(offered(&w).await, ["09:30", "10:30"]);
    mara.save_booking_page(&BookingPage { buffer_minutes: 15, ..call() }).await.unwrap();
    assert_eq!(offered(&w).await, ["10:30"]);
    let (status, text) = book(&w, "10:00", "Finn", "finn@example.org").await;
    assert!(status == 422 && text.contains("no longer free") && !text.contains("Secret"), "{status}");
    // Nor is a time bookable that was never offered.
    for clock in ["10:40", "08:00", "11:00"] {
        assert_eq!(book(&w, clock, "Finn", "finn@example.org").await.0, 422, "{clock}");
    }
    there.lock().unwrap().days_off.push(day.to_string());
    let (status, text) = book(&w, "10:30", "Finn", "finn@example.org").await;
    assert!(status == 422 && text.contains("no longer free"), "{status}");
}

#[tokio::test]
async fn limits_against_abuse() {
    let w = World::start("book-limits").await;
    let hours = (1..=5).map(|weekday| BookingHours { weekday, starts: "08:00".into(), ends: "18:00".into() }).collect();
    w.client(MARA).save_booking_page(&BookingPage { hours, ..call() }).await.unwrap();
    // The name goes out by mail, so it is a name and nothing else.
    for (name, email) in [("Win at spam.com", "a@example.org"), ("", "a@example.org"), ("Anna", "nobody")] {
        assert_eq!(book(&w, "09:00", name, email).await.0, 422, "{name} {email}");
    }
    let (at_nine, form) = (at("09:00"), [("name", "Anna"), ("email", "a@example.org"), ("website", "x")]);
    let trapped = [("at", at_nine.as_str()), form[0], form[1], form[2]];
    assert_eq!(visit(&w, "/book/mara", Some(&trapped), None).await.0, 400);
    assert!(own_events(&w).await.is_empty());

    // One address has three appointments ahead at most, however it is written.
    for (clock, status) in [("09:00", 303), ("09:30", 303), ("10:00", 303), ("10:30", 422)] {
        assert_eq!(book(&w, clock, "Anna", if status == 303 { "a@example.org" } else { "A@Example.ORG" }).await.0, status);
    }
    // One client gets five tries an hour.
    let mut last = 0;
    for i in 0..6 {
        let (when, email) = (at("11:00"), format!("b{i}@example.org"));
        let form = [("at", when.as_str()), ("name", "Ben"), ("email", email.as_str())];
        last = visit(&w, "/book/mara", Some(&form), Some("203.0.113.9")).await.0;
    }
    assert_eq!(last, 429);
    // And a page takes twenty bookings a day.
    let clocks = (0..17).map(|i| format!("{:02}:{:02}", 11 + (i + 1) / 2, if i % 2 == 0 { 30 } else { 0 }));
    let mut taken = own_events(&w).await.len();
    for (i, clock) in clocks.enumerate() {
        if clock.as_str() < "18:00" && book(&w, &clock, "Cem", &format!("c{i}@example.org")).await.0 == 303 {
            taken += 1;
        }
    }
    let tuesday = Timestamp::now().max(at("09:00").parse().unwrap()) + SignedDuration::from_hours(24);
    for i in 0.. {
        let when = (tuesday + SignedDuration::from_mins(30 * i)).to_string();
        let form = [("at", when.as_str()), ("name", "Dana"), ("email", &format!("d{i}@example.org"))];
        let (status, text) = visit(&w, "/book/mara", Some(&form), None).await;
        if status != 303 {
            assert!(text.contains("No more appointments"), "{status}");
            break;
        }
        taken += 1;
    }
    assert_eq!(taken, 20);
}

#[tokio::test]
async fn the_page_is_its_owners() {
    let w = World::start("book-owner").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    // Off until someone switches it on, with something to begin with.
    let new = mara.booking_page().await.unwrap();
    assert_eq!((new.enabled, new.slug.as_str(), new.hours.len()), (false, "user-2", 5));
    assert_eq!(visit(&w, "/book/user-2", None, None).await.0, 404);
    mara.save_booking_page(&BookingPage { enabled: false, ..call() }).await.unwrap();
    assert_eq!(visit(&w, "/book/mara", None, None).await.0, 404);
    assert_eq!(book(&w, "09:00", "Anna", "a@example.org").await.0, 404);
    refused(ole.save_booking_page(&call()).await, 400, "booking-slug-taken");
    refused(ole.save_booking_page(&BookingPage { hours: Vec::new(), ..call() }).await, 400, "booking-hours-required");
    refused(w.client(GUEST).booking_page().await, 403, "calendar of their own");

    // The form on the page does the same.
    let form = [
        ("enabled", "1"),
        ("slug", "ole"),
        ("title", "Chat"),
        ("minutes", "60"),
        ("buffer_minutes", "0"),
        ("notice_hours", "24"),
        ("days_ahead", "30"),
        ("starts_2", "09:00"),
        ("ends_2", "12:00"),
    ];
    assert_eq!(w.send(OLE, "/booking", &form).await, (303, "/booking?done=1".into()));
    let saved = ole.booking_page().await.unwrap();
    assert_eq!((saved.minutes, saved.make_contact, saved.hours.len()), (60, false, 1));
    let (status, page) = w.send(OLE, "/booking", &[("slug", "Ole!"), ("title", "Kept")]).await;
    assert!(status == 422 && page.contains("Kept"), "{status}");

    // Someone whose account is gone can't be booked; if nobody can say, it
    // may be back in a moment.
    assert_eq!(visit(&w, "/book/ole?zone=Asia/Tokyo", None, None).await.0, 200);
    w.post.lock().unwrap().no_person = Some((404, "user not found"));
    assert_eq!(visit(&w, "/book/ole", None, None).await.0, 404);
    w.post.lock().unwrap().no_person = Some((500, ""));
    assert_eq!(visit(&w, "/book/ole", None, None).await.0, 503);
}

#[tokio::test]
async fn contacts_wait_for_tiny_crm_and_stay_as_they_are() {
    let (apps, there) = suite().await;
    let w = World::among("book-contacts", apps).await;
    w.client(MARA).save_booking_page(&call()).await.unwrap();
    let known = json!({"id": 12, "name": "A. Weber", "company_id": null, "email": "a@example.org", "phone": "", "notes": "Old friend",
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"});
    there.lock().unwrap().contacts.push(known.clone());
    there.lock().unwrap().down = true;
    assert_eq!(book(&w, "09:00", "Someone Else", "a@example.org").await.0, 303, "a booking doesn't need tiny-crm");
    round(&w, 0).await;
    let id = own_events(&w).await[0].event_id;
    assert!(w.client(MARA).get_event(id).await.unwrap().links.is_empty());
    assert_eq!(w.post.lock().unwrap().mails.len(), 1);
    there.lock().unwrap().down = false;
    round(&w, 6).await;
    round(&w, 12).await;
    assert_eq!(w.client(MARA).get_event(id).await.unwrap().links, ["crm:contact:12"]);
    assert_eq!(there.lock().unwrap().contacts, [known]);
    assert_eq!(w.post.lock().unwrap().mails.len(), 1, "one mail for one booking");
}

#[tokio::test]
async fn cancelled_before_the_mail_went_out() {
    let (apps, there) = suite().await;
    let w = World::among("book-at-once", apps).await;
    w.send(ADMIN, "/settings", &[("mailbox", "7")]).await;
    w.client(MARA).save_booking_page(&call()).await.unwrap();
    let (_, to) = book(&w, "09:00", "Anna", "a@example.org").await;
    visit(&w, to.split('?').next().unwrap(), Some(&[("answer", "declined")]), None).await;
    round(&w, 1).await;
    assert!(there.lock().unwrap().mails.is_empty(), "nothing left to confirm");
    let told: Vec<_> = w.post.lock().unwrap().mails.iter().map(|m| m.1.clone()).collect();
    assert_eq!(told, ["Neuer Termin: First call: Anna", "a@example.org hat abgesagt: First call: Anna"]);
}

#[tokio::test]
async fn a_new_time_asks_the_visitor() {
    let (apps, there) = suite().await;
    let w = World::among("book-moved", apps).await;
    w.send(ADMIN, "/settings", &[("mailbox", "7")]).await;
    let mara = w.client(MARA);
    mara.save_booking_page(&call()).await.unwrap();
    let (_, to) = book(&w, "09:00", "Anna", "a@example.org").await;
    round(&w, 0).await;
    let id = own_events(&w).await[0].event_id;
    let event = mara.get_event(id).await.unwrap().event;
    let time = EventTime { start: format!("{}T10:00", monday()), end: format!("{}T10:30", monday()), ..event.time.clone() };
    mara.update_event(id, &change("all", None, EventFields { time, ..event })).await.unwrap();
    assert_eq!(offered(&w).await, ["09:00", "09:30", "10:30"]);
    round(&w, 2).await;
    assert!(there.lock().unwrap().mails[1].1.starts_with("New time:"));
    let (_, page) = visit(&w, to.split('?').next().unwrap(), None, None).await;
    assert!(page.contains("value=\"accepted\"") && page.contains("The time of your appointment has changed"));
}

#[tokio::test]
async fn the_privacy_policy_is_linked() {
    let w = World::start("book-privacy").await;
    w.client(MARA).save_booking_page(&call()).await.unwrap();
    assert_eq!(w.send(MARA, "/settings/privacy", &[("privacy_url", "https://example.com/p")]).await.0, 403);
    assert_eq!(w.send(ADMIN, "/settings/privacy", &[("privacy_url", "javascript:alert(1)")]).await.0, 422);
    assert_eq!(w.send(ADMIN, "/settings/privacy", &[("privacy_url", "https://example.com/p")]).await.0, 303);
    let (_, page) = visit(&w, &format!("/book/mara?at={}", at("09:00")), None, None).await;
    assert!(page.contains("href=\"https://example.com/p\""));
}
