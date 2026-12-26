//! Files as the common programs write them. The fixtures are written by
//! hand after their formats; replace them by real exports when at hand.

mod common;
use common::*;
use tiny_ical::{read_file, Error, Repeat, Series};

const APPLE: &str = include_str!("fixtures/apple.ics");
const GOOGLE: &str = include_str!("fixtures/google.ics");
const OUTLOOK: &str = include_str!("fixtures/outlook.ics");
const THUNDERBIRD: &str = include_str!("fixtures/thunderbird.ics");

fn read(text: &str) -> Vec<Series> {
    let file = read_file(text).unwrap();
    assert_eq!(file.skipped, []);
    file.series
}

#[test]
fn apple() {
    let s = &read(APPLE)[0];
    assert_eq!(in_2026(s), ["03-16 09:00", "03-24 14:00", "03-30 09:00", "04-13 09:00", "04-20 09:00", "04-27 09:00"]);
    assert_eq!(s.details().location, "Café Grün\nHauptstraße 1, Köln");
}

#[test]
fn google() {
    let all = read(GOOGLE);
    assert_eq!(all[0].when().unwrap(), days("2026-12-24", "2026-12-27"));
    assert!(!all[0].details().busy);
    assert_eq!(all[1].details().notes, "Zeile eins\nZeile zwei; mit Semikolon");
    assert_eq!(in_2026(&all[2]), ["01-06 18:30", "02-03 18:30", "04-07 18:30", "05-05 18:30", "06-02 18:30"]);
    assert!(!all[1].to_ics().contains("METHOD"));
}

#[test]
fn outlook_with_zones_of_its_own() {
    let all = read(OUTLOOK);
    // The zone is known only from the file.
    let (start, _) = all[0].when().unwrap().instants(&berlin()).unwrap();
    assert_eq!(start, ts("2026-03-30T08:00:00Z"));
    assert!(all[0].details().private);
    let days = within(&all[1], "2026-10-01T00:00:00Z", "2026-11-01T00:00:00Z");
    let at: Vec<_> = days.iter().map(|o| o.when.instants(&berlin()).unwrap().0.to_string()).collect();
    assert_eq!(at[..3], ["2026-10-23T06:30:00Z", "2026-10-24T06:30:00Z", "2026-10-25T07:30:00Z"]);
}

#[test]
fn thunderbird() {
    let s = &read(THUNDERBIRD)[0];
    assert_eq!(in_2026(s)[..5], ["02-03 17:00", "02-05 17:00", "02-17 17:00", "02-19 17:00", "03-03 17:00"]);
    assert!(matches!(s.repeat().unwrap(), Some(Repeat::Rule(r)) if r.interval == 2 && r.days.len() == 2));
}

/// Every line of every event is still there after reading and writing,
/// and after a change of something else.
#[test]
fn what_we_do_not_know_survives() {
    for (name, text) in [("apple", APPLE), ("google", GOOGLE), ("outlook", OUTLOOK), ("thunderbird", THUNDERBIRD)] {
        let events = |text: &str| {
            let (mut inside, mut out) = (false, String::new());
            for line in text.replace("\r\n ", "").lines() {
                inside |= line == "BEGIN:VEVENT";
                if inside {
                    out += &parameters_sorted(&line.replace('"', ""));
                    out += "\r\n";
                }
                inside &= line != "END:VEVENT";
            }
            lines(&out)
        };
        let written: String = read(text).iter().map(Series::to_ics).collect();
        assert_eq!(events(&written), events(text), "{name}");
    }

    let mut s = read(APPLE).remove(0);
    let (mut details, when, repeat) = (s.details(), s.when().unwrap(), s.repeat().unwrap());
    details.title = "Neu".into();
    s.update_all(&details, &when, repeat.as_ref(), now()).unwrap();
    let after = lines(&s.to_ics());
    for kept in ["X-APPLE-TRAVEL-ADVISORY-BEHAVIOR:AUTOMATIC", "TRIGGER:-PT15M", "RRULE:FREQ=WEEKLY;UNTIL=20260427T070000Z"] {
        assert!(after.iter().any(|l| l == kept), "{kept}");
    }
    assert!(s.to_ics().contains("X-APPLE-STRUCTURED-LOCATION"));
    // The map point goes with the place it belonged to.
    details.location = "Büro".into();
    s.update_all(&details, &when, repeat.as_ref(), now()).unwrap();
    assert!(!s.to_ics().contains("X-APPLE-STRUCTURED-LOCATION"));
}

/// Their order means nothing.
fn parameters_sorted(line: &str) -> String {
    let (head, value) = line.split_once(':').unwrap();
    let mut parts: Vec<&str> = head.split(';').collect();
    parts[1..].sort_unstable();
    format!("{}:{value}", parts.join(";"))
}

#[test]
fn addresses_and_foreign_values_stay_as_they_are() {
    let kept = [
        "URL:https://example.com/a,b;c?x=1,2".to_string(),
        "X-FOO:a,b;c\\,d\\ne:f".to_string(),
        "X-BAR;X-P=\"q:r,s\";VALUE=URI:geo:1.5,2.5;u=3".to_string(),
        format!("X-LONG:{}", "ä,".repeat(100)),
    ];
    let mut s = Series::parse(&event(&format!("DTSTART:20260601T090000Z\n{}", kept.join("\n")))).unwrap();
    s.update_all(&titled("x"), &s.when().unwrap(), None, now()).unwrap();
    let ics = Series::parse(&s.to_ics()).unwrap().to_ics();
    assert!(ics.lines().all(|l| l.len() <= 75));
    let after = lines(&ics);
    for line in &kept[..2] {
        assert!(after.contains(line), "{line}\n{ics}");
    }
    assert!(after.iter().any(|l| l.ends_with(":geo:1.5,2.5;u=3")), "{ics}");
    assert!(after.contains(&kept[3]));
}

