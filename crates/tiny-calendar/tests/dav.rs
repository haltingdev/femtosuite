//! Calendar programs over CalDAV (ADR 92), as they talk to us.

#[expect(dead_code, reason = "the other tests use the rest")]
mod common;

use common::*;
use reqwest::Method;
use tiny_auth_client::api::{NewAppPassword, SCOPE_CALENDAR};
use tiny_calendar_client::api::*;

const ALL: &str = "";

/// What a program got.
#[derive(Debug)]
struct Got {
    status: u16,
    etag: Option<String>,
    text: String,
}

/// A program of one person.
struct Phone<'a> {
    w: &'a World,
    user: String,
    password: String,
}

/// One response of a multistatus: address, its own status, and its
/// properties by local name with their status.
struct Entry {
    href: String,
    gone: bool,
    props: Vec<(String, String, bool)>,
}

impl Entry {
    fn get(&self, name: &str) -> &str {
        let found = self.props.iter().find(|(n, _, ok)| n == name && *ok);
        &found.unwrap_or_else(|| panic!("{name} is missing at {}", self.href)).1
    }
}

fn entries(xml: &str) -> Vec<Entry> {
    let doc = roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("{e}: {xml}"));
    let is = |name: &'static str| move |n: &roxmltree::Node| n.tag_name().name() == name && n.tag_name().namespace() == Some("DAV:");
    let one = |r: roxmltree::Node| {
        let status = |n: roxmltree::Node| n.children().find(is("status")).and_then(|s| s.text().map(str::to_string)).unwrap_or_default();
        let mut props = Vec::new();
        for stat in r.children().filter(is("propstat")) {
            let ok = status(stat).contains("200");
            for p in stat.children().find(is("prop")).unwrap().children().filter(roxmltree::Node::is_element) {
                let below: Vec<&str> = p.descendants().skip(1).filter(|n| n.is_element()).map(|n| n.tag_name().name()).collect();
                let text: String = p.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
                props.push((
                    p.tag_name().name().to_string(),
                    format!("{text}{}", below.iter().map(|n| format!("<{n}>")).collect::<String>()),
                    ok,
                ));
            }
        }
        Entry { href: r.children().find(is("href")).unwrap().text().unwrap().to_string(), gone: status(r).contains("404"), props }
    };
    doc.root_element().children().filter(is("response")).map(one).collect()
}

fn token(xml: &str) -> String {
    let doc = roxmltree::Document::parse(xml).unwrap();
    let found = doc.root_element().children().find(|n| n.tag_name().name() == "sync-token");
    found.and_then(|n| n.text()).unwrap().to_string()
}

fn prop(names: &str) -> String {
    let inside: String = names.split_whitespace().map(|n| format!("<{n}/>")).collect();
    format!(
        r#"<d:prop xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:s="http://calendarserver.org/ns/" xmlns:a="http://apple.com/ns/ical/">{inside}</d:prop>"#
    )
}

fn sync(token: &str) -> String {
    format!(
        r#"<d:sync-collection xmlns:d="DAV:"><d:sync-token>{token}</d:sync-token><d:sync-level>1</d:sync-level>{}</d:sync-collection>"#,
        prop("d:getetag")
    )
}

fn query(range: &str) -> String {
    format!(
        r#"<c:calendar-query xmlns:c="urn:ietf:params:xml:ns:caldav">{}<c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT">{range}</c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#,
        prop("d:getetag c:calendar-data")
    )
}

