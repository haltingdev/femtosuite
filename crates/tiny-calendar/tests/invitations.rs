//! Invitations (ADR 93): colleagues get a copy once they accept, people
//! outside get a mail and answer on a page or by mail, and nobody else
//! learns anything.

#[expect(dead_code, reason = "other tests use the rest")]
mod common;

use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use common::*;
use serde_json::{json, Value};
use tiny_calendar_client::api::*;
use tiny_core::config::SuiteApp;

/// What the fake tiny-crm sent: to, subject, text, type and file; and what
/// it answers instead.
#[derive(Default)]
struct Sent {
    mails: Vec<(String, String, String, String, String)>,
    refuse: Option<u16>,
}

type Crm = Arc<Mutex<Sent>>;

async fn fake_crm() -> (SuiteApp, Crm) {
    async fn senders() -> axum::Json<Value> {
        axum::Json(json!([{"id": 7, "name": "Office", "address": "office@example.com", "ready": true}]))
    }
    async fn send(State(crm): State<Crm>, Path(id): Path<i64>, axum::Json(m): axum::Json<Value>) -> Response {
        assert_eq!(id, 7);
        let mut crm = crm.lock().unwrap();
        if let Some(status) = crm.refuse {
            return StatusCode::from_u16(status).unwrap().into_response();
        }
        let text = |v: &Value| v.as_str().unwrap().to_string();
        let file = &m["attachments"][0];
        let data = base64::engine::general_purpose::STANDARD.decode(text(&file["data_base64"])).unwrap();
        let ics = String::from_utf8(data).unwrap().replace("\r\n ", "");
        crm.mails.push((text(&m["to"][0]), text(&m["subject"]), text(&m["body"]), text(&file["content_type"]), ics));
        axum::Json(json!({"message_id": "1@example.com", "from": "office@example.com"})).into_response()
    }
    let crm = Crm::default();
    let app = axum::Router::new()
        .route("/api/v1/mailboxes/senders", axum::routing::get(senders))
        .route("/api/v1/mailboxes/{id}/send", axum::routing::post(send))
        .with_state(crm.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (SuiteApp { id: "crm", name: "CRM", public_url: url.clone(), url, icon: "i-file" }, crm)
}

fn later(minutes: i64) -> jiff::Timestamp {
    jiff::Timestamp::now() + jiff::SignedDuration::from_mins(minutes)
}

impl World {
    /// One round of the job in some minutes; the mails to colleagues.
    async fn round(&self, minutes: i64) -> Vec<String> {
        self.post.lock().unwrap().mails.clear();
        tiny_calendar::invitations::run(&self.state, later(minutes)).await.unwrap();
        self.post.lock().unwrap().mails.iter().map(|(to, subject, _)| format!("{to} {subject}")).collect()
    }

    async fn titles(&self, token: &str) -> Vec<String> {
        let client = self.client(token);
        let own = client.list_calendars().await.unwrap().into_iter().find(|c| c.own).unwrap().id;
        let all = client.entries(&EntriesParams { calendar_id: Some(own), ..window("2030-03-01", "2030-03-31") }).await.unwrap();
        shown(&all)
    }

    async fn answers(&self, token: &str, id: i64) -> Vec<String> {
        let event = self.client(token).get_event(id).await.unwrap();
        event.guests.iter().map(|g| format!("{} {}", g.name, g.answer)).collect()
    }
}

fn people(ids: &[i64]) -> Invite {
    Invite { person_ids: ids.into(), emails: Vec::new() }
}

fn outside(email: &str) -> Invite {
    Invite { person_ids: Vec::new(), emails: vec![email.into()] }
}

const NONE: [&str; 0] = [];

fn talk() -> EventFields {
    fields("Talk", "2030-03-04T09:00", "2030-03-04T10:00")
}

#[tokio::test]
async fn a_colleague_gets_a_copy_with_their_yes() {
    let w = World::start("invite-colleague").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(talk())).await.unwrap();
    let invited = mara.invite(event.id, &people(&[3])).await.unwrap();
    assert_eq!((invited.guests[0].name.as_str(), invited.guests[0].answer.as_str()), ("User 3", "open"));
    assert_eq!(w.titles(OLE).await, NONE, "nothing enters a calendar by itself");
    assert_eq!(w.round(0).await, ["3 Invitation: Talk"]);
    let text = w.post.lock().unwrap().mails[0].2.clone();
    for part in ["Hi User 3,", "User 2 invites you", "3:00", "Room 5", "/invitations/1"] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert_eq!(w.round(0).await, NONE);

    let all = ole.invitations().await.unwrap();
    assert_eq!((all.len(), all[0].invited_by_name.as_deref()), (1, Some("User 2")));
    refused(ole.answer_invitation(all[0].id, "perhaps").await, 400, "answer-invalid");
    let yes = ole.answer_invitation(all[0].id, "accepted").await.unwrap();
    let copy = yes.event_id.unwrap();
    assert_eq!(w.titles(OLE).await, ["Talk 2030-03-04T09:00:00"]);
    assert_eq!(w.answers(MARA, event.id).await, ["User 3 accepted"]);
    assert_eq!(w.round(5).await, NONE, "the organiser sees a yes on the event");

    // The copy is not theirs to change, only to remind of and to decline.
    let mine = ole.get_event(copy).await.unwrap();
    assert!(!mine.can_edit && mine.invitation.is_some() && mine.guests.is_empty());
    refused(ole.update_event(copy, &change("all", None, talk())).await, 400, "event-is-invitation");
    refused(ole.invite(copy, &people(&[1])).await, 400, "event-is-invitation");
    ole.set_reminder(copy, &Reminder { minutes: Some(30) }).await.unwrap();

    // A new title is news; the answer stands.
    mara.update_event(event.id, &change("all", None, EventFields { title: "Long talk".into(), ..talk() })).await.unwrap();
    assert_eq!(w.titles(OLE).await, ["Long talk 2030-03-04T09:00:00"]);
    assert_eq!(ole.get_event(copy).await.unwrap().reminder_minutes, Some(30));
    assert_eq!(w.round(0).await, NONE, "a moment for more changes");
    assert_eq!(w.round(2).await, ["3 Changed: Long talk"]);
    // Another time asks again, and the copy moves along.
    let moved = EventFields { title: "Long talk".into(), ..fields("", "2030-03-05T11:00", "2030-03-05T12:00") };
    mara.update_event(event.id, &change("all", None, moved)).await.unwrap();
    assert_eq!(w.titles(OLE).await, ["Long talk 2030-03-05T11:00:00"]);
    assert_eq!(w.answers(MARA, event.id).await, ["User 3 open"]);
    assert_eq!(w.round(2).await, ["3 New time: Long talk"]);

    // Deleting the copy declines, and the organiser hears of it.
    ole.answer_invitation(all[0].id, "maybe").await.unwrap();
    ole.delete_event(copy, &Target::default()).await.unwrap();
    assert_eq!(w.answers(MARA, event.id).await, ["User 3 declined"]);
    assert_eq!(w.titles(OLE).await, NONE);
    assert_eq!(w.round(0).await, ["2 User 3 hat abgesagt: Long talk"]);
    // They can change their mind.
    ole.answer_invitation(all[0].id, "accepted").await.unwrap();
    assert_eq!(w.titles(OLE).await.len(), 1);
}

