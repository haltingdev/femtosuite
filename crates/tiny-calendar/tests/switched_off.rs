//! What tiny-calendar answers while the org doesn't use it (ADR 97).

#[path = "../../../tests/switched_off.rs"]
mod switched_off;

#[tokio::test]
async fn an_app_that_is_off_is_gone_until_it_is_on_again() {
    let pool = switched_off::pool("calendar", tiny_calendar::migrator()).await;
    let (addr, _server) = tiny_calendar::spawn_ephemeral(tiny_calendar::AppState::new(pool)).await.unwrap();
    switched_off::check("calendar", addr, "/calendars", &["/dav/", "/dav/calendars/1/", "/.well-known/caldav", "/feed/x.ics"]).await;
}
