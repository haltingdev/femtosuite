//! What every app shows of the calendar (tiny-ui): "Events" on the page of
//! a record, and events in the search bar. Own test binary: it sets the
//! registry's `TINY_*_URL` variables for the whole process.

#[expect(dead_code, reason = "the other tests use the rest")]
mod common;

use common::*;
use tiny_calendar_client::api::*;

#[tokio::test]
async fn other_apps_show_events() {
    for app in ["AUTH", "CRM", "PROJECTS", "ORDERS", "WIKI", "TIME", "FILES", "MAIL"] {
        std::env::set_var(format!("TINY_{app}_URL"), "http://127.0.0.1:1");
    }
    let w = World::start("panels").await;
    std::env::set_var("TINY_CALENDAR_URL", &w.base);
    std::env::set_var("TINY_CALENDAR_PUBLIC_URL", "https://calendar.test");

    // The shared routes are the same in every app, so its own will do.
    let panel = "/web/linked-events?target=crm:contact:12";
    let (_, html) = w.page(MARA, panel).await;
    assert!(
        html.contains("There is no event about this") && html.contains("https://calendar.test/events/new?link=crm%3Acontact%3A12"),
        "{html}"
    );
    let event = NewEvent { links: vec!["crm:contact:12".into()], ..own(fields("Kick-off <1>", "2090-03-01T09:00", "2090-03-01T10:00")) };
    w.client(MARA).create_event(&event).await.unwrap();
    let (_, html) = w.page(MARA, panel).await;
    assert!(html.contains("<a href=\"https://calendar.test/events/1\">Kick-off &lt;1&gt;</a>") && html.contains("Room 5"), "{html}");
    assert!(!w.page(OLE, panel).await.1.contains("Kick-off"));
    assert_eq!(w.page(GUEST, panel).await.1, "", "nothing to see and nothing to add");
    assert_eq!(w.page(MARA, "/web/linked-events?target=crm:ticket:1").await.1, "");

    let (_, html) = w.page(MARA, "/web/search?q=kick").await;
    assert!(html.contains("https://calendar.test/events/1") && html.contains("<mark>Kick</mark>"), "{html}");
    assert!(html.contains("Event"), "{html}");
    assert!(!w.page(OLE, "/web/search?q=kick").await.1.contains("events/1"));
}