#[tokio::test]
async fn a_mail_says_what_changed_to_who_has_not_answered() {
    let (w, crm) = with_crm("invite-news").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&own(talk())).await.unwrap();
    mara.invite(event.id, &people(&[3])).await.unwrap();
    mara.invite(event.id, &outside("anna@example.org")).await.unwrap();
    assert_eq!(w.round(0).await, ["3 Invitation: Talk"]);
    crm.lock().unwrap().mails.clear();
    let last = || {
        let (_, subject, text, ..) = crm.lock().unwrap().mails.remove(0);
        (subject, text)
    };

    // The title alone is not a new time, though they are still asked.
    let named = |title: &str| EventFields { title: title.into(), ..talk() };
    mara.update_event(event.id, &change("all", None, named("Long talk"))).await.unwrap();
    assert_eq!(w.round(2).await, ["3 Changed: Long talk"]);
    let (subject, text) = last();
    assert!(subject.ends_with("Changed: Long talk") && text.contains("your answer is still open"), "{subject} {text}");

    // A new time is, also if the title changes before the mail goes out.
    let moved = |title: &str| EventFields { title: title.into(), ..fields("", "2030-03-05T11:00", "2030-03-05T12:00") };
    mara.update_event(event.id, &change("all", None, moved("Long talk"))).await.unwrap();
    mara.update_event(event.id, &change("all", None, moved("Short talk"))).await.unwrap();
    assert_eq!(w.round(2).await, ["3 New time: Short talk"]);
    let (subject, text) = last();
    assert!(subject.ends_with("New time: Short talk") && text.contains("answer once more"), "{subject} {text}");
}

#[tokio::test]
async fn an_answer_makes_a_waiting_mail_needless() {
    let w = World::start("invite-early").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(talk())).await.unwrap();
    mara.invite(event.id, &people(&[1, 3])).await.unwrap();
    ole.answer_invitation(ole.invitations().await.unwrap()[0].id, "accepted").await.unwrap();
    // Without a zone of their own people get the time as it is on the event.
    w.post.lock().unwrap().no_zones = true;
    assert_eq!(w.round(0).await, ["1 Invitation: Talk"]);
    let text = w.post.lock().unwrap().mails[0].2.clone();
    assert!(text.contains("10:00"), "{text}");
    // They still hear that it is off.
    mara.delete_event(event.id, &Target::default()).await.unwrap();
    assert_eq!(w.round(2).await, ["1 Cancelled: Talk", "3 Cancelled: Talk"]);
}

