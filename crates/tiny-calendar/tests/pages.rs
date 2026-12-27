//! The pages (ADR 79): the event form with its three kinds of change,
//! switching calendars on, sharing, and the import. What a "busy" viewer
//! must not find on them is in calendar.rs, with every other way to read.

#[expect(dead_code, reason = "the reminders use the rest")]
mod common;

use common::*;
use tiny_calendar_client::api::*;

/// The value of a hidden field.
fn hidden(page: &str, name: &str) -> String {
    let at = page.find(&format!("name=\"{name}\" value=\"")).unwrap_or_else(|| panic!("no {name}"));
    let rest = &page[at + name.len() + 15..];
    rest[..rest.find('"').unwrap()].to_string()
}

/// A form as a browser sends it; later values replace earlier ones.
fn form<'a>(base: &[(&'a str, &'a str)], over: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let kept = base.iter().filter(|(k, _)| !over.iter().any(|(o, _)| o == k));
    kept.chain(over).copied().collect()
}

const TEAM: &[(&str, &str)] = &[
    ("title", "Team"),
    ("start_date", "2026-05-04"),
    ("start_time", "09:00"),
    ("end_date", "2026-05-04"),
    ("end_time", "10:00"),
    ("zone", "Europe/Berlin"),
    ("repeat", "weekly"),
    ("every", "1"),
];

async fn may(w: &World) -> Vec<String> {
    shown(&w.client(MARA).entries(&window("2026-05-01", "2026-06-01")).await.unwrap())
}

#[tokio::test]
async fn an_event_is_added_and_changed_with_forms() {
    let w = World::start("forms").await;
    let (status, page) = w.page(MARA, "/events/new?date=2026-05-04&time=09:00&title=Team").await;
    assert_eq!(status, 200);
    for part in ["value=\"Team\"", "value=\"2026-05-04\"", "value=\"09:00\"", "value=\"10:00\"", "value=\"Europe/Berlin\""] {
        assert!(page.contains(part), "{part}");
    }
    assert!(!page.contains("name=\"scope\""), "nothing to choose on a new event");
    let (status, to) = w.send(MARA, "/events", TEAM).await;
    assert_eq!((status, to.as_str()), (303, "/week?date=2026-05-04"));
    assert_eq!(may(&w).await.len(), 4);

    // What is wrong is said on the form, with what was typed.
    let (status, page) = w.send(MARA, "/events", &form(TEAM, &[("end_time", "08:00")])).await;
    assert!(status == 422 && page.contains("before it starts") && page.contains("value=\"Team\""), "{status} {page}");
    assert_eq!(w.send(MARA, "/events", &form(TEAM, &[("end_time", "")])).await.0, 422);

    let (_, week) = w.page(MARA, "/week?date=2026-05-13").await;
    let link = "/events/1?view=week&amp;occurrence=2026-05-11T09%3A00%3A00";
    let link = if week.contains(link) { link.replace("&amp;", "&") } else { "/events/1?view=week&occurrence=2026-05-11T09:00:00".into() };
    assert!(week.contains("11–17 May 2026"), "{week}");
    let (status, page) = w.page(MARA, &link).await;
    assert!(status == 200 && page.contains("Monday, 11 May 2026, 09:00–10:00") && page.contains("Every week"), "{page}");

    // Only this one.
    let path = "/events/1/edit";
    let (_, page) = w.page(MARA, "/events/1/edit?occurrence=2026-05-11T09:00:00").await;
    let etag = hidden(&page, "etag");
    let on_11 = [("start_date", "2026-05-11"), ("end_date", "2026-05-11"), ("occurrence", "2026-05-11T09:00:00"), ("calendar", "1")];
    let base = form(TEAM, &on_11);
    let one = [("scope", "one"), ("etag", etag.as_str()), ("title", "Team, later"), ("start_time", "14:00"), ("end_time", "15:00")];
    let (status, to) = w.send(MARA, path, &form(&base, &one)).await;
    assert_eq!(status, 303, "{to}");
    // The page was read before that change.
    let (status, page) = w.send(MARA, path, &form(&base, &one)).await;
    assert!(status == 422 && page.contains("changed by someone else"));

    // All, from the one that was moved: only the place is new, so its own
    // title and time stay with it.
    let same = [("scope", "all"), ("title", "Team, later"), ("start_time", "14:00"), ("end_time", "15:00"), ("location", "Hall")];
    assert_eq!(w.send(MARA, path, &form(&base, &same)).await.0, 303);
    let expected = ["Team 2026-05-04T09:00:00", "Team, later 2026-05-11T14:00:00", "Team 2026-05-18T09:00:00", "Team 2026-05-25T09:00:00"];
    assert_eq!(may(&w).await, expected);
    assert_eq!(w.client(MARA).get_event(1).await.unwrap().event.location, "Hall");

    // All, from the third: a day and an hour later, the first one too, and
    // the rule goes along.
    let on_19 = [("occurrence", "2026-05-18T09:00:00"), ("start_date", "2026-05-19"), ("end_date", "2026-05-19")];
    let moved = [("scope", "all"), ("location", "Hall"), ("start_time", "10:00"), ("end_time", "11:00")];
    assert_eq!(w.send(MARA, path, &form(&form(&base, &on_19), &moved)).await.0, 303);
    let now = may(&w).await;
    assert!(now.contains(&"Team 2026-05-05T10:00:00".into()) && now.contains(&"Team 2026-05-26T10:00:00".into()), "{now:?}");

    // This and following stop repeating.
    let on_26 = [("occurrence", "2026-05-26T10:00:00"), ("start_date", "2026-05-26"), ("end_date", "2026-05-26"), ("repeat", "")];
    let last = [("scope", "following"), ("title", "Last"), ("start_time", "10:00"), ("end_time", "11:00")];
    let (status, to) = w.send(MARA, path, &form(&form(&base, &on_26), &last)).await;
    assert_eq!(status, 303, "{to}");
    assert_eq!(may(&w).await.last().unwrap(), "Last 2026-05-26T10:00:00");
    assert!(w.client(MARA).entries(&window("2026-06-01", "2026-08-01")).await.unwrap().is_empty());

    // One deleted, then the rest of the series.
    let gone = [("scope", "one"), ("occurrence", "2026-05-05T10:00:00"), ("date", "2026-05-05"), ("view", "month")];
    assert_eq!(w.send(MARA, "/events/1/delete", &gone).await, (303, "/month?date=2026-05-05".into()));
    assert!(!may(&w).await.contains(&"Team 2026-05-05T10:00:00".into()));
    assert_eq!(w.send(MARA, "/events/1/delete", &[]).await.0, 303);
    assert_eq!(may(&w).await, ["Last 2026-05-26T10:00:00"]);
    assert!(w.page(MARA, "/trash").await.1.contains("/trash/events/1/restore"));
    assert_eq!(w.send(MARA, "/trash/events/1/restore", &[]).await, (303, "/events/1".into()));
}