/// As a phone writes it, with things we don't know.
fn ics(uid: &str, title: &str, day: &str, more: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Phone//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20260101T000000Z\r\n\
         DTSTART:{day}T090000Z\r\nDTEND:{day}T100000Z\r\nSUMMARY:{title}\r\nX-PHONE-COLOR:7\r\n{more}END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

const ALARM: &str = "BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Ring\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n";

impl World {
    async fn phone(&self, token: &str) -> Phone<'_> {
        let made = self
            .state
            .auth
            .create_app_password(token, &NewAppPassword { name: "Phone".into(), scope: SCOPE_CALENDAR.into() })
            .await
            .unwrap();
        let who = [ADMIN, MARA, OLE, GUEST].iter().position(|t| *t == token).unwrap() + 1;
        Phone { w: self, user: format!("u{who}@example.com"), password: made.password }
    }

    async fn own(&self, token: &str) -> i64 {
        self.client(token).list_calendars().await.unwrap().into_iter().find(|c| c.own).unwrap().id
    }

    async fn share(&self, share: &str) {
        let own = self.own(MARA).await;
        self.client(MARA).set_calendar_access(own, &CalendarAccess { share: Some(share.into()), group_ids: None }).await.unwrap();
    }
}

impl Phone<'_> {
    async fn ask(&self, method: &str, path: &str, head: &[(&str, &str)], body: String) -> Got {
        let mut req = http().request(Method::from_bytes(method.as_bytes()).unwrap(), format!("{}{path}", self.w.base));
        req = req.basic_auth(&self.user, Some(&self.password)).body(body);
        for (name, value) in head {
            req = req.header(*name, *value);
        }
        let r = req.send().await.unwrap();
        let etag = r.headers().get("etag").map(|v| v.to_str().unwrap().to_string());
        Got { status: r.status().as_u16(), etag, text: r.text().await.unwrap() }
    }

    async fn find(&self, path: &str, depth: &str, names: &str) -> Vec<Entry> {
        let body = if names.is_empty() { String::new() } else { format!(r#"<d:propfind xmlns:d="DAV:">{}</d:propfind>"#, prop(names)) };
        let got = self.ask("PROPFIND", path, &[("depth", depth)], body).await;
        assert_eq!(got.status, 207, "{path}: {}", got.text);
        entries(&got.text)
    }

    async fn report(&self, path: &str, body: String) -> Got {
        self.ask("REPORT", path, &[("depth", "1")], body).await
    }

    async fn put(&self, path: &str, head: &[(&str, &str)], ics: String) -> Got {
        self.ask("PUT", path, head, ics).await
    }

    /// Changes since a token as `name` or `-name`, and the next token.
    async fn changes(&self, calendar: &str, since: &str) -> (Vec<String>, String) {
        let got = self.report(calendar, sync(since)).await;
        assert_eq!(got.status, 207, "{}", got.text);
        let short = |e: &Entry| format!("{}{}", if e.gone { "-" } else { "" }, e.href.rsplit('/').next().unwrap());
        (entries(&got.text).iter().map(short).collect(), token(&got.text))
    }
}

fn path(calendar: i64) -> String {
    format!("/dav/calendars/{calendar}/")
}

#[tokio::test]
async fn a_program_finds_the_calendars_from_the_host_alone() {
    let w = World::start("dav-find").await;
    let hers = w.own(MARA).await;
    let team =
        w.client(ADMIN).create_calendar(&NewCalendar { name: "Büro & <Co>".into(), color: None, group_ids: vec![10] }).await.unwrap();
    let other = w.client(ADMIN).create_calendar(&NewCalendar { name: "Board".into(), color: None, group_ids: vec![20] }).await.unwrap();
    let ole = w.own(OLE).await;

    let r = http().request(Method::from_bytes(b"PROPFIND").unwrap(), format!("{}/.well-known/caldav", w.base)).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["location"].to_str().unwrap()), (301, "/dav/"));

    let mara = w.phone(MARA).await;
    let root = mara.find("/dav/", "0", "d:current-user-principal d:unheard-of").await;
    let me = root[0].get("current-user-principal").trim_end_matches("<href>").to_string();
    assert_eq!(root[0].props.len(), 2);
    let person = mara.find(&me, "0", "c:calendar-home-set c:calendar-user-address-set d:displayname").await;
    assert_eq!(person[0].get("calendar-user-address-set"), "mailto:u2@example.com<href>");
    let home = person[0].get("calendar-home-set").trim_end_matches("<href>").to_string();

    let all =
        mara.find(&home, "1", "d:resourcetype d:displayname a:calendar-color s:getctag d:sync-token d:current-user-privilege-set").await;
    let paths: Vec<&str> = all.iter().map(|e| e.href.as_str()).collect();
    assert_eq!(paths, [home.as_str(), &path(hers), &path(team.id)], "her own first; not {} or the busy times of {ole}", other.id);
    assert_eq!(all[1].get("displayname"), "Mein Kalender");
    assert_eq!(all[2].get("displayname"), "Büro & <Co>");
    assert!(all[1].get("resourcetype").contains("<calendar>") && !all[0].get("resourcetype").contains("<calendar>"));
    assert!(all[1].get("current-user-privilege-set").contains("<write>"));
    assert_eq!(all[1].get("getctag"), all[1].get("sync-token"));
    assert_eq!(mara.find(&home, "0", "d:displayname").await.len(), 1);

    let options = mara.ask("OPTIONS", "/dav/", &[], String::new()).await;
    assert_eq!(options.status, 200);
}