#[tokio::test]
async fn deleting_and_taking_back() {
    let w = World::start("invite-delete").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(talk())).await.unwrap();
    mara.invite(event.id, &people(&[3])).await.unwrap();
    // Taken back before the mail went out: nobody hears a thing.
    let guest = mara.get_event(event.id).await.unwrap().guests[0].id;
    mara.uninvite(event.id, guest).await.unwrap();
    assert_eq!(w.round(5).await, NONE);
    refused(mara.uninvite(event.id, guest).await, 404, "guest not found");

    mara.invite(event.id, &people(&[3])).await.unwrap();
    w.round(0).await;
    let id = ole.invitations().await.unwrap()[0].id;
    ole.answer_invitation(id, "accepted").await.unwrap();
    mara.delete_event(event.id, &Target::default()).await.unwrap();
    assert_eq!(w.titles(OLE).await, NONE);
    assert!(ole.invitations().await.unwrap().is_empty());
    refused(ole.answer_invitation(id, "accepted").await, 404, "invitation not found");
    assert_eq!(w.round(2).await, ["3 Cancelled: Talk"]);
    mara.restore_event(event.id).await.unwrap();
    assert_eq!(w.titles(OLE).await, ["Talk 2030-03-04T09:00:00"]);
    assert_eq!(w.round(2).await, ["3 Changed: Talk"]);

    let guest = mara.get_event(event.id).await.unwrap().guests[0].id;
    mara.uninvite(event.id, guest).await.unwrap();
    assert_eq!(w.titles(OLE).await, NONE);
    assert!(mara.get_event(event.id).await.unwrap().guests.is_empty());
    assert_eq!(w.round(2).await, ["3 No longer invited: Talk"]);
    // Everything is as before the first invitation.
    mara.invite(event.id, &people(&[3])).await.unwrap();
    assert_eq!(w.round(0).await, ["3 Invitation: Talk"]);
}

#[tokio::test]
async fn a_team_calendar_takes_its_guests_to_the_trash_and_back() {
    let w = World::start("invite-team").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let team = mara.create_calendar(&NewCalendar { name: "Team".into(), ..Default::default() }).await.unwrap();
    let event = mara.create_event(&NewEvent { calendar_id: Some(team.id), ..own(talk()) }).await.unwrap();
    // Whoever invites themself says yes with it.
    mara.invite(event.id, &people(&[2, 3])).await.unwrap();
    assert_eq!(w.titles(MARA).await, ["Talk 2030-03-04T09:00:00"]);
    assert_eq!(w.round(0).await, ["3 Invitation: Talk"]);
    ole.answer_invitation(ole.invitations().await.unwrap()[0].id, "accepted").await.unwrap();
    mara.delete_calendar(team.id).await.unwrap();
    assert_eq!((w.titles(OLE).await, w.titles(MARA).await), (vec![], vec![]));
    mara.restore_calendar(team.id).await.unwrap();
    assert_eq!((w.titles(OLE).await.len(), w.titles(MARA).await.len()), (1, 1));
}

#[tokio::test]
async fn a_series_cut_in_two_keeps_its_guests() {
    let w = World::start("invite-split").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(weekly("Team", "2030-03-04T09:00", "2030-03-04T10:00"))).await.unwrap();
    mara.invite(event.id, &people(&[3])).await.unwrap();
    w.round(0).await;
    ole.answer_invitation(ole.invitations().await.unwrap()[0].id, "accepted").await.unwrap();
    let from = Some("2030-03-18T09:00:00");
    let after = weekly("Team", "2030-03-18T15:00", "2030-03-18T16:00");
    let after = mara.update_event(event.id, &change("following", from, after)).await.unwrap();
    let all = ["Team 2030-03-04T09:00:00", "Team 2030-03-11T09:00:00", "Team 2030-03-18T15:00:00", "Team 2030-03-25T15:00:00"];
    assert_eq!(w.titles(OLE).await, all);
    assert_eq!(w.answers(MARA, event.id).await, ["User 3 accepted"], "the first part is as it was");
    assert_eq!(w.answers(MARA, after.id).await, ["User 3 open"]);
}

#[tokio::test]
async fn who_may_invite_whom() {
    let w = World::start("invite-who").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(talk())).await.unwrap();
    refused(mara.invite(event.id, &people(&[2])).await, 400, "guest-owns-calendar");
    refused(mara.invite(event.id, &people(&[4])).await, 400, "guest-unknown");
    refused(mara.invite(event.id, &outside("nobody")).await, 400, "guest-email-invalid");
    let many = Invite { emails: (0..=MAX_GUESTS).map(|i| format!("p{i}@example.org")).collect(), ..Default::default() };
    refused(mara.invite(event.id, &many).await, 400, "guests-too-many");
    refused(ole.invite(event.id, &people(&[1])).await, 404, "event not found");
    let past = mara.create_event(&own(fields("Past", "2020-03-04T09:00", "2020-03-04T10:00"))).await.unwrap();
    refused(mara.invite(past.id, &people(&[3])).await, 400, "event-over");
    assert!(mara.get_event(event.id).await.unwrap().guests.is_empty());

    // A colleague's address means the colleague.
    let invited = mara.invite(event.id, &outside("U3@example.com")).await.unwrap();
    assert_eq!((invited.guests[0].person_id, invited.guests[0].email.as_deref()), (Some(3), None));
    // An invitation is for one person.
    let id = ole.invitations().await.unwrap()[0].id;
    refused(w.client(ADMIN).answer_invitation(id, "accepted").await, 404, "invitation not found");
    refused(mara.answer_invitation(id, "accepted").await, 404, "invitation not found");
    assert_eq!(w.page(ADMIN, &format!("/invitations/{id}")).await.0, 404);
}

