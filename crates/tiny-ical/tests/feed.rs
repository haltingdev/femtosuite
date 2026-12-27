//! Many series in one calendar to subscribe to.

mod common;
use common::*;
use tiny_ical::{read_file, write_feed, Frequency, Repeat, RepeatRule, Series};

/// A zone nobody knows, `hours` ahead of UTC.
fn own_zone(hours: u8, uid: &str) -> Series {
    let text = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nBEGIN:VTIMEZONE\r\nTZID:Customized\r\nBEGIN:STANDARD\r\nDTSTART:16010101T000000\r\n\
         TZOFFSETFROM:+0{hours}00\r\nTZOFFSETTO:+0{hours}00\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n\
         DTSTAMP:20260101T000000Z\r\nDTSTART;TZID=Customized:20260601T120000\r\nDTEND;TZID=Customized:20260601T130000\r\n\
         SUMMARY:{uid}\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Ring\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    Series::parse(&text).unwrap()
}

#[test]
fn what_goes_in_comes_out() {
    let mut all = Vec::new();
    for file in [
        include_str!("fixtures/apple.ics"),
        include_str!("fixtures/google.ics"),
        include_str!("fixtures/outlook.ics"),
        include_str!("fixtures/thunderbird.ics"),
    ] {
        all.extend(read_file(file).unwrap().series);
    }
    let daily = Repeat::Rule(RepeatRule::new(Frequency::Weekly));
    all.push(Series::new("new", &titled("Ours, too"), &timed("2026-03-23T09:00", "2026-03-23T10:00"), Some(&daily), now()).unwrap());
    let feed = write_feed("Team, all; of us", &all);
    let back = read_file(&feed).unwrap();
    assert_eq!(back.skipped, []);
    assert_eq!(back.series.len(), all.len());
    for (a, b) in all.iter().zip(&back.series) {
        assert_eq!((a.uid(), a.all_details()), (b.uid(), b.all_details()));
        assert_eq!(in_2026(a), in_2026(b), "{}", a.uid());
    }
    assert_eq!(feed.matches("BEGIN:VCALENDAR").count(), 1);
    assert_eq!(feed.matches("\r\nTZID:Europe/Berlin\r\n").count(), 1, "{feed}");
    for line in ["METHOD:PUBLISH", "REFRESH-INTERVAL;VALUE=DURATION:PT1H", "X-PUBLISHED-TTL:PT1H", "X-WR-CALNAME:Team\\, all\\; of us"] {
        assert!(feed.contains(&format!("\r\n{line}\r\n")), "{line} in {feed}");
    }
    assert!(!feed.contains("VALARM"));
    assert_eq!(feed, write_feed("Team, all; of us", &all), "the same each time");
}

#[test]
fn two_zones_of_one_name_stay_apart() {
    let all = [own_zone(2, "two"), own_zone(5, "five"), own_zone(2, "two-again")];
    let feed = write_feed("x", &all);
    assert_eq!(feed.matches("BEGIN:VTIMEZONE").count(), 2, "{feed}");
    assert!(!feed.contains("Ring"));
    let starts: Vec<String> =
        read_file(&feed).unwrap().series.iter().map(|s| s.when().unwrap().instants(&berlin()).unwrap().0.to_string()).collect();
    assert_eq!(starts, ["2026-06-01T10:00:00Z", "2026-06-01T07:00:00Z", "2026-06-01T10:00:00Z"]);
}

#[test]
fn an_empty_calendar_is_one() {
    let feed = write_feed("x\r\nBEGIN:VEVENT", &[]);
    assert!(feed.starts_with("BEGIN:VCALENDAR\r\n") && feed.ends_with("END:VCALENDAR\r\n"));
    assert!(!feed.contains("\r\nBEGIN:VEVENT"));
}
