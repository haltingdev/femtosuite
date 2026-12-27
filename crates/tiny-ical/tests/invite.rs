//! Invitations by mail: what guests get, what is new for them, and their
//! answers.

use jiff::Timestamp;
use tiny_ical::{read_reply, Answer, GuestChange, Method, Party, Series};

const EVENT: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VEVENT\r\nUID:u1\r\nDTSTAMP:20260101T000000Z\r\nSEQUENCE:4\r\n\
DTSTART;TZID=Europe/Berlin:20260601T090000\r\nDTEND;TZID=Europe/Berlin:20260601T100000\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:Plan\\, part 1\r\n\
LOCATION:Room 5\r\nCLASS:PRIVATE\r\nATTENDEE:mailto:other@example.com\r\nX-SECRET:own business\r\nATTACH:https://files.test/a\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nDESCRIPTION:Wake\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

fn now() -> Timestamp {
    "2026-05-01T08:00:00Z".parse().unwrap()
}

fn party(name: &str, email: &str) -> Party {
    Party { name: name.into(), email: email.into() }
}

fn mail(method: Method, name: &str) -> String {
    let (from, to) = (party("Mara, Office", "office@example.com"), party(name, "anna@example.org"));
    let text = Series::parse(EVENT).unwrap().invitation(method, &from, &to, Answer::Open, &[], 7, now()).unwrap();
    text.replace("\r\n ", "")
}

#[test]
fn a_guest_gets_the_event_and_nothing_else() {
    let text = mail(Method::Request, "Anna \"A\"\r\nX-EVIL:1");
    for part in [
        "METHOD:REQUEST\r\n",
        "SEQUENCE:7\r\n",
        "RRULE:FREQ=WEEKLY",
        "SUMMARY:Plan\\, part 1",
        "BEGIN:VTIMEZONE",
        "mailto:office@example.com",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert!(
        text.contains("PARTSTAT=NEEDS-ACTION") && text.contains("RSVP=TRUE") && text.contains(":mailto:anna@example.org\r\n"),
        "{text}"
    );
    for part in ["other@example.com", "SECRET", "VALARM", "ATTACH", "CLASS", "\r\nX-EVIL"] {
        assert!(!text.contains(part), "{part} in {text}");
    }
    assert_eq!(Series::parse(&text).unwrap().uid(), "u1");
    assert!(mail(Method::Cancel, "Anna").contains("STATUS:CANCELLED\r\n"));
    let bad = party("Anna", "anna@example.org\r\nX-EVIL:1");
    let event = Series::parse(EVENT).unwrap();
    assert!(event.invitation(Method::Request, &party("", "o@example.com"), &bad, Answer::Open, &[], 0, now()).is_err());
}

#[test]
fn guests_hear_only_of_what_they_see() {
    let old = Series::parse(EVENT).unwrap();
    let change = |from: &str, to: &str| Series::parse(&EVENT.replace(from, to)).unwrap().change_for_guests(&old).unwrap();
    assert_eq!(change("TRIGGER:-PT10M", "TRIGGER:-PT5M"), GuestChange::Nothing);
    assert_eq!(change("X-SECRET:own business", "X-SECRET:new"), GuestChange::Nothing);
    assert_eq!(change("Room 5", "Room 6"), GuestChange::Details);
    assert_eq!(change("RRULE:", "EXDATE;TZID=Europe/Berlin:20260608T090000\r\nRRULE:"), GuestChange::Dates);
    assert_eq!(change("20260601T100000", "20260601T103000"), GuestChange::Time);
    assert_eq!(change("RRULE:FREQ=WEEKLY", "RRULE:FREQ=WEEKLY;INTERVAL=2"), GuestChange::Time);
    // The end of a series leaves the times as they were.
    assert_eq!(change("RRULE:FREQ=WEEKLY", "RRULE:FREQ=WEEKLY;COUNT=5"), GuestChange::Dates);
    assert_eq!(change("RRULE:FREQ=WEEKLY", "RRULE:FREQ=WEEKLY;UNTIL=20260701T000000Z"), GuestChange::Dates);
}

#[test]
fn a_copy_has_the_guests_own_alarms() {
    let mine = Series::parse(EVENT).unwrap();
    let theirs = Series::parse(&EVENT.replace("-PT10M", "-P1D").replace("Room 5", "Room 6")).unwrap();
    let text = theirs.for_guests().with_alarms_of(&mine).to_ics();
    assert!(text.contains("TRIGGER:-PT10M") && !text.contains("-P1D") && text.contains("Room 6"), "{text}");
}

#[test]
fn answers_are_read() {
    let reply = |more: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u1\r\nDTSTAMP:20260502T000000Z\r\nSEQUENCE:7\r\n{more}\
             END:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    };
    let from = |status: &str| format!("ATTENDEE;CN=\"Anna: A\";PARTSTAT={status}:MAILTO:Anna@Example.org\r\n");
    let found = read_reply(&reply(&from("TENTATIVE"))).unwrap();
    assert_eq!((found.uid.as_str(), found.email.as_str(), found.answer), ("u1", "anna@example.org", Some(Answer::Maybe)));
    assert_eq!((found.sequence, found.single.len()), (7, 0));
    assert_eq!(found.at.unwrap().to_string(), "2026-05-02T00:00:00Z");
    assert_eq!(read_reply(&reply(&from("ACCEPTED"))).unwrap().answer, Some(Answer::Accepted));
    // For one occurrence, however the program writes its time.
    let series = Series::parse(EVENT).unwrap();
    for at in ["RECURRENCE-ID:20260608T070000Z", "RECURRENCE-ID;TZID=Europe/Berlin:20260608T090000", "RECURRENCE-ID;VALUE=DATE:20260608"] {
        let found = read_reply(&reply(&format!("{}{at}\r\n", from("DECLINED")))).unwrap();
        assert_eq!((found.answer, found.single.len(), found.single[0].1), (None, 1, Answer::Declined));
        assert_eq!(series.find(&found.single[0].0).unwrap().id.to_string(), "2026-06-08T09:00:00", "{at}");
    }
    let other = read_reply(&reply(&(from("DECLINED") + "RECURRENCE-ID:20260609T070000Z\r\n"))).unwrap();
    assert!(series.find(&other.single[0].0).is_err());
    let following = from("DECLINED") + "RECURRENCE-ID;RANGE=THISANDFUTURE:20260608T070000Z\r\n";
    assert_eq!(read_reply(&reply(&following)), None);
    // For all of it and for one in a single mail.
    let both = reply(&format!(
        "{}END:VEVENT\r\nBEGIN:VEVENT\r\nUID:u1\r\nSEQUENCE:6\r\nRECURRENCE-ID:20260608T070000Z\r\n{}",
        from("ACCEPTED"),
        from("DECLINED")
    ));
    let found = read_reply(&both).unwrap();
    assert_eq!((found.answer, found.single.len(), found.sequence), (Some(Answer::Accepted), 1, 6));
    // Not an answer, someone else's too, or no answer in it.
    assert_eq!(read_reply(&reply(&from("ACCEPTED")).replace("METHOD:REPLY", "METHOD:REQUEST")), None);
    assert_eq!(read_reply(&reply(&(from("ACCEPTED") + "ATTENDEE;PARTSTAT=ACCEPTED:mailto:b@example.org\r\n"))), None);
    assert_eq!(read_reply(&reply(&from("NEEDS-ACTION"))), None);
    assert_eq!(read_reply("nothing"), None);
}