#[tokio::test]
async fn only_an_app_password_opens_it() {
    let w = World::start("dav-door").await;
    let mara = w.phone(MARA).await;
    let ask = |req: reqwest::RequestBuilder| async { req.send().await.unwrap() };
    let url = format!("{}/dav/calendars/", w.base);
    let propfind = || http().request(Method::from_bytes(b"PROPFIND").unwrap(), &url);
    // Not the session of the browser, in no form.
    for req in [
        propfind(),
        propfind().bearer_auth(MARA),
        propfind().bearer_auth(STACK),
        propfind().header("cookie", format!("tiny_session={MARA}")),
        propfind().basic_auth("u2@example.com", Some(MARA)),
        propfind().basic_auth("u1@example.com", Some(&mara.password)),
        propfind().header("authorization", "Basic %%%"),
    ] {
        let r = ask(req).await;
        assert_eq!(r.status(), 401);
        assert!(r.headers()["www-authenticate"].to_str().unwrap().starts_with("Basic "));
    }
    assert_eq!(ask(propfind().basic_auth("U2@Example.com", Some(&mara.password))).await.status(), 207);
    // Nor does the app password open anything else.
    for path in ["/week", "/api/v1/calendars"] {
        let r = ask(http().get(format!("{}{path}", w.base)).basic_auth("u2@example.com", Some(&mara.password))).await;
        assert_ne!(r.status(), 200, "{path}");
    }
    // tiny-auth has trouble: not a wrong password.
    w.post.lock().unwrap().no_passwords = Some(500);
    let r = ask(propfind().basic_auth("u3@example.com", Some("test-test-test-test-9999"))).await;
    assert_eq!(r.status(), 503);
}

