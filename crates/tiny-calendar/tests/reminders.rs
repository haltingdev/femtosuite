//! Reminders by mail (ADR 81): when they are sent and to whom, what
//! happens when tiny-auth fails, and what they never tell. The time is
//! given; tiny-auth is a fake.

#[expect(dead_code, reason = "the pages use the rest")]
mod common;

use common::*;
use tiny_calendar_client::api::*;

impl World {
    /// One round of the job; the subjects of the mails it tried, with the
    /// person's id.
    async fn round(&self, now: &str) -> Vec<String> {
        self.post.lock().unwrap().mails.clear();
        tiny_calendar::reminders::run(&self.state, now.parse().unwrap()).await.unwrap();
        self.post.lock().unwrap().mails.iter().map(|(to, subject, _)| format!("{to} {subject}")).collect()
    }

    async fn remind(&self, token: &str, id: i64, minutes: i64) {
        self.client(token).set_reminder(id, &Reminder { minutes: Some(minutes) }).await.unwrap();
    }

    /// Mara's calendar for everyone.
    async fn share(&self, share: &str) {
        let mara = self.client(MARA);
        let own = mara.list_calendars().await.unwrap().into_iter().find(|c| c.own).unwrap();
        mara.set_calendar_access(own.id, &CalendarAccess { share: Some(share.into()), group_ids: None }).await.unwrap();
    }
}

const NONE: [&str; 0] = [];

// 4 March 2030 is a Monday; Berlin is an hour ahead of UTC.
fn team() -> EventFields {
    weekly("Team", "2030-03-04T09:00", "2030-03-04T10:00")
}

#[tokio::test]
async fn a_mail_comes_once_before_each_occurrence() {
    let w = World::start("remind-once").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&NewEvent { reminder_minutes: Some(30), ..own(team()) }).await.unwrap();
    assert_eq!(mara.get_event(event.id).await.unwrap().reminder_minutes, Some(30));
    assert_eq!(w.round("2030-03-04T07:29:59Z").await, NONE);
    assert_eq!(w.round("2030-03-04T07:30:10Z").await, ["2 Erinnerung: Team"]);
    let (_, _, text) = w.post.lock().unwrap().mails[0].clone();
    for part in ["Hallo User 2,", "Team\n", "9:00", "Room 5", "/events/1?occurrence=2030-03-04T09%3A00%3A00"] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert!(!text.contains("Bring notes"), "the notes stay in the calendar");
    assert!(!text.contains(['\u{2068}', '\u{2069}']), "{text:?}");
    assert_eq!(w.round("2030-03-04T07:30:40Z").await, NONE);
    assert_eq!(w.round("2030-03-05T07:31:00Z").await, NONE);
    assert_eq!(w.round("2030-03-10T08:00:00Z").await, NONE);
    assert_eq!(w.round("2030-03-11T07:30:00Z").await, ["2 Erinnerung: Team"]);

    // Off again.
    mara.set_reminder(event.id, &Reminder { minutes: None }).await.unwrap();
    assert_eq!(mara.get_event(event.id).await.unwrap().reminder_minutes, None);
    assert_eq!(w.round("2030-03-18T07:30:00Z").await, NONE);
    refused(mara.set_reminder(event.id, &Reminder { minutes: Some(-1) }).await, 400, "reminder-invalid");
    refused(mara.create_event(&NewEvent { reminder_minutes: Some(50_000), ..own(team()) }).await, 400, "reminder-invalid");
}

#[tokio::test]
async fn two_rounds_at_once_send_one() {
    let w = World::start("remind-race").await;
    w.client(MARA).create_event(&NewEvent { reminder_minutes: Some(0), ..own(team()) }).await.unwrap();
    let now = "2030-03-04T08:00:00Z".parse().unwrap();
    let run = || tiny_calendar::reminders::run(&w.state, now);
    let (a, b, c) = tokio::join!(run(), run(), run());
    a.and(b).and(c).unwrap();
    assert_eq!(w.post.lock().unwrap().mails.len(), 1);
}

#[tokio::test]
async fn one_that_is_over_an_hour_late_is_dropped() {
    let w = World::start("remind-late").await;
    w.client(MARA).create_event(&NewEvent { reminder_minutes: Some(30), ..own(team()) }).await.unwrap();
    assert_eq!(w.round("2030-03-04T08:30:01Z").await, NONE);
    assert_eq!(w.round("2030-03-11T08:29:00Z").await, ["2 Erinnerung: Team"], "after an outage of 59 minutes");
}