#[tokio::test]
async fn a_phone_sets_alarms_on_a_copy_and_nothing_else() {
    let w = World::start("invite-phone").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(talk())).await.unwrap();
    mara.invite(event.id, &people(&[3])).await.unwrap();
    let copy = ole.answer_invitation(1, "accepted").await.unwrap().event_id.unwrap();
    let made = reqwest::Client::new();
    let made = made.post(format!("{}/devices", w.base)).bearer_auth(OLE).form(&[("name", "Phone")]).send().await.unwrap();
    assert!(made.status().is_success());
    let password = w.post.lock().unwrap().passwords[0].1.password.clone();
    let ics = w.page(OLE, &format!("/api/v1/events/{copy}/ics")).await.1;
    let calendar = ole.get_event(copy).await.unwrap().calendar_id;
    let url = format!("{}/dav/calendars/{calendar}/{}.ics", w.base, event.uid);
    let alarm = "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nDESCRIPTION:x\r\nEND:VALARM\r\nEND:VEVENT";
    let sent = ics.replace("SUMMARY:Talk", "SUMMARY:Mine now").replace("END:VEVENT", alarm);
    let put = reqwest::Client::new().put(&url).basic_auth("u3@example.com", Some(&password)).body(sent).send().await.unwrap();
    assert!(put.status().is_success(), "{}", put.status());
    let kept = w.page(OLE, &format!("/api/v1/events/{copy}/ics")).await.1;
    assert!(kept.contains("TRIGGER:-PT10M") && kept.contains("SUMMARY:Talk"), "{kept}");
    // A change of the event leaves the alarm where it is.
    mara.update_event(event.id, &change("all", None, EventFields { title: "Next".into(), ..talk() })).await.unwrap();
    let kept = w.page(OLE, &format!("/api/v1/events/{copy}/ics")).await.1;
    assert!(kept.contains("TRIGGER:-PT10M") && kept.contains("SUMMARY:Next"), "{kept}");
    let gone = reqwest::Client::new().delete(&url).basic_auth("u3@example.com", Some(&password)).send().await.unwrap();
    assert!(gone.status().is_success());
    assert_eq!(w.answers(MARA, event.id).await, ["User 3 declined"]);
}

const TEAM: [&str; 4] = ["Team 2030-03-04T09:00:00", "Team 2030-03-11T09:00:00", "Team 2030-03-18T09:00:00", "Team 2030-03-25T09:00:00"];

fn team() -> EventFields {
    weekly("Team", "2030-03-04T09:00", "2030-03-04T10:00")
}

fn on(day: u8) -> String {
    format!("2030-03-{day:02}T09:00:00")
}

fn just(day: u8) -> Target {
    Target { scope: Some("one".into()), occurrence: Some(on(day)), etag: None }
}

#[tokio::test]
async fn single_dates_are_answered_apart_from_the_series() {
    let w = World::start("dates-colleague").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(team())).await.unwrap();
    mara.invite(event.id, &people(&[3])).await.unwrap();
    w.round(0).await;

    // Only one date of a series they haven't answered.
    let shown = ole.answer_invitation_date(1, &on(11), "accepted").await.unwrap();
    assert_eq!((shown.answer.as_str(), shown.dates[0].answer.as_str(), shown.dates[1].answer.as_str()), ("open", "open", "accepted"));
    assert_eq!(w.titles(OLE).await, [TEAM[1]]);
    ole.answer_invitation_date(1, &on(25), "maybe").await.unwrap();
    assert_eq!(w.titles(OLE).await, [TEAM[1], TEAM[3]]);
    assert_eq!(w.round(5).await, NONE, "a yes shows on the event");

    // An answer for all of it replaces them; then all but one.
    let copy = ole.answer_invitation(1, "accepted").await.unwrap().event_id.unwrap();
    assert_eq!(w.titles(OLE).await, TEAM);
    ole.answer_invitation_date(1, &on(11), "declined").await.unwrap();
    assert_eq!(w.titles(OLE).await, [TEAM[0], TEAM[2], TEAM[3]]);
    let at = async |day: u8| mara.get_occurrence(event.id, &on(day)).await.unwrap().guests[0].answer.clone();
    assert_eq!((at(11).await.as_str(), at(18).await.as_str()), ("declined", "accepted"));
    let all = mara.get_event(event.id).await.unwrap().guests.remove(0);
    assert_eq!((all.answer.as_str(), all.dates), ("accepted", vec![DateAnswer { occurrence: on(11), answer: "declined".into() }]));

    // Deleting a date from the copy declines it too. The organiser hears of
    // both in one mail, after a moment.
    ole.delete_event(copy, &just(18)).await.unwrap();
    refused(ole.delete_event(copy, &Target { scope: Some("following".into()), ..just(25) }).await, 400, "event-is-invitation");
    assert_eq!(w.titles(OLE).await, [TEAM[0], TEAM[3]]);
    assert_eq!(w.round(0).await, NONE);
    assert_eq!(w.round(2).await, ["2 User 3 hat für einzelne Termine geantwortet: Team"]);
    let text = w.post.lock().unwrap().mails[0].2.clone();
    assert_eq!(text.matches(": Abgesagt").count(), 2, "{text}");
    assert_eq!(w.round(5).await, NONE);

    // Free again at that time, and for the others still taken.
    let copy = ole.invitations().await.unwrap()[0].event_id.unwrap();
    assert_eq!(ole.get_occurrence(copy, &on(25)).await.unwrap().invitation.unwrap().answer, "accepted");
    // Changing one's mind is news as well.
    ole.answer_invitation_date(1, &on(11), "accepted").await.unwrap();
    assert_eq!(w.titles(OLE).await, [TEAM[0], TEAM[1], TEAM[3]]);
    assert_eq!(w.round(2).await.len(), 1);

    refused(ole.answer_invitation_date(1, &on(12), "accepted").await, 404, "occurrence not found");
    refused(ole.answer_invitation_date(1, "soon", "accepted").await, 404, "occurrence not found");
    // Declining all of it goes for every date.
    ole.answer_invitation(1, "declined").await.unwrap();
    assert_eq!(w.titles(OLE).await, NONE);
    assert_eq!(w.answers(MARA, event.id).await, ["User 3 declined"]);
    // And one date after that; deleting that copy declines only the date.
    ole.answer_invitation_date(1, &on(18), "accepted").await.unwrap();
    let copy = ole.invitations().await.unwrap()[0].event_id.unwrap();
    assert_eq!(w.titles(OLE).await, [TEAM[2]]);
    ole.delete_event(copy, &Target::default()).await.unwrap();
    assert_eq!(w.titles(OLE).await, NONE);
    let single = mara.create_event(&own(talk())).await.unwrap();
    mara.invite(single.id, &people(&[3])).await.unwrap();
    refused(ole.answer_invitation_date(2, &on(4), "accepted").await, 400, "ical-not-repeating");
}