#[tokio::test]
async fn an_event_goes_to_another_calendar_as_a_whole() {
    let w = World::start("move").await;
    let mara = w.client(MARA);
    let team = mara.create_calendar(&NewCalendar { name: "Team".into(), ..Default::default() }).await.unwrap();
    let event = mara.create_event(&own(weekly("Lunch", "2026-05-04T12:00", "2026-05-04T13:00"))).await.unwrap();
    let to = |scope: &str, at: Option<&str>| EventChange {
        calendar_id: Some(team.id),
        ..change(scope, at, weekly("Lunch", "2026-05-04T12:00", "2026-05-04T13:00"))
    };
    refused(mara.update_event(event.id, &to(SCOPE_ONE, Some("2026-05-04T12:00:00"))).await, 400, "event-move-needs-all");
    assert!(!w.everything(OLE, event.id).await.contains("Lunch"));
    let moved = mara.update_event(event.id, &to(SCOPE_ALL, None)).await.unwrap();
    assert_eq!((moved.id, moved.calendar_id), (event.id, team.id));
    assert!(w.everything(OLE, event.id).await.contains("Lunch"));
    let changes: Vec<(i64, bool)> =
        sqlx::query_as("SELECT calendar_id, deleted FROM event_changes ORDER BY calendar_id").fetch_all(&w.state.pool).await.unwrap();
    assert_eq!(changes, [(team.id, false), (event.calendar_id, true)], "gone in one, new in the other");

    // Not to where one may not write, or where it would be lost.
    let guest_only =
        w.client(ADMIN).create_calendar(&NewCalendar { name: "Board".into(), color: None, group_ids: vec![20] }).await.unwrap();
    let there = EventChange { calendar_id: Some(guest_only.id), ..to(SCOPE_ALL, None) };
    refused(mara.update_event(event.id, &there).await, 404, "calendar not found");
    let ole = w.client(OLE).list_calendars().await.unwrap().into_iter().find(|c| c.own).unwrap().id;
    refused(mara.update_event(event.id, &EventChange { calendar_id: Some(ole), ..to(SCOPE_ALL, None) }).await, 403, "edit access");
}