#[tokio::test]
async fn only_who_may_read_the_event_is_told() {
    let w = World::start("remind-rights").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(team())).await.unwrap();
    let on = Reminder { minutes: Some(30) };
    refused(ole.set_reminder(event.id, &on).await, 404, "");
    refused(w.client(STACK).set_reminder(event.id, &on).await, 403, "only for people");
    w.share("read").await;
    let etag = mara.get_event(event.id).await.unwrap().etag;
    w.remind(OLE, event.id, 30).await;
    let seen = mara.get_event(event.id).await.unwrap();
    assert_eq!((seen.reminder_minutes, seen.etag), (None, etag), "everyone has their own, and the event didn't change");
    assert_eq!(w.round("2030-03-04T07:30:00Z").await, ["3 Reminder: Team"]);
    let (_, _, text) = w.post.lock().unwrap().mails[0].clone();
    assert!(text.contains("3:00"), "New York's time: {text}");

    // Private since, or not shared any more: no word about it.
    mara.update_event(event.id, &change(SCOPE_ALL, None, EventFields { private: true, ..team() })).await.unwrap();
    assert_eq!(w.round("2030-03-11T07:30:00Z").await, NONE);
    mara.update_event(event.id, &change(SCOPE_ALL, None, team())).await.unwrap();
    w.share("busy").await;
    assert_eq!(w.round("2030-03-18T07:30:00Z").await, NONE);
    w.share("read").await;
    assert_eq!(w.round("2030-03-25T07:30:00Z").await, ["3 Reminder: Team"]);
}