#[test]
fn a_bare_date_stays_a_whole_day() {
    let s = series("DTSTART:20260601");
    assert_eq!(Series::parse(&s.to_ics()).unwrap().when().unwrap(), days("2026-06-01", "2026-06-02"));
}

#[test]
fn an_unknown_zone_is_said_not_guessed() {
    let text = event("DTSTART;TZID=Mars/Olympus:20260601T090000\nSUMMARY:Landung");
    assert_eq!(Series::parse(&text), Err(Error::UnknownZone("Mars/Olympus".into())));
    let file = read_file(&(text + GOOGLE)).unwrap();
    assert_eq!(file.series.len(), 3);
    assert_eq!((file.skipped.len(), file.skipped[0].title.as_str()), (1, "Landung"));
}

#[test]
fn without_a_uid_the_same_file_gives_the_same() {
    let text = event("DTSTART:20260601T090000Z\nSUMMARY:Aushang").replace("UID:one\r\n", "");
    let first = read(&text)[0].uid().to_string();
    let second = read(&text.replace("DTSTAMP:20260101", "DTSTAMP:20260202"))[0].uid().to_string();
    assert_eq!(first, second);
    assert_ne!(first, read(&text.replace("Aushang", "Anderes"))[0].uid());
}

#[test]
fn of_the_same_event_twice_the_newer_counts() {
    let old = event("DTSTART:20260601T090000Z\nSEQUENCE:1\nSUMMARY:Alt");
    let text = old.replace(
        "BEGIN:VEVENT",
        "BEGIN:VEVENT\r\nUID:one\r\nDTSTART:20260602T090000Z\r\nSEQUENCE:2\r\nSUMMARY:Neu\r\nEND:VEVENT\r\nBEGIN:VEVENT",
    );
    assert_eq!(read(&text)[0].details().title, "Neu");
}

#[test]
fn no_event_no_series() {
    for text in ["", "hello", "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n", "BEGIN:VCARD\r\nFN:x\r\nEND:VCARD\r\n"] {
        assert_eq!(read_file(text).err(), Some(Error::NoEvent), "{text}");
    }
    assert_eq!(Series::parse(GOOGLE), Err(Error::SeveralSeries));
    assert_eq!(Series::parse(&"x".repeat(tiny_ical::MAX_SERIES_BYTES + 1)), Err(Error::TooLarge));
}

/// Cut off anywhere, or with a character changed, a file may be refused,
/// but nothing panics, and what is accepted can be shown.
#[test]
fn broken_files_do_no_harm() {
    let show = |text: &str| {
        for s in read_file(text).map(|f| f.series).unwrap_or_default() {
            let all = s.occurrences(ts("2026-01-01T00:00:00Z"), ts("2027-01-01T00:00:00Z"), &berlin());
            assert!(all.is_ok(), "{all:?}\n{}", s.to_ics());
            s.repeat().unwrap();
            assert!(s.bounds(&berlin()).is_ok(), "{:?}\n{}", s.bounds(&berlin()), s.to_ics());
            let again = Series::parse(&s.to_ics());
            assert!(again.is_ok(), "{again:?}\n{}", s.to_ics());
        }
    };
    for text in [APPLE, GOOGLE, OUTLOOK, THUNDERBIRD] {
        for (n, (at, c)) in text.char_indices().enumerate() {
            if n % 7 == 0 {
                show(&text[..at]);
            }
            if n % 3 == 0 {
                let new = ["9", "-", ";", ":", "\r\n", "0"][n / 3 % 6];
                show(&format!("{}{new}{}", &text[..at], &text[at + c.len_utf8()..]));
            }
        }
    }
}

#[test]
fn hostile_files_are_refused_or_read_in_time() {
    let nested = format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n{}", "BEGIN:VALARM\r\n".repeat(60_000));
    assert_eq!(Series::parse(&nested), Err(Error::TooLarge));

    let mut text = event("DTSTART:20200101T090000Z\nRRULE:FREQ=DAILY").replace("END:VCALENDAR\r\n", "");
    let first = dt("2020-01-01T09:00");
    for n in 0..tiny_ical::MAX_EXCEPTIONS as i64 {
        let at = first.checked_add(jiff::Span::new().days(n)).unwrap().strftime("%Y%m%dT%H%M%SZ").to_string();
        text += &format!("BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID:{at}\r\nDTSTART:{at}\r\nSUMMARY:x\r\nEND:VEVENT\r\n");
    }
    text += "END:VCALENDAR\r\n";
    let started = std::time::Instant::now();
    // The series itself counts too.
    assert_eq!(Series::parse(&text), Err(Error::TooManyExceptions));
    let s = Series::parse(&text.replacen(
        "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID:20200101T090000Z\r\nDTSTART:20200101T090000Z\r\nSUMMARY:x\r\nEND:VEVENT\r\n",
        "",
        1,
    ))
    .unwrap();
    assert_eq!(in_2026(&s).len(), 365);
    let took = started.elapsed();
    // Far more than it needs, for a busy machine.
    assert!(took.as_secs() < 10, "{took:?}");
}