#[tokio::test]
async fn calendars_are_switched_on_and_shared() {
    let w = World::start("shown").await;
    w.client(MARA).create_event(&own(fields("Dentist", "2026-06-01T09:00", "2026-06-01T10:00"))).await.unwrap();
    let calendar = w.client(MARA).list_calendars().await.unwrap()[0].id;
    // A colleague's calendar is off until it is switched on, and then busy.
    let (_, page) = w.page(OLE, "/week?date=2026-06-01").await;
    assert!(page.contains("User 2") && !page.contains("is busy"));
    let on = format!("cal_{calendar}");
    let (status, to) = w.send(OLE, "/shown", &[(&on, "1"), ("view", "month"), ("date", "2026-06-01")]).await;
    assert_eq!((status, to.as_str()), (303, "/month?date=2026-06-01"));
    for view in ["week", "month"] {
        let (_, page) = w.page(OLE, &format!("/{view}?date=2026-06-01")).await;
        assert!(page.contains("User 2 is busy") && !page.contains("Dentist"), "{page}");
    }
    // Nobody is led away from here.
    assert_eq!(w.send(OLE, "/shown", &[("view", "//example.com"), ("date", "x&y")]).await.1, "/week?date=x%26y");

    let path = format!("/calendars/{calendar}");
    assert_eq!(w.page(OLE, &path).await.0, 403);
    assert_eq!(w.send(OLE, &path, &[("share", "edit"), ("color", "#000000")]).await.0, 403);
    let (status, page) = w.send(MARA, &path, &[("share", "read"), ("color", "red")]).await;
    assert!(status == 422 && page.contains("a colour such as"));
    assert_eq!(w.client(MARA).get_calendar(calendar).await.unwrap().share.as_deref(), Some("busy"), "nothing half saved");
    assert_eq!(w.send(MARA, &path, &[("share", "read"), ("color", "#112233")]).await.0, 303);
    w.send(OLE, "/shown", &[(&on, "1")]).await;
    assert!(w.page(OLE, "/week?date=2026-06-01").await.1.contains("Dentist"));
    // His clock is six hours behind.
    assert!(w.page(OLE, "/events/1").await.1.contains("03:00–04:00"));

    // Team calendars, by group.
    assert_eq!(w.page(GUEST, "/calendars/new").await.0, 403);
    let (status, page) = w.send(MARA, "/calendars", &[("name", "Board"), ("color", "#112233"), ("group_20", "1")]).await;
    assert!(status == 422 && page.contains("your own groups") && page.contains("value=\"Board\""));
    assert_eq!(w.send(MARA, "/calendars", &[("name", "Office"), ("color", "#112233"), ("group_10", "1")]).await.0, 303);
    let office = w.client(GUEST).list_calendars().await.unwrap()[0].id;
    assert!(w.page(GUEST, "/calendars").await.1.contains("Only Office"));
    assert!(!w.page(OLE, "/calendars").await.1.contains("Only Office"));
    assert_eq!(w.page(GUEST, "/events/new").await.0, 200, "guests add events to what is shared with them");
    let path = format!("/calendars/{office}");
    assert_eq!(w.send(MARA, &path, &[("name", "Office 2"), ("color", "#112233")]).await.0, 303);
    let after = w.client(MARA).get_calendar(office).await.unwrap();
    assert_eq!((after.name.as_str(), after.group_ids), ("Office 2", vec![10]), "a page without groups changes none");
    assert_eq!(w.send(MARA, &format!("{path}/delete"), &[]).await.0, 303);
    assert_eq!(w.send(MARA, &format!("/trash/calendars/{office}/restore"), &[]).await.0, 303);
}

const FILE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\n\
BEGIN:VEVENT\r\nUID:one@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;TZID=Europe/Berlin:20260504T090000\r\nDTEND;TZID=Europe/Berlin:20260504T100000\r\nRRULE:FREQ=WEEKLY;COUNT=2\r\nSUMMARY:Büro <b>\"x\"</b>\r\nX-APPLE-THING:kept\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:two@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART;VALUE=DATE:20260506\r\nSUMMARY:Holiday\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:bad@example.com\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20260506T090000Z\r\nRRULE:FREQ=SECONDLY\r\nSUMMARY:Too often\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

async fn upload(w: &World, token: &str, calendar: i64, file: Vec<u8>) -> (u16, String) {
    let part = reqwest::multipart::Part::bytes(file).file_name("x.ics");
    let form = reqwest::multipart::Form::new().text("calendar", calendar.to_string()).part("file", part);
    let r = http().post(format!("{}/import", w.base)).bearer_auth(token).multipart(form).send().await.unwrap();
    (r.status().as_u16(), r.text().await.unwrap())
}

