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
    let text = Series::parse(EVENT).unwrap().invitation(method, &from, &to, Answer::Open, 7, now()).unwrap();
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
    assert!(event.invitation(Method::Request, &party("", "o@example.com"), &bad, Answer::Open, 0, now()).is_err());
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
    assert_eq!((found.uid.as_str(), found.email.as_str(), found.answer), ("u1", "anna@example.org", Answer::Maybe));
    assert_eq!((found.sequence, found.single), (7, false));
    assert_eq!(found.at.unwrap().to_string(), "2026-05-02T00:00:00Z");
    assert_eq!(read_reply(&reply(&from("ACCEPTED"))).unwrap().answer, Answer::Accepted);
    assert!(read_reply(&reply(&(from("DECLINED") + "RECURRENCE-ID:20260608T070000Z\r\n"))).unwrap().single);
    // Not an answer, someone else's too, or no answer in it.
    assert_eq!(read_reply(&reply(&from("ACCEPTED")).replace("METHOD:REPLY", "METHOD:REQUEST")), None);
    assert_eq!(read_reply(&reply(&(from("ACCEPTED") + "ATTENDEE;PARTSTAT=ACCEPTED:mailto:b@example.org\r\n"))), None);
    assert_eq!(read_reply(&reply(&from("NEEDS-ACTION"))), None);
    assert_eq!(read_reply("nothing"), None);
}