#[tokio::test]
async fn answers_to_dates_follow_the_series() {
    let w = World::start("dates-changes").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(team())).await.unwrap();
    mara.invite(event.id, &people(&[3])).await.unwrap();
    ole.answer_invitation(1, "accepted").await.unwrap();
    ole.answer_invitation_date(1, &on(11), "declined").await.unwrap();
    ole.answer_invitation_date(1, &on(25), "declined").await.unwrap();

    // A new title, the trash and back: the declined dates stay out.
    let named = EventFields { title: "Crew".into(), ..team() };
    mara.update_event(event.id, &change("all", None, named)).await.unwrap();
    let left = ["Crew 2030-03-04T09:00:00", "Crew 2030-03-18T09:00:00"];
    assert_eq!(w.titles(OLE).await, left);
    mara.delete_event(event.id, &Target::default()).await.unwrap();
    mara.restore_event(event.id).await.unwrap();
    assert_eq!(w.titles(OLE).await, left);

    // Cut in two at the same time: both parts keep their answers.
    let rest = EventFields { title: "Late crew".into(), ..weekly("", "2030-03-18T09:00", "2030-03-18T10:00") };
    let after = mara.update_event(event.id, &change("following", Some(&on(18)), rest)).await.unwrap();
    assert_eq!(w.titles(OLE).await, ["Crew 2030-03-04T09:00:00", "Late crew 2030-03-18T09:00:00"]);
    let dates = async |id: i64| -> Vec<String> {
        mara.get_event(id).await.unwrap().guests.remove(0).dates.into_iter().map(|d| d.occurrence).collect()
    };
    assert_eq!((dates(event.id).await, dates(after.id).await), (vec![on(11)], vec![on(25)]));

    // A date that moves is another date, so the no to it is void.
    let moved = fields("Crew", "2030-03-12T09:00", "2030-03-12T10:00");
    mara.update_event(event.id, &change("one", Some(&on(11)), moved)).await.unwrap();
    assert_eq!(w.titles(OLE).await[1], "Crew 2030-03-12T09:00:00");
    // A new time for all asks again.
    let later = weekly("Late crew", "2030-03-18T15:00", "2030-03-18T16:00");
    mara.update_event(after.id, &change("all", None, later)).await.unwrap();
    assert_eq!((dates(after.id).await.len(), w.answers(MARA, after.id).await), (0, vec!["User 3 open".to_string()]));
    assert_eq!(w.titles(OLE).await.len(), 4, "until they answer, it stays in the calendar");
}

#[tokio::test]
async fn a_phone_declines_a_date() {
    let w = World::start("dates-phone").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let event = mara.create_event(&own(team())).await.unwrap();
    mara.invite(event.id, &people(&[3])).await.unwrap();
    let copy = ole.answer_invitation(1, "accepted").await.unwrap().event_id.unwrap();
    let made = reqwest::Client::new();
    let made = made.post(format!("{}/devices", w.base)).bearer_auth(OLE).form(&[("name", "Phone")]).send().await.unwrap();
    assert!(made.status().is_success());
    let password = w.post.lock().unwrap().passwords[0].1.password.clone();
    let calendar = ole.get_event(copy).await.unwrap().calendar_id;
    let url = format!("{}/dav/calendars/{calendar}/{}.ics", w.base, event.uid);
    let ics = async || w.page(OLE, &format!("/api/v1/events/{copy}/ics")).await.1;
    let put = async |body: String| {
        let put = reqwest::Client::new().put(&url).basic_auth("u3@example.com", Some(&password)).body(body).send().await.unwrap();
        assert!(put.status().is_success(), "{}", put.status());
    };
    let start = ics().await.lines().find(|l| l.starts_with("DTSTART;TZID")).unwrap().to_string();
    let without = start.replace("DTSTART", "EXDATE").replace("20300304", "20300311");
    let alarm = "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nDESCRIPTION:x\r\nEND:VALARM\r\nEND:VEVENT";
    put(ics().await.replace("SUMMARY:", &format!("{without}\r\nSUMMARY:")).replace("END:VEVENT", alarm)).await;
    assert_eq!(w.titles(OLE).await, [TEAM[0], TEAM[2], TEAM[3]]);
    assert_eq!(mara.get_occurrence(event.id, &on(11)).await.unwrap().guests[0].answer, "declined");
    assert!(ics().await.contains("TRIGGER:-PT10M"));
    // Ending the series there isn't theirs to do.
    let ended = ics().await.replace("FREQ=WEEKLY", "FREQ=WEEKLY;UNTIL=20300312T000000Z");
    put(ended).await;
    assert_eq!(w.titles(OLE).await, [TEAM[0], TEAM[2], TEAM[3]]);
}

