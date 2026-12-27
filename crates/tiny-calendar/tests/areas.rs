//! tiny-calendar while the org doesn't use booking pages (ADR 97): nobody
//! can book, and appointments that were booked stay.
//!
//! The switches are one value per process, so one test does all of it.

#[expect(dead_code, reason = "the other tests use the rest")]
mod common;

use common::*;
use tiny_calendar_client::api::*;
use tiny_core::features;

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

async fn visit(w: &World, path: &str) -> (u16, String) {
    let r = http().get(format!("{}{path}", w.base)).header("accept-language", "en").send().await.unwrap();
    (r.status().as_u16(), r.text().await.unwrap())
}

#[tokio::test]
async fn without_booking_pages_appointments_stay() {
    let w = World::start("areas").await;
    let hours = (1..=7).map(|weekday| BookingHours { weekday, starts: "00:00".into(), ends: "23:30".into() }).collect();
    let page = BookingPage {
        enabled: true,
        slug: "mara".into(),
        title: "First call".into(),
        minutes: 30,
        notice_hours: 24,
        days_ahead: 30,
        hours,
        ..Default::default()
    };
    w.client(MARA).save_booking_page(&page).await.unwrap();
    let day = (jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 7)).strftime("%Y-%m-%dT10:00:00Z").to_string();
    let form = [("at", day.as_str()), ("name", "Anna Weber"), ("email", "anna@example.org")];
    let r = http().post(format!("{}/book/mara", w.base)).header("x-forwarded-for", "198.51.100.7").form(&form).send().await.unwrap();
    assert_eq!(r.status(), 303);
    let appointment = r.headers()["location"].to_str().unwrap().to_string();

    for on in [true, false] {
        switch_off(if on { &[] } else { &["calendar.booking"] });
        let gone = if on { 200 } else { 404 };
        for path in ["/booking", "/api/v1/booking-page"] {
            assert_eq!(w.page(MARA, path).await.0, gone, "{path}");
        }
        let (status, public) = visit(&w, "/book/mara").await;
        assert!(status == gone && public.contains("First call") == on, "{public}");
        assert_eq!(w.page(MARA, "/calendars").await.1.contains("href=\"/booking\""), on);
        let (status, settings) = w.page(ADMIN, "/settings").await;
        assert!(status == 200 && settings.contains("name=\"privacy_url\"") == on, "{settings}");
        let (status, shown) = visit(&w, &appointment).await;
        assert!(status == 200 && shown.contains("Cancel the appointment"), "{shown}");
    }

    // Who cancels isn't sent to a page that is gone.
    let link = appointment.split('?').next().unwrap();
    let r = http().post(format!("{}{link}", w.base)).form(&[("answer", "declined")]).send().await.unwrap();
    assert_eq!(r.status(), 303);
    assert!(!visit(&w, link).await.1.contains("/book/mara"));
    switch_off(&[]);
    assert!(visit(&w, link).await.1.contains("/book/mara"), "offered again");
}

/// The registry names paths as text, so nothing but this notices when a
/// route is renamed or a new one is forgotten.
#[test]
fn the_registry_matches_the_routes() {
    let routes = |source: &'static str, base: &'static str| {
        source.split(".route(\"").skip(1).map(move |r| format!("{base}{}", r.split('"').next().unwrap()))
    };
    let all: Vec<String> = routes(include_str!("../src/web/mod.rs"), "").chain(routes(include_str!("../src/api.rs"), "/api/v1")).collect();
    let found = |route: &str| features::area_of_path("calendar", route).is_some();
    for route in &all {
        assert_eq!(found(route), route.contains("/book"), "{route}");
    }
    assert_eq!(all.iter().filter(|r| found(r)).count(), 3, "every path of the registry has its route");
}