fn starts(s: &Series) -> Vec<String> {
    let (from, to) = ("2026-06-01T00:00:00Z".parse().unwrap(), "2026-06-30T00:00:00Z".parse().unwrap());
    s.occurrences(from, to, &jiff::tz::TimeZone::UTC).unwrap().iter().map(|o| o.id.to_string()[5..10].to_string()).collect()
}

fn on(day: &str) -> tiny_ical::OccurrenceId {
    format!("2026-06-{day}T09:00:00").parse().unwrap()
}

#[test]
fn a_guest_comes_to_some_occurrences() {
    let series = Series::parse(EVENT).unwrap();
    let most = series.without(&[on("08"), on("09")]).unwrap().unwrap();
    assert_eq!(starts(&most), ["06-01", "06-15", "06-22", "06-29"]);
    let few = series.only(&[on("08"), on("22"), on("09")], now()).unwrap().unwrap();
    assert_eq!((starts(&few), few.uid(), few.is_repeating()), (vec!["06-08".to_string(), "06-22".into()], "u1", true));
    assert!(series.only(&[on("09")], now()).unwrap().is_none());
    assert!(few.without(&[on("08"), on("22")]).unwrap().is_none());
    assert_eq!(starts(&Series::parse(&few.to_ics()).unwrap()), starts(&few));

    // What a phone took out, and nothing else it did.
    assert_eq!(series.taken_out(&most).unwrap(), [on("08")]);
    assert_eq!(few.taken_out(&few.without(&[on("22")]).unwrap().unwrap()).unwrap(), [on("22")]);
    assert_eq!(series.taken_out(&series).unwrap(), []);
    let later = most.to_ics().replace("20260601T100000", "20260601T110000");
    assert_eq!(series.taken_out(&Series::parse(&later).unwrap()).unwrap(), []);
    // Alarms are on every occurrence that stands by itself.
    let text = few.for_guests().with_alarms_of(&series).to_ics();
    assert_eq!(text.matches("BEGIN:VALARM").count(), 2, "{text}");
}

#[test]
fn a_mail_says_what_was_answered_for_an_occurrence() {
    let (from, to) = (party("Mara", "office@example.com"), party("Anna", "anna@example.org"));
    let single = [(on("08"), Answer::Declined)];
    let series = Series::parse(EVENT).unwrap();
    let text = series.invitation(Method::Request, &from, &to, Answer::Accepted, &single, 7, now()).unwrap().replace("\r\n ", "");
    assert_eq!((text.matches("PARTSTAT=ACCEPTED").count(), text.matches("PARTSTAT=DECLINED").count()), (1, 1), "{text}");
    assert_eq!(starts(&Series::parse(&text).unwrap()).len(), 5);
}