// ---- People outside ----

async fn with_crm(name: &str) -> (World, Crm) {
    let (app, crm) = fake_crm().await;
    let w = World::among(name, vec![app]).await;
    assert_eq!(w.send(MARA, "/settings", &[("mailbox", "7")]).await.0, 403);
    assert_eq!(w.send(ADMIN, "/settings", &[("mailbox", "7")]).await, (303, "/settings?done=1".into()));
    assert!(w.page(ADMIN, "/settings").await.1.contains("office@example.com"));
    (w, crm)
}

fn path_in(text: &str) -> String {
    let at = text.find("/invitation/").unwrap();
    text[at..].split_whitespace().next().unwrap().to_string()
}

fn answer_mail(uid: &str, status: &str, sequence: i64, more: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nSEQUENCE:{sequence}\r\n{more}\
         ATTENDEE;PARTSTAT={status}:mailto:anna@example.org\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

#[tokio::test]
async fn someone_outside_answers_on_a_page() {
    let (w, crm) = with_crm("invite-outside").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&own(talk())).await.unwrap();
    mara.invite(event.id, &outside("Anna@example.org")).await.unwrap();
    assert_eq!(w.round(0).await, NONE);
    let (to, subject, text, kind, ics) = crm.lock().unwrap().mails.remove(0);
    assert_eq!((to.as_str(), subject.ends_with(": Talk")), ("anna@example.org", true));
    assert_eq!(kind, "text/calendar; method=REQUEST; charset=utf-8");
    assert!(text.contains("User 2") && text.contains("09:00–10:00 (Europe/Berlin)") && text.contains("Bring notes"), "{text}");
    assert!(ics.contains("ORGANIZER;CN=\"User 2\":mailto:office@example.com") && ics.contains(":mailto:anna@example.org"), "{ics}");
    assert!(!text.contains("u2@example.com") && !ics.contains("u2@example.com"), "addresses of colleagues stay inside");

    // Nobody signs in there, and looking answers nothing.
    let path = path_in(&text);
    let http = http();
    let page = http.get(format!("{}{path}", w.base)).send().await.unwrap();
    assert_eq!(page.headers()["cache-control"], "no-store");
    assert_eq!(page.headers()["referrer-policy"], "no-referrer");
    let page = page.text().await.unwrap();
    assert!(page.contains("Talk") && page.contains("Room 5") && !page.contains("/week"), "{page}");
    assert_eq!(w.answers(MARA, event.id).await, [" open"]);
    let sent = http.post(format!("{}{path}", w.base)).form(&[("answer", "accepted")]).send().await.unwrap();
    assert_eq!(sent.status(), 303);
    assert_eq!(w.answers(MARA, event.id).await, [" accepted"]);
    assert_eq!(w.round(0).await, ["2 anna@example.org hat zugesagt: Talk"]);
    let file = http.get(format!("{}{path}/event.ics", w.base)).send().await.unwrap().text().await.unwrap();
    assert!(file.contains("SUMMARY:Talk") && !file.contains("ATTENDEE"));
    for wrong in ["/invitation/x".to_string(), format!("/invitation/{}", "0".repeat(64))] {
        assert_eq!(http.get(format!("{}{wrong}", w.base)).send().await.unwrap().status(), 404);
    }
    assert_eq!(http.get(format!("{}/invitations/1", w.base)).send().await.unwrap().status(), 303, "colleagues sign in");

    // The cancellation reaches them, and the page is gone.
    mara.delete_event(event.id, &Target::default()).await.unwrap();
    w.round(2).await;
    let (_, _, text, kind, ics) = crm.lock().unwrap().mails.remove(0);
    assert!(kind.contains("method=CANCEL") && ics.contains("STATUS:CANCELLED") && !text.contains("/invitation/"), "{text}");
    assert_eq!(http.get(format!("{}{path}", w.base)).send().await.unwrap().status(), 404);
}