#[tokio::test]
async fn an_event_goes_back_and_forth_with_all_that_is_in_it() {
    let w = World::start("dav-both").await;
    let calendar = path(w.own(MARA).await);
    let phone = w.phone(MARA).await;
    let at = format!("{calendar}Some%20Name.ics");
    assert_eq!(phone.put(&at, &[("if-none-match", "*")], ics("a@phone", "Dentist", "20260601", ALARM)).await.status, 201);
    // On our pages it is there like any other.
    let entry = w.client(MARA).entries(&window("2026-06-01", "2026-06-02")).await.unwrap();
    assert_eq!(shown(&entry), ["Dentist 2026-06-01T09:00:00"]);

    let got = phone.ask("GET", &at, &[], String::new()).await;
    assert!(got.text.contains("X-PHONE-COLOR:7") && got.text.contains("BEGIN:VALARM"), "{}", got.text);
    let etag = got.etag.unwrap();
    let listed = phone.find(&calendar, "1", "d:getetag d:getcontenttype").await;
    assert_eq!((listed[1].href.as_str(), listed[1].get("getetag")), (at.as_str(), etag.as_str()), "under the name the phone chose");

    // Twice the same, or changed behind its back.
    assert_eq!(phone.put(&at, &[("if-none-match", "*")], ics("a@phone", "X", "20260601", "")).await.status, 412);
    assert_eq!(phone.put(&at, &[("if-match", "\"old\"")], ics("a@phone", "X", "20260601", "")).await.status, 412);
    assert_eq!(phone.put(&at, &[("if-match", &etag)], ics("a@phone", "Doctor", "20260602", "")).await.status, 204);
    assert_eq!(phone.put(&at, &[("if-match", &etag)], ics("a@phone", "X", "20260601", "")).await.status, 412);
    let entry = w.client(MARA).entries(&window("2026-06-01", "2026-06-05")).await.unwrap();
    assert_eq!(shown(&entry), ["Doctor 2026-06-02T09:00:00"]);

    // The same event at a second address, and another one at the first.
    let twice = phone.put(&format!("{calendar}b.ics"), &[], ics("a@phone", "X", "20260601", "")).await;
    assert!(twice.status == 409 && twice.text.contains("no-uid-conflict") && twice.text.contains(&at), "{}", twice.text);
    assert_eq!(phone.put(&at, &[], ics("b@phone", "X", "20260601", "")).await.status, 409);

    // Ours is found by its uid, and deleting puts it into the trash.
    let made = w.client(MARA).create_event(&own(fields("Lunch", "2026-06-03T12:00", "2026-06-03T13:00"))).await.unwrap();
    let ours = format!("{calendar}{}.ics", made.uid);
    let etag = phone.ask("GET", &ours, &[], String::new()).await.etag.unwrap();
    assert_eq!(phone.ask("DELETE", &ours, &[("if-match", "\"old\"")], String::new()).await.status, 412);
    assert_eq!(phone.ask("DELETE", &ours, &[("if-match", &etag)], String::new()).await.status, 204);
    assert_eq!(phone.ask("DELETE", &ours, &[], String::new()).await.status, 404);
    assert!(w.page(MARA, "/trash").await.1.contains("Lunch"));
}

