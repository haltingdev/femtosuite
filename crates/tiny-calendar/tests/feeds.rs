//! Subscriptions at a secret address (ADR 83): what a program gets there,
//! and when it gets nothing any more.

#[expect(dead_code, reason = "the other tests use the rest")]
mod common;

use common::*;
use jiff::{Timestamp, ToSpan};
use tiny_calendar_client::api::*;
use tiny_ical::{read_file, ReadFile};

/// A day this many days from now, since a feed goes by the clock.
fn day(from_now: i64) -> String {
    let today = jiff::tz::TimeZone::get("Europe/Berlin").unwrap().to_datetime(Timestamp::now()).date();
    today.checked_add(from_now.days()).unwrap().to_string()
}

fn at(title: &str, from_now: i64) -> EventFields {
    let day = day(from_now);
    fields(title, &format!("{day}T09:00"), &format!("{day}T10:00"))
}

fn path(feed: &Feed) -> String {
    let url = feed.url.as_deref().unwrap();
    url[url.find("/feed/").unwrap()..].to_string()
}

fn titles(text: &str) -> Vec<String> {
    let mut all: Vec<String> = read_file(text).unwrap_or_else(|_| ReadFile::default()).series.iter().map(|s| s.details().title).collect();
    all.sort();
    all
}