#[tokio::test]
async fn an_answer_by_mail_counts_only_for_who_sent_it() {
    let (w, crm) = with_crm("invite-reply").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&own(talk())).await.unwrap();
    mara.invite(event.id, &outside("anna@example.org")).await.unwrap();
    w.round(0).await;
    let stack = w.client(STACK);
    let reply = |from: &str, calendar: String| InvitationReply { from: from.into(), calendar };
    let yes = answer_mail(&event.uid, "ACCEPTED", 0, "");
    refused(mara.reply_by_mail(&reply("anna@example.org", yes.clone())).await, 403, "suite");
    let taken = async |r: InvitationReply| stack.reply_by_mail(&r).await.unwrap().taken;
    assert!(!taken(reply("eve@example.org", yes.clone())).await, "in someone else's name");
    assert!(!taken(reply("anna@example.org", answer_mail("other", "ACCEPTED", 0, ""))).await);
    assert!(!taken(reply("anna@example.org", answer_mail(&event.uid, "ACCEPTED", 0, "RECURRENCE-ID:20300304T080000Z\r\n"))).await);
    assert!(!taken(reply("anna@example.org", "hello".into())).await);
    assert_eq!(w.answers(MARA, event.id).await, [" open"]);
    assert!(taken(reply("Anna@Example.org", yes.clone())).await);
    assert_eq!(w.answers(MARA, event.id).await, [" accepted"]);

    // An older mail that arrives late doesn't undo a newer one.
    let old = answer_mail(&event.uid, "DECLINED", 0, "DTSTAMP:20200101T000000Z\r\n");
    assert!(taken(reply("anna@example.org", old)).await);
    assert_eq!(w.answers(MARA, event.id).await, [" accepted"]);
    // A yes to the old time is no yes to the new one.
    mara.update_event(event.id, &change("all", None, fields("Talk", "2030-03-05T09:00", "2030-03-05T10:00"))).await.unwrap();
    assert!(!taken(reply("anna@example.org", yes)).await);
    assert_eq!(w.answers(MARA, event.id).await, [" open"]);
    w.round(2).await;
    let ics = crm.lock().unwrap().mails.pop().unwrap().4;
    assert!(ics.contains("SEQUENCE:1\r\n"), "{ics}");
    assert!(taken(reply("anna@example.org", answer_mail(&event.uid, "TENTATIVE", 1, ""))).await);
    assert_eq!(w.answers(MARA, event.id).await, [" maybe"]);
}

#[tokio::test]
async fn someone_outside_answers_for_single_dates() {
    let (w, crm) = with_crm("dates-outside").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&own(team())).await.unwrap();
    mara.invite(event.id, &outside("anna@example.org")).await.unwrap();
    w.round(0).await;
    let path = path_in(&crm.lock().unwrap().mails.remove(0).2);
    let (http, url) = (http(), format!("{}{path}", w.base));
    let post = async |form: &[(&str, &str)]| {
        let sent = http.post(&url).form(form).send().await.unwrap();
        (sent.status().as_u16(), sent.headers().get("location").map(|l| l.to_str().unwrap().to_string()))
    };
    let day = on(11);
    assert_eq!(post(&[("answer", "accepted")]).await.0, 303);
    let (status, to) = post(&[("answer", "declined"), ("occurrence", &day)]).await;
    assert_eq!((status, to.unwrap()), (303, format!("{path}?done=1&occurrence={day}")));
    assert_eq!(post(&[("answer", "declined"), ("occurrence", "2030-03-12T09:00:00")]).await.0, 404);
    let page = http.get(format!("{url}?done=1&occurrence={day}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains(&format!("value=\"{day}\" selected")) && page.contains("You declined for"), "{page}");
    let at = async |day: u8| mara.get_occurrence(event.id, &on(day)).await.unwrap().guests[0].answer.clone();
    assert_eq!((at(4).await.as_str(), at(11).await.as_str()), ("accepted", "declined"));

    // By mail, with the time as another program writes it.
    let stack = w.client(STACK);
    let taken = async |more: &str| {
        let calendar = answer_mail(&event.uid, "DECLINED", 0, more);
        stack.reply_by_mail(&InvitationReply { from: "anna@example.org".into(), calendar }).await.unwrap().taken
    };
    assert!(taken("RECURRENCE-ID:20300318T080000Z\r\n").await);
    assert!(!taken("RECURRENCE-ID:20300319T080000Z\r\n").await, "no such date, so people read it");
    assert_eq!((at(18).await.as_str(), at(25).await.as_str()), ("declined", "accepted"));
    assert_eq!(w.round(2).await.len(), 2, "one for the series, one for the dates");

    // The next mail tells their program what they answered.
    mara.update_event(event.id, &change("all", None, EventFields { title: "Crew".into(), ..team() })).await.unwrap();
    w.round(2).await;
    let ics = crm.lock().unwrap().mails.pop().unwrap().4;
    assert_eq!((ics.matches("PARTSTAT=ACCEPTED").count(), ics.matches("PARTSTAT=DECLINED").count()), (1, 2), "{ics}");
}

#[tokio::test]
async fn a_mail_that_fails_is_tried_again_and_then_shown() {
    let (w, crm) = with_crm("invite-fails").await;
    let mara = w.client(MARA);
    let event = mara.create_event(&own(talk())).await.unwrap();
    crm.lock().unwrap().refuse = Some(502);
    mara.invite(event.id, &outside("anna@example.org")).await.unwrap();
    let mail = async || mara.get_event(event.id).await.unwrap().guests[0].mail.clone();
    w.round(0).await;
    assert_eq!(mail().await, "waiting");
    w.round(6).await;
    w.round(12).await;
    assert_eq!(mail().await, "failed");
    assert!(w.page(MARA, &format!("/events/{}", event.id)).await.1.contains("/invitation/"), "to pass on by hand");
    crm.lock().unwrap().refuse = None;
    mara.invite(event.id, &outside("anna@example.org")).await.unwrap();
    w.round(0).await;
    assert_eq!((mail().await.as_str(), crm.lock().unwrap().mails.len()), ("sent", 1));
}