#[tokio::test]
async fn a_failed_mail_is_tried_again_and_an_unclear_one_is_not() {
    let w = World::start("remind-failures").await;
    w.client(MARA).create_event(&NewEvent { reminder_minutes: Some(30), ..own(team()) }).await.unwrap();
    let mail = ["2 Erinnerung: Team"];
    let set = |refuse, hang_up, no_person| {
        let mut post = w.post.lock().unwrap();
        (post.refuse, post.hang_up, post.no_person) = (refuse, hang_up, no_person);
    };
    // Three times in all, five minutes apart.
    set(Some(503), false, None);
    assert_eq!(w.round("2030-03-04T07:30:00Z").await, mail);
    assert_eq!(w.round("2030-03-04T07:31:00Z").await, NONE);
    assert_eq!(w.round("2030-03-04T07:35:00Z").await, mail);
    assert_eq!(w.round("2030-03-04T07:40:00Z").await, mail);
    assert_eq!(w.round("2030-03-04T07:45:00Z").await, NONE);
    // It works the second time.
    assert_eq!(w.round("2030-03-11T07:30:00Z").await, mail);
    set(None, false, None);
    assert_eq!(w.round("2030-03-11T07:35:00Z").await, mail);
    assert_eq!(w.round("2030-03-11T07:40:00Z").await, NONE);
    // Perhaps it was mailed: better none than two.
    set(None, true, None);
    assert_eq!(w.round("2030-03-18T07:30:00Z").await, mail);
    assert_eq!(w.round("2030-03-18T07:35:00Z").await, NONE);
    // tiny-auth is away, or too old to know the call.
    for answer in [(500, ""), (404, "")] {
        set(None, false, Some(answer));
        assert_eq!(w.round("2030-03-25T07:30:00Z").await, NONE);
    }
    set(None, false, None);
    assert_eq!(w.round("2030-03-25T07:32:00Z").await, mail);
    // The account is gone, and with it the reminder.
    set(None, false, Some((404, r#"{"error":"user not found"}"#)));
    assert_eq!(w.round("2030-04-01T06:30:00Z").await, NONE);
    set(None, false, None);
    assert_eq!(w.round("2030-04-01T06:31:00Z").await, NONE);
    assert_eq!(w.client(MARA).get_event(1).await.unwrap().reminder_minutes, None);
}

#[tokio::test]
async fn it_follows_changes_of_the_event() {
    let w = World::start("remind-changes").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&NewEvent { reminder_minutes: Some(30), ..own(team()) }).await.unwrap();
    // Worked out already, then moved closer.
    assert_eq!(w.round("2030-03-10T12:00:00Z").await, NONE);
    let moved = fields("Team, early", "2030-03-11T08:00", "2030-03-11T09:00");
    mara.update_event(event.id, &change(SCOPE_ONE, Some("2030-03-11T09:00:00"), moved)).await.unwrap();
    assert_eq!(w.round("2030-03-11T06:30:00Z").await, ["2 Erinnerung: Team, early"]);
    assert_eq!(w.round("2030-03-11T07:30:00Z").await, NONE);
    // One is cancelled.
    let one = Target { scope: Some(SCOPE_ONE.into()), occurrence: Some("2030-03-18T09:00:00".into()), etag: None };
    mara.delete_event(event.id, &one).await.unwrap();
    assert_eq!(w.round("2030-03-18T07:30:00Z").await, NONE);
    // From here on at another time: a new event, with the reminder.
    let later = weekly("Team, late", "2030-03-25T15:00", "2030-03-25T16:00");
    let new = mara.update_event(event.id, &change(SCOPE_FOLLOWING, Some("2030-03-25T09:00:00"), later)).await.unwrap();
    assert_ne!(new.id, event.id);
    assert_eq!(mara.get_event(new.id).await.unwrap().reminder_minutes, Some(30));
    assert_eq!(w.round("2030-03-25T07:30:00Z").await, NONE);
    assert_eq!(w.round("2030-03-25T13:30:00Z").await, ["2 Erinnerung: Team, late"]);
    // In the trash it keeps quiet; back again it doesn't.
    mara.delete_event(new.id, &Target::default()).await.unwrap();
    assert_eq!(w.round("2030-04-01T12:30:00Z").await, NONE);
    mara.restore_event(new.id).await.unwrap();
    assert_eq!(w.round("2030-04-08T12:30:00Z").await, ["2 Erinnerung: Team, late"]);
}

#[tokio::test]
async fn days_are_days_on_the_persons_clock() {
    let w = World::start("remind-days").await;
    let day = |title: &str, date: &str| EventFields {
        time: EventTime { all_day: true, start: date.into(), end: date.into(), ..Default::default() },
        ..fields(title, date, date)
    };
    let mara = w.client(MARA);
    // Clocks go forward in the night to 31 March.
    let fair = mara.create_event(&NewEvent { reminder_minutes: Some(1440), ..own(day("Fair", "2030-04-01")) }).await.unwrap();
    mara.create_event(&NewEvent { reminder_minutes: Some(1440), ..own(fields("Call", "2030-03-31T18:00", "2030-03-31T19:00")) })
        .await
        .unwrap();
    w.share("read").await;
    w.remind(OLE, fair.id, 0).await;
    assert_eq!(w.round("2030-03-30T16:59:00Z").await, NONE);
    assert_eq!(w.round("2030-03-30T17:00:00Z").await, ["2 Erinnerung: Call"], "18:00 the day before, in winter time");
    assert_eq!(w.round("2030-03-31T06:59:00Z").await, NONE);
    assert_eq!(w.round("2030-03-31T07:00:00Z").await, ["2 Erinnerung: Fair"], "9:00 the day before, in summer time");
    assert_eq!(w.round("2030-04-01T07:00:00Z").await, NONE);
    assert_eq!(w.round("2030-04-01T13:00:00Z").await, ["3 Reminder: Fair"], "9:00 in New York");
}

#[tokio::test]
async fn it_is_chosen_on_the_pages() {
    let w = World::start("remind-pages").await;
    let (_, page) = w.page(MARA, "/events/new?date=2030-03-04").await;
    assert!(page.contains("name=\"reminder\""));
    let form = [
        ("title", "Team"),
        ("start_date", "2030-03-04"),
        ("start_time", "09:00"),
        ("end_date", "2030-03-04"),
        ("end_time", "10:00"),
        ("zone", "Europe/Berlin"),
        ("reminder", "15"),
    ];
    // It is still chosen when something else has to be corrected.
    let wrong: Vec<_> = form.iter().map(|&(k, v)| if k == "end_time" { (k, "08:00") } else { (k, v) }).collect();
    let (status, page) = w.send(MARA, "/events", &wrong).await;
    assert!(status == 422 && page.contains("<option value=\"15\" selected>"), "{page}");
    assert_eq!(w.send(MARA, "/events", &form).await.0, 303);
    let (_, page) = w.page(MARA, "/events/1").await;
    assert!(page.contains("<option value=\"15\" selected>"), "{page}");

    // Who can only read the event has their own.
    assert_eq!(w.send(OLE, "/events/1/reminder", &[("reminder", "60")]).await.0, 404);
    w.share("read").await;
    let sent = [("reminder", "60"), ("view", "month"), ("occurrence", "2030-03-04T09:00:00")];
    let (status, to) = w.send(OLE, "/events/1/reminder", &sent).await;
    assert_eq!((status, to.as_str()), (303, "/events/1?view=month&occurrence=2030-03-04T09%3A00%3A00"));
    let (_, page) = w.page(OLE, &to).await;
    assert!(page.contains("<option value=\"60\" selected>1 hour before"), "{page}");
    w.send(OLE, "/events/1/reminder", &[("reminder", "")]).await;
    assert_eq!(w.client(OLE).get_event(1).await.unwrap().reminder_minutes, None);
    assert_eq!(w.client(MARA).get_event(1).await.unwrap().reminder_minutes, Some(15));
}