#[tokio::test]
async fn what_isnt_an_event_or_too_much_is_refused() {
    let w = World::start("dav-refuse").await;
    let calendar = path(w.own(MARA).await);
    let phone = w.phone(MARA).await;
    let at = format!("{calendar}a.ics");
    let task = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:t\r\nSUMMARY:Buy\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    for bad in [task, "", "hello"] {
        let got = phone.put(&at, &[], bad.into()).await;
        assert!(got.status == 403 && got.text.contains("valid-calendar-data"), "{bad}: {} {}", got.status, got.text);
    }
    assert_eq!(phone.put(&at, &[], "x".repeat(3 * 1024 * 1024)).await.status, 413);
    for (method, path) in [("DELETE", calendar.as_str()), ("MKCALENDAR", "/dav/calendars/0C0028B2-A2A8/"), ("MKCOL", "/dav/calendars/99/")]
    {
        let got = phone.ask(method, path, &[], String::new()).await;
        assert_eq!(got.status, 403, "{method} {path}");
    }
    let rename =
        format!(r#"<d:propertyupdate xmlns:d="DAV:"><d:set>{}</d:set></d:propertyupdate>"#, prop("d:displayname a:calendar-color"));
    let got = phone.ask("PROPPATCH", &calendar, &[], rename).await;
    assert!(got.status == 207 && got.text.contains("403") && !got.text.contains("200 OK"), "{}", got.text);
    assert_eq!(phone.report(&calendar, "<".into()).await.status, 400);
    assert_eq!(phone.ask("POST", &calendar, &[], String::new()).await.status, 405);
}

#[tokio::test]
async fn it_asks_for_what_it_needs() {
    let w = World::start("dav-query").await;
    let calendar = path(w.own(MARA).await);
    let phone = w.phone(MARA).await;
    let weekly_rule = "RRULE:FREQ=WEEKLY\r\n";
    phone.put(&format!("{calendar}w.ics"), &[], ics("w", "Weekly", "20260601", weekly_rule)).await;
    phone.put(&format!("{calendar}o.ics"), &[], ics("o", "Once", "20260602", "")).await;
    let names = |xml: &str| -> Vec<String> { entries(xml).iter().map(|e| e.href.rsplit('/').next().unwrap().to_string()).collect() };

    let range = |r: &str| query(&format!("<c:time-range {r}/>"));
    let got = phone.report(&calendar, range(r#"start="20260608T000000Z" end="20260609T000000Z""#)).await;
    assert_eq!(names(&got.text), ["w.ics"], "it takes place again, and Tuesday's doesn't");
    assert!(entries(&got.text)[0].get("calendar-data").contains("SUMMARY:Weekly"));
    let got = phone.report(&calendar, range(r#"start="20260609T000000Z" end="20260610T000000Z""#)).await;
    assert!(names(&got.text).is_empty(), "between two of them");
    assert_eq!(names(&phone.report(&calendar, query("")).await.text).len(), 2);

    let hrefs = format!("<d:href>{calendar}o.ics</d:href><d:href>{calendar}gone.ics</d:href><d:href>/dav/calendars/99/o.ics</d:href>");
    let multiget = format!(
        r#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">{}{hrefs}</c:calendar-multiget>"#,
        prop("d:getetag c:calendar-data")
    );
    let got = entries(&phone.report(&calendar, multiget).await.text);
    assert_eq!(got.iter().map(|e| e.gone).collect::<Vec<_>>(), [false, true, true]);
    let plain = phone.find(&calendar, "1", ALL).await;
    assert!(plain[1].props.iter().all(|(n, ..)| n != "calendar-data"), "only if asked for");
}

#[tokio::test]
async fn it_learns_what_changed_since_last_time() {
    let w = World::start("dav-sync").await;
    let own_id = w.own(MARA).await;
    let calendar = path(own_id);
    let phone = w.phone(MARA).await;
    phone.put(&format!("{calendar}A.ics"), &[], ics("a", "A", "20260601", "")).await;
    let (first, token) = phone.changes(&calendar, "").await;
    assert_eq!(first, ["A.ics"]);
    assert_eq!(phone.changes(&calendar, &token).await, (vec![], token.clone()));

    let made = w.client(MARA).create_event(&own(fields("B", "2026-06-03T12:00", "2026-06-03T13:00"))).await.unwrap();
    phone.ask("DELETE", &format!("{calendar}A.ics"), &[], String::new()).await;
    let (changed, next) = phone.changes(&calendar, &token).await;
    assert_eq!(changed, [format!("{}.ics", made.uid), "-A.ics".into()], "gone under the name it had");
    assert_ne!(next, token);

    // Its name is free again, also for the same event.
    assert_eq!(phone.put(&format!("{calendar}A.ics"), &[("if-none-match", "*")], ics("c", "C", "20260601", "")).await.status, 201);
    let (changed, last) = phone.changes(&calendar, &next).await;
    assert_eq!(changed, ["A.ics"]);
    let (all, _) = phone.changes(&calendar, &token).await;
    assert_eq!(all.iter().filter(|n| n.ends_with("A.ics")).collect::<Vec<_>>(), ["A.ics"], "once, and not as gone: {all:?}");
    assert_eq!(phone.put(&format!("{calendar}a2.ics"), &[], ics("a", "A", "20260601", "")).await.status, 201);
    assert_eq!(phone.changes(&calendar, &last).await.0, ["a2.ics"]);

    for wrong in ["nonsense", "urn:x-tiny-calendar:sync:99:1", &format!("urn:x-tiny-calendar:sync:{own_id}:9999")] {
        let got = phone.report(&calendar, sync(wrong)).await;
        assert!(got.status == 403 && got.text.contains("valid-sync-token"), "{wrong}: {}", got.text);
    }
}

#[tokio::test]
async fn it_shows_and_changes_no_more_than_its_person_may() {
    let w = World::start("dav-rights").await;
    let hers = path(w.own(MARA).await);
    let (mara, ole, guest) = (w.phone(MARA).await, w.phone(OLE).await, w.phone(GUEST).await);
    mara.put(&format!("{hers}t.ics"), &[], ics("t", "Team", "20260601", ALARM)).await;
    mara.put(&format!("{hers}s.ics"), &[], ics("s", "Doctor", "20260601", "CLASS:PRIVATE\r\n")).await;
    let secret = format!("{hers}s.ics");
    let homes = |p: Vec<Entry>| p.into_iter().map(|e| e.href).collect::<Vec<_>>();

    // Busy: not there at all.
    assert!(!homes(ole.find("/dav/calendars/", "1", "d:displayname").await).contains(&hers));
    for (method, at) in [("PROPFIND", hers.clone()), ("GET", format!("{hers}t.ics")), ("DELETE", format!("{hers}t.ics"))] {
        assert_eq!(ole.ask(method, &at, &[], String::new()).await.status, 404, "{method}");
        assert_eq!(guest.ask(method, &at, &[], String::new()).await.status, 404, "{method}");
    }
    assert_eq!(ole.report(&hers, sync("")).await.status, 404);

    // To read: without what is private, and without her alarms.
    w.share("read").await;
    let (seen, reading) = ole.changes(&hers, "").await;
    assert_eq!(seen, ["t.ics"]);
    let got = ole.ask("GET", &format!("{hers}t.ics"), &[], String::new()).await;
    assert!(got.text.contains("Team") && !got.text.contains("VALARM"), "{}", got.text);
    assert_eq!(ole.ask("GET", &secret, &[], String::new()).await.status, 404);
    assert!(!ole.report(&hers, query("")).await.text.contains("Doctor"));
    assert!(!ole.find(&hers, "0", "d:current-user-privilege-set").await[0].get("current-user-privilege-set").contains("<write>"));
    assert_eq!(ole.put(&format!("{hers}t.ics"), &[], ics("t", "X", "20260601", "")).await.status, 403);
    assert_eq!(ole.put(&format!("{hers}n.ics"), &[], ics("n", "X", "20260601", "")).await.status, 403);
    assert_eq!(ole.ask("DELETE", &format!("{hers}t.ics"), &[], String::new()).await.status, 403);

    // To edit: he starts over and gets the alarms, so that they survive.
    w.share("edit").await;
    assert_eq!(ole.report(&hers, sync(&reading)).await.status, 403);
    let old = got.etag.unwrap();
    assert_eq!(ole.put(&format!("{hers}t.ics"), &[("if-match", &old)], ics("t", "X", "20260601", "")).await.status, 412);
    let (_, editing) = ole.changes(&hers, "").await;
    assert!(ole.ask("GET", &format!("{hers}t.ics"), &[], String::new()).await.text.contains("VALARM"));
    assert_eq!(ole.put(&format!("{hers}t.ics"), &[], ics("t", "Moved", "20260601", ALARM)).await.status, 204);
    // The private one stays out of reach, whichever way he tries.
    assert_eq!(ole.put(&secret, &[], ics("s", "X", "20260601", "")).await.status, 403);
    assert_eq!(ole.ask("DELETE", &secret, &[], String::new()).await.status, 404);
    let hidden = ole.put(&format!("{hers}t.ics"), &[], ics("t", "Moved", "20260601", "CLASS:PRIVATE\r\n")).await;
    assert_eq!(hidden.status, 403, "her events aren't his to make private");

    // What becomes private is gone for him.
    assert_eq!(mara.put(&format!("{hers}t.ics"), &[], ics("t", "Team", "20260601", "CLASS:PRIVATE\r\n")).await.status, 204);
    assert_eq!(ole.changes(&hers, &editing).await.0, ["-t.ics"]);
}

#[tokio::test]
async fn an_event_that_moves_leaves_one_calendar_and_enters_the_other() {
    let w = World::start("dav-move").await;
    let hers = w.own(MARA).await;
    let team = w.client(ADMIN).create_calendar(&NewCalendar { name: "Office".into(), color: None, group_ids: vec![10] }).await.unwrap().id;
    let phone = w.phone(MARA).await;
    let made = w.client(MARA).create_event(&own(fields("B", "2026-06-03T12:00", "2026-06-03T13:00"))).await.unwrap();
    let name = format!("{}.ics", made.uid);
    let (here, there) = (phone.changes(&path(hers), "").await.1, phone.changes(&path(team), "").await.1);
    let moved = EventChange { calendar_id: Some(team), ..change("all", None, fields("B", "2026-06-03T12:00", "2026-06-03T13:00")) };
    w.client(MARA).update_event(made.id, &moved).await.unwrap();
    assert_eq!(phone.changes(&path(hers), &here).await.0, [format!("-{name}")]);
    assert_eq!(phone.changes(&path(team), &there).await.0, [name]);
}

#[tokio::test]
async fn a_uid_that_fits_into_no_address_gets_another_name() {
    let w = World::start("dav-uid").await;
    let id = w.own(MARA).await;
    let calendar = path(id);
    let phone = w.phone(MARA).await;
    let odd = "a/b c?#ü";
    phone.put(&format!("{calendar}x.ics"), &[], ics(odd, "Odd", "20260601", "")).await;
    // As after an import, where nobody chose a name.
    sqlx::query("DELETE FROM dav_names").execute(&w.state.pool).await.unwrap();
    let all = phone.find(&calendar, "1", "d:getetag").await;
    let at = &all[1].href;
    assert!(at.ends_with(".ics") && at.len() == calendar.len() + 68, "{at}");
    assert!(phone.ask("GET", at, &[], String::new()).await.text.contains("SUMMARY:Odd"));
    assert_eq!(phone.ask("DELETE", at, &[], String::new()).await.status, 204);
}

#[tokio::test]
async fn the_page_gives_a_password_once_and_takes_it_back() {
    let w = World::start("dav-page").await;
    let (status, page) = w.page(GUEST, "/devices").await;
    assert!(status == 200 && page.contains("DAVx") && !page.contains("id=\"connected\""), "{page}");
    assert!(w.page(MARA, "/calendars").await.1.contains("href=\"/devices\""));

    let (status, page) = w.send(MARA, "/devices", &[("name", " ")]).await;
    assert!(status == 400 || status == 422, "{status}");
    assert!(page.contains("id=\"device-name-help\" role=\"alert\""), "{page}");
    let r = http().post(format!("{}/devices", w.base)).bearer_auth(MARA).form(&[("name", "<i>Phone")]).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["cache-control"].to_str().unwrap()), (200, "no-store"));
    let page = r.text().await.unwrap();
    let password = w.post.lock().unwrap().passwords[0].1.password.clone();
    assert!(page.contains(&password) && page.contains("u2@example.com") && !page.contains("<i>Phone"), "{page}");
    let again = w.page(MARA, "/devices").await.1;
    assert!(!again.contains(&password) && again.contains("Phone"));
    assert!(!w.page(OLE, "/devices").await.1.contains("id=\"connected\""));

    let phone = Phone { w: &w, user: "u2@example.com".into(), password };
    assert_eq!(phone.find("/dav/", "0", ALL).await.len(), 1);
    assert_eq!(w.send(MARA, "/devices/1/delete", &[]).await, (303, "/devices#connected".into()));
    assert_eq!(phone.ask("PROPFIND", "/dav/", &[], String::new()).await.status, 401);
    w.post.lock().unwrap().no_passwords = Some(500);
    assert_eq!(w.page(MARA, "/devices").await.0, 503);
}