impl World {
    /// As a program does it: without any sign-in.
    async fn fetch(&self, path: &str) -> (u16, String) {
        let r = http().get(format!("{}{path}", self.base)).send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn own(&self, token: &str) -> i64 {
        self.client(token).list_calendars().await.unwrap().into_iter().find(|c| c.own).unwrap().id
    }

    async fn share(&self, share: &str) {
        let own = self.own(MARA).await;
        self.client(MARA).set_calendar_access(own, &CalendarAccess { share: Some(share.into()), group_ids: None }).await.unwrap();
    }
}

#[tokio::test]
async fn it_shows_ones_own_calendar_without_signing_in() {
    let w = World::start("feed-own").await;
    let mara = w.client(MARA);
    let own = w.own(MARA).await;
    assert_eq!(mara.get_feed(own).await.unwrap(), None);
    mara.create_event(&own_event(weekly("Team", &format!("{}T09:00", day(-30)), &format!("{}T10:00", day(-30))))).await.unwrap();
    mara.create_event(&own_event(EventFields { private: true, ..at("Doctor", 3) })).await.unwrap();
    mara.create_event(&own_event(at("Long ago", -500))).await.unwrap();
    let gone = mara.create_event(&own_event(at("Deleted", 4))).await.unwrap();
    mara.delete_event(gone.id, &Target::default()).await.unwrap();

    let feed = mara.create_feed(own).await.unwrap();
    let (status, text) = w.fetch(&path(&feed)).await;
    assert_eq!(status, 200);
    assert_eq!(titles(&text), ["Doctor", "Team"]);
    assert!(text.contains("RRULE:FREQ=WEEKLY") && text.contains("X-WR-CALNAME:Mein Kalender"), "{text}");
    // The address shows once, and only its hash is stored.
    let seen = mara.get_feed(own).await.unwrap().unwrap();
    assert!(seen.url.is_none() && seen.used_at.is_some());
    let token = path(&feed).trim_start_matches("/feed/").trim_end_matches(".ics").to_string();
    let stored: String = sqlx::query_scalar("SELECT token_hash FROM feeds").fetch_one(&w.state.pool).await.unwrap();
    assert_ne!(stored, token);
    assert_eq!(w.fetch(&format!("/feed/{stored}.ics")).await.0, 404);

    // Unchanged: nothing is sent again.
    let get = |etag: String| http().get(format!("{}{}", w.base, path(&feed))).header("if-none-match", etag).send();
    let first = get(String::new()).await.unwrap();
    let head = |name: &str| first.headers()[name].to_str().unwrap().to_string();
    assert_eq!(head("content-type"), "text/calendar; charset=utf-8");
    assert_eq!((head("cache-control"), head("x-robots-tag")), ("private, no-cache".into(), "noindex".into()));
    assert_eq!(get(head("etag")).await.unwrap().status(), 304);
    mara.create_event(&own_event(at("New", 5))).await.unwrap();
    assert_eq!(get(head("etag")).await.unwrap().status(), 200);
}

fn own_event(event: EventFields) -> NewEvent {
    common::own(event)
}

#[tokio::test]
async fn it_shows_no_more_than_its_person_may_see() {
    let w = World::start("feed-rights").await;
    let (mara, ole) = (w.client(MARA), w.client(OLE));
    let hers = w.own(MARA).await;
    let secret = mara.create_event(&own_event(EventFields { private: true, ..at("Doctor", 3) })).await.unwrap();
    mara.create_event(&own_event(at("Team", 4))).await.unwrap();
    mara.create_event(&own_event(EventFields { free: true, ..at("Birthday", 5) })).await.unwrap();
    let start = day(6);
    let whole = EventFields { time: EventTime { all_day: true, start: start.clone(), end: start, ..Default::default() }, ..at("Fair", 6) };
    mara.create_event(&own_event(whole)).await.unwrap();

    // Only busy: hours, without a word about what is on.
    let feed = path(&ole.create_feed(hers).await.unwrap());
    let (_, busy) = w.fetch(&feed).await;
    assert_eq!(titles(&busy), ["Busy", "Busy", "Busy"], "free time isn't taken");
    let nothing = ["Doctor", "Team", "Birthday", "Fair", "Room 5", "Bring notes", secret.uid.as_str()];
    for word in nothing {
        assert!(!busy.contains(word), "{word} in {busy}");
    }
    let whole_day = read_file(&busy).unwrap().series.iter().filter(|s| s.when().unwrap().all_day()).count();
    assert_eq!(whole_day, 1, "New York's days: {busy}");
    assert_eq!(w.fetch(&feed).await.1, busy, "the same each time");

    // The same address follows what is shared.
    w.share("read").await;
    let (_, read) = w.fetch(&feed).await;
    assert_eq!(titles(&read), ["Birthday", "Busy", "Fair", "Team"]);
    assert!(!read.contains("Doctor") && !read.contains(&secret.uid));
    w.share("busy").await;
    assert_eq!(w.fetch(&feed).await.1, busy);

    // Guests see nothing of a person's calendar, and other apps are nobody.
    refused(w.client(GUEST).create_feed(hers).await, 404, "");
    refused(w.client(STACK).create_feed(hers).await, 403, "only for people");
    refused(ole.create_feed(99).await, 404, "");
}

#[tokio::test]
async fn it_ends_with_the_account_the_group_or_the_calendar() {
    let w = World::start("feed-end").await;
    let admin = w.client(ADMIN);
    let team = admin.create_calendar(&NewCalendar { name: "Office".into(), color: None, group_ids: vec![10] }).await.unwrap();
    admin.create_event(&NewEvent { calendar_id: Some(team.id), ..own_event(at("Move", 3)) }).await.unwrap();
    let guest = path(&w.client(GUEST).create_feed(team.id).await.unwrap());
    let mara = path(&w.client(MARA).create_feed(team.id).await.unwrap());
    assert_eq!(titles(&w.fetch(&guest).await.1), ["Move"]);
    assert_ne!(guest, mara);

    // Out of the group, and in again.
    let groups = |ids: Vec<i64>| CalendarAccess { share: None, group_ids: Some(ids) };
    admin.set_calendar_access(team.id, &groups(vec![20])).await.unwrap();
    assert_eq!(w.fetch(&mara).await.0, 404);
    admin.set_calendar_access(team.id, &groups(vec![10])).await.unwrap();
    assert_eq!(w.fetch(&mara).await.0, 200);
    // To the trash and back.
    admin.delete_calendar(team.id).await.unwrap();
    assert_eq!(w.fetch(&mara).await.0, 404);
    admin.restore_calendar(team.id).await.unwrap();
    assert_eq!(w.fetch(&mara).await.0, 200);

    // tiny-auth is away: an error, so that programs keep what they have.
    let answer = |a| w.post.lock().unwrap().no_person = a;
    for away in [(500, ""), (404, "")] {
        answer(Some(away));
        assert_eq!(w.fetch(&mara).await.0, 503);
    }
    // The account is gone, and the address with it.
    answer(Some((404, r#"{"error":"user not found"}"#)));
    assert_eq!(w.fetch(&mara).await.0, 404);
    answer(None);
    assert_eq!(w.fetch(&mara).await.0, 404);
    assert_eq!(w.fetch(&guest).await.0, 200, "the others' stay");
}

#[tokio::test]
async fn the_page_makes_replaces_and_removes_it() {
    let w = World::start("feed-pages").await;
    let own = w.own(MARA).await;
    let page = format!("/calendars/{own}/feed");
    assert!(w.page(MARA, "/calendars").await.1.contains(&format!("href=\"{page}\"")));
    let (status, text) = w.page(MARA, &page).await;
    assert!(status == 200 && text.contains("Create address") && !text.contains("/feed/delete"), "{text}");

    let address = |html: &str| {
        let from = html.find("/feed/").map(|_| html.find("value=\"http").unwrap() + 7).unwrap();
        let url = &html[from..from + html[from..].find('"').unwrap()];
        url[url.find("/feed/").unwrap()..].to_string()
    };
    let (status, text) = w.send(MARA, &page, &[]).await;
    assert!(status == 200 && text.contains("href=\"webcal://"), "{text}");
    let first = address(&text);
    assert_eq!(w.fetch(&first).await.0, 200);
    let (_, text) = w.page(MARA, &page).await;
    assert!(!text.contains(&first) && text.contains("Replace with a new one"), "{text}");

    let second = address(&w.send(MARA, &page, &[]).await.1);
    assert_eq!((w.fetch(&first).await.0, w.fetch(&second).await.0), (404, 200));
    assert_eq!(w.send(MARA, &format!("{page}/delete"), &[]).await, (303, page.clone()));
    assert_eq!(w.fetch(&second).await.0, 404);
    // Someone else's address can't be touched, and a cookie opens nothing.
    let hers = w.client(MARA).create_feed(own).await.unwrap();
    w.client(OLE).remove_feed(own).await.unwrap();
    assert_eq!(w.fetch(&path(&hers)).await.0, 200);
    assert_eq!(w.page(MARA, "/feed/nothing.ics").await.0, 404);
    assert_eq!(w.fetch(&page).await.0, 303, "the page itself needs a sign-in");
}