#[tokio::test]
async fn without_a_mailbox_the_address_is_passed_on_by_hand() {
    let w = World::start("invite-by-hand").await;
    let mara = w.client(MARA);
    let team = mara.create_calendar(&NewCalendar { name: "Team".into(), ..Default::default() }).await.unwrap();
    let event = mara.create_event(&NewEvent { calendar_id: Some(team.id), ..own(talk()) }).await.unwrap();
    let guest = mara.invite(event.id, &outside("anna@example.org")).await.unwrap().guests.remove(0);
    assert_eq!(guest.mail, "not_sent");
    let path = path_in(&guest.answer_url.unwrap());
    let sent = http().post(format!("{}{path}", w.base)).form(&[("answer", "maybe")]).send().await.unwrap();
    assert_eq!(sent.status(), 303);
    assert_eq!(w.answers(MARA, event.id).await, [" maybe"]);
    // Whoever only reads the event doesn't get the address.
    let mine = mara.create_event(&own(talk())).await.unwrap();
    mara.invite(mine.id, &outside("anna@example.org")).await.unwrap();
    let calendar = mara.get_event(mine.id).await.unwrap().calendar_id;
    mara.set_calendar_access(calendar, &CalendarAccess { share: Some("read".into()), group_ids: None }).await.unwrap();
    let read = w.client(OLE).get_event(mine.id).await.unwrap();
    assert_eq!((read.guests.len(), read.guests[0].answer_url.as_deref()), (1, None));
}

// ---- Pages ----

#[tokio::test]
async fn the_pages_invite_answer_and_compare() {
    let w = World::start("invite-pages").await;
    w.page(OLE, "/week").await;
    let start =
        [("title", "Plan"), ("start_date", "2030-03-04"), ("start_time", "09:00"), ("end_date", "2030-03-04"), ("end_time", "10:00")];
    let mut form = start.to_vec();
    form.extend([("with_3", "1"), ("guests", "anna@example.org, ben@example.org")]);
    let calendar = w.client(MARA).list_calendars().await.unwrap().iter().find(|c| c.own).unwrap().id.to_string();
    form.push(("calendar", &calendar));
    assert_eq!(w.send(MARA, "/events", &form).await.0, 303);
    let page = w.page(MARA, "/events/1").await.1;
    for part in ["User 3", "anna@example.org", "ben@example.org", "guest"] {
        assert!(page.contains(part), "{part}");
    }
    assert!(w.page(OLE, "/week").await.1.contains("/invitations\""));
    assert!(w.page(OLE, "/invitations").await.1.contains("Plan"));
    assert!(w.page(OLE, "/invitations/1").await.1.contains("User 2"));
    assert_eq!(w.send(OLE, "/invitations/1", &[("answer", "accepted")]).await, (303, "/invitations/1".into()));
    let copy = w.client(OLE).invitations().await.unwrap()[0].event_id.unwrap();
    let page = w.page(OLE, &format!("/events/{copy}")).await.1;
    assert!(page.contains("value=\"declined\"") && !page.contains("/edit"));
    assert_eq!(w.page(OLE, &format!("/events/{copy}/edit")).await.0, 400);
    assert_eq!(w.send(MARA, "/events/1/guests", &[]).await.0, 422);
    assert_eq!(w.send(MARA, "/events/1/guests", &[("remove", "2")]).await.0, 303);
    assert!(!w.page(MARA, "/events/1").await.1.contains("anna@example.org"));

    // A series: one date on the invitation's page, or on the date's own.
    let event = w.client(MARA).create_event(&own(weekly("Weekly", "2030-04-01T09:00", "2030-04-01T10:00"))).await.unwrap();
    let guest = w.client(MARA).invite(event.id, &people(&[3])).await.unwrap().guests[0].id;
    let page = format!("/invitations/{guest}");
    assert!(w.page(OLE, &page).await.1.contains("<option value=\"2030-04-08T09:00:00\">"));
    let day = ("occurrence", "2030-04-08T09:00:00");
    let there = format!("{page}?occurrence=2030-04-08T09:00:00");
    assert_eq!(w.send(OLE, &page, &[("answer", "accepted"), day]).await, (303, there.clone()));
    let text = w.page(OLE, &there).await.1;
    assert!(text.contains("You accepted for") && text.contains("(Accepted)") && text.contains("Only the dates you accepted"), "{text}");
    let copy = w.client(OLE).invitations().await.unwrap().iter().find(|i| i.id == guest).unwrap().event_id.unwrap();
    let text = w.page(OLE, &format!("/events/{copy}?occurrence=2030-04-08T09:00:00")).await.1;
    assert!(text.contains("name=\"scope\" value=\"one\" checked"), "{text}");
    let whole = [("answer", "accepted"), day, ("scope", "all")];
    assert_eq!(w.send(OLE, &page, &whole).await, (303, page.clone()));
    assert_eq!(w.send(OLE, &page, &[("answer", "declined"), day, ("scope", "one")]).await, (303, there));
    assert!(w.page(MARA, &format!("/events/{}", event.id)).await.1.contains("(Declined)"));

    // Side by side: Ole's calendar shows only that he is busy.
    let free = w.page(ADMIN, "/free?date=2030-03-04&with_2=1&with_3=1&length=60").await.1;
    assert!(!free.contains("Plan"), "{free}");
    assert!(free.contains("08:00–09:00") && free.contains("10:00–18:00"), "{free}");
    assert!(free.contains("/events/new?date=2030-03-04&amp;time=10:00&amp;length=60&amp;with=2,3"), "{free}");
    assert_eq!(w.page(GUEST, "/free").await.0, 403);
    let new = w.page(ADMIN, "/events/new?date=2030-03-04&time=10:00&length=90&with=2,3").await.1;
    assert!(new.contains("value=\"11:30\"") && new.contains("name=\"with_3\" value=\"1\" checked"));
}