#[tokio::test]
async fn a_file_is_shown_first_and_adds_nothing_twice() {
    let w = World::start("import").await;
    let mara = w.client(MARA);
    let id = mara.list_calendars().await.unwrap()[0].id;
    let (status, page) = upload(&w, MARA, id, FILE.into()).await;
    assert_eq!(status, 200);
    assert!(page.contains("2 new events") && page.contains("Wednesday, 6 May 2026") && !page.contains("<b>"), "{page}");
    assert!(page.contains("1 event can") && page.contains("Too often") && page.contains("at most once a day"), "{page}");
    assert!(may(&w).await.is_empty(), "only shown so far");

    let run = [("calendar", id.to_string()), ("data", FILE.to_string())];
    let run: Vec<(&str, &str)> = run.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let (status, page) = w.send(MARA, "/import/run", &run).await;
    assert!(status == 200 && page.contains("2 events were added"), "{page}");
    assert_eq!(may(&w).await, ["Büro <b>\"x\"</b> 2026-05-04T09:00:00", "Holiday 2026-05-06", "Büro <b>\"x\"</b> 2026-05-11T09:00:00"]);
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM events WHERE source LIKE '%X-APPLE-THING:kept%'").fetch_one(&w.state.pool).await.unwrap();
    assert_eq!(kept, 1);

    let (_, page) = w.send(MARA, "/import/run", &run).await;
    assert!(page.contains("Nothing was added") && page.contains("2 events from the file are in this calendar already"), "{page}");
    assert_eq!(may(&w).await.len(), 3);

    for (file, message) in [(&b""[..], "choose a file"), (b"hello", "no event in it")] {
        let (status, page) = upload(&w, MARA, id, file.to_vec()).await;
        assert!(status == 422 && page.contains(message), "{status} {page}");
    }
    assert_eq!(upload(&w, OLE, id, FILE.into()).await.0, 403);
    assert_eq!(w.send(OLE, "/import/run", &run).await.0, 403);
}

#[tokio::test]
async fn pages_are_translated_and_labelled() {
    let w = World::start("labels").await;
    w.client(MARA).create_event(&own(weekly("Team", "2026-05-04T09:00", "2026-05-04T10:00"))).await.unwrap();
    for path in [
        "/week",
        "/month",
        "/events/1",
        "/events/1/edit?occurrence=2026-05-04T09:00:00",
        "/events/new",
        "/calendars",
        "/calendars/1",
        "/calendars/new",
        "/import",
        "/trash",
        "/search",
    ] {
        let r = http().get(format!("{}{path}", w.base)).bearer_auth(MARA).header("cookie", "tiny_lang=de").header("accept-language", "de");
        let r = r.send().await.unwrap();
        assert_eq!(r.status(), 200, "{path}");
        let page = r.text().await.unwrap();
        assert!(page.contains("<html lang=\"de\""), "{path}");
        assert_eq!(tiny_ui::a11y::labels_without_for(&page), Vec::<String>::new(), "{path}");
    }
}

#[tokio::test]
async fn a_weekly_event_moves_to_another_weekday() {
    let w = World::start("weekday").await;
    // 30 June 2026 is a Tuesday.
    let weekly = [("mo", "1"), ("ends", "until"), ("until", "2026-06-29")];
    assert_eq!(w.send(MARA, "/events", &form(TEAM, &weekly)).await.0, 303);
    let on_11 = [("scope", "all"), ("occurrence", "2026-05-11T09:00:00"), ("start_date", "2026-05-13"), ("end_date", "2026-05-13")];
    let (status, page) = w.send(MARA, "/events/1/edit", &form(&form(TEAM, &weekly), &on_11)).await;
    assert_eq!(status, 303, "{page}");
    let days = ["Team 2026-05-06T09:00:00", "Team 2026-05-13T09:00:00", "Team 2026-05-20T09:00:00", "Team 2026-05-27T09:00:00"];
    assert_eq!(may(&w).await, days);
    let repeat = w.client(MARA).get_event(1).await.unwrap().event.repeat.unwrap();
    assert_eq!((repeat.days, repeat.until.as_deref()), (vec!["WE".to_string()], Some("2026-07-01")));

    // A series that would end before it starts is explained on the form.
    let early = form(&weekly, &[("until", "2026-05-01")]);
    let (status, page) = w.send(MARA, "/events", &form(TEAM, &early)).await;
    assert!(status == 422 && page.contains("would end before its first event"), "{status} {page}");
}

#[tokio::test]
async fn a_refused_invitation_keeps_what_was_typed() {
    let w = World::start("invite-typed").await;
    assert_eq!(w.send(MARA, "/events", TEAM).await.0, 303);
    let (status, page) = w.send(MARA, "/events/1/guests", &[("guests", "anna@example.org, nonsense")]).await;
    assert_eq!(status, 422);
    assert!(page.contains("value=\"anna@example.org, nonsense\"") && page.contains("class=\"cal-invite\" open"), "{page}");
}
