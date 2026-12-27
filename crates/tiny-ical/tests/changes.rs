//! One, this and following, all: changes and deletions.

mod common;
use common::*;
use jiff::civil::Weekday;
use tiny_ical::{Day, Details, Ends, Error, Frequency, OccurrenceId, Repeat, RepeatRule, Series};

fn id(s: &str) -> OccurrenceId {
    s.parse().unwrap()
}

fn weekly(ends: Ends) -> Repeat {
    Repeat::Rule(RepeatRule { ends, ..RepeatRule::new(Frequency::Weekly) })
}

/// Mondays at 9 from 1 June 2026.
fn mondays(ends: Ends) -> Series {
    Series::new("one", &titled("Runde"), &timed("2026-06-01T09:00", "2026-06-01T10:00"), Some(&weekly(ends)), now()).unwrap()
}

/// What is stored must read back the same.
fn stored(s: &Series) -> &Series {
    let again = Series::parse(&s.to_ics()).unwrap();
    assert_eq!(in_2026(&again), in_2026(s));
    assert_eq!(again.to_ics(), s.to_ics());
    s
}

#[test]
fn a_new_event_reads_back() {
    let details = Details {
        title: "Grüße; Käse, Brot".into(),
        location: "Halle 3\nTor B".into(),
        notes: "a\\b\r\nzwei".into(),
        busy: false,
        private: true,
    };
    let s = Series::new("x@y", &details, &timed("2026-06-01T09:00", "2026-06-01T10:00"), None, now()).unwrap();
    let again = Series::parse(&s.to_ics()).unwrap();
    assert_eq!(again.details(), Details { notes: "a\\b\nzwei".into(), ..details });
    assert_eq!(again.uid(), "x@y");
    assert!(!again.is_repeating());
    assert!(s.to_ics().contains("BEGIN:VTIMEZONE"));
}

#[test]
fn text_cannot_add_properties() {
    let s = Series::new(
        "x\r\nATTENDEE:mailto:a@b.c",
        &titled("Hallo\r\nEND:VEVENT\r\nBEGIN:VEVENT\u{7}"),
        &days("2026-06-01", "2026-06-02"),
        None,
        now(),
    )
    .unwrap();
    let ics = s.to_ics();
    assert_eq!(ics.matches("\r\nBEGIN:VEVENT\r\n").count(), 1);
    assert!(!ics.contains("\r\nATTENDEE"));
    let rule = Repeat::Custom("FREQ=DAILY\r\nATTENDEE:mailto:a@b.c".into());
    assert_eq!(Series::new("x", &titled(""), &days("2026-06-01", "2026-06-02"), Some(&rule), now()), Err(Error::InvalidRule));
}

#[test]
fn one_is_moved_and_moved_again() {
    let mut s = mondays(Ends::After(3));
    let day = id("2026-06-08T09:00:00");
    s.update_one(day, &titled("Anders"), &timed("2026-06-09T14:00", "2026-06-09T15:00"), now()).unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01 09:00", "06-09 14:00", "06-15 09:00"]);
    s.update_one(day, &titled("Anders"), &timed("2026-06-10T14:00", "2026-06-10T15:00"), now()).unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01 09:00", "06-10 14:00", "06-15 09:00"]);
    assert_eq!(s.to_ics().matches("BEGIN:VEVENT").count(), 2);
    assert_eq!(s.occurrence(day).unwrap().details.title, "Anders");
    assert!(s.delete_one(day, now()).unwrap());
    assert_eq!(in_2026(stored(&s)), ["06-01 09:00", "06-15 09:00"]);
    assert_eq!(s.update_one(day, &titled("x"), &timed("2026-06-10T14:00", "2026-06-10T15:00"), now()), Err(Error::NoSuchOccurrence));
}

#[test]
fn all_move_and_take_the_changed_ones_along() {
    let mut s = mondays(Ends::On("2026-06-29".parse().unwrap()));
    // Another title at the usual time; another time with the usual title.
    s.update_one(id("2026-06-08T09:00:00"), &titled("Mit Gast"), &timed("2026-06-08T09:00", "2026-06-08T10:00"), now()).unwrap();
    s.update_one(id("2026-06-15T09:00:00"), &titled("Runde"), &timed("2026-06-15T16:00", "2026-06-15T17:00"), now()).unwrap();
    s.delete_one(id("2026-06-22T09:00:00"), now()).unwrap();
    let repeat = s.repeat().unwrap();
    let before = s.sequence();
    s.update_all(&titled("Neue Runde"), &timed("2026-06-01T10:00", "2026-06-01T11:30"), repeat.as_ref(), now()).unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01 10:00", "06-08 10:00", "06-15 16:00", "06-29 10:00"]);
    let all = within(&s, "2026-06-01T00:00:00Z", "2026-07-01T00:00:00Z");
    let titles: Vec<_> = all.iter().map(|o| o.details.title.as_str()).collect();
    assert_eq!(titles, ["Neue Runde", "Mit Gast", "Neue Runde", "Neue Runde"]);
    assert_eq!(all[1].when, timed("2026-06-08T10:00", "2026-06-08T11:30"));
    assert_eq!(s.sequence(), before + 1);
    assert_eq!(s.repeat().unwrap(), repeat);
}

#[test]
fn a_new_title_alone_moves_nothing() {
    let mut s = mondays(Ends::Never);
    let (sequence, when, repeat) = (s.sequence(), s.when().unwrap(), s.repeat().unwrap());
    s.update_all(&titled("Anders"), &when, repeat.as_ref(), now()).unwrap();
    assert_eq!((s.sequence(), s.when().unwrap(), s.repeat().unwrap()), (sequence, when, repeat));
}

#[test]
fn a_new_rule_drops_changes_without_a_place() {
    let mut s = mondays(Ends::Never);
    s.update_one(id("2026-06-08T09:00:00"), &titled("Weg"), &timed("2026-06-08T12:00", "2026-06-08T13:00"), now()).unwrap();
    s.update_one(id("2026-06-15T09:00:00"), &titled("Bleibt"), &timed("2026-06-15T12:00", "2026-06-15T13:00"), now()).unwrap();
    s.delete_one(id("2026-06-22T09:00:00"), now()).unwrap();
    let every_other = Repeat::Rule(RepeatRule { interval: 2, ends: Ends::After(3), ..RepeatRule::new(Frequency::Weekly) });
    let when = s.when().unwrap();
    s.update_all(&titled("Runde"), &when, Some(&every_other), now()).unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01 09:00", "06-15 12:00", "06-29 09:00"]);
    assert!(!s.to_ics().contains("EXDATE"));
    // No longer repeating: one event is left.
    s.update_all(&titled("Runde"), &when, None, now()).unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01 09:00"]);
    assert_eq!(s.to_ics().matches("BEGIN:VEVENT").count(), 1);
}

#[test]
fn the_start_has_to_fit_the_rule() {
    let tuesdays =
        Repeat::Rule(RepeatRule { days: vec![Day { weekday: Weekday::Tuesday, nth: None }], ..RepeatRule::new(Frequency::Weekly) });
    let monday = timed("2026-06-01T09:00", "2026-06-01T10:00");
    assert_eq!(Series::new("x", &titled(""), &monday, Some(&tuesdays), now()), Err(Error::StartOutsideRule));
    // A failed change leaves the series as it was.
    let mut s = Series::new("x", &titled(""), &timed("2026-06-02T09:00", "2026-06-02T10:00"), Some(&tuesdays), now()).unwrap();
    let before = s.clone();
    assert_eq!(s.update_all(&titled("neu"), &monday, Some(&tuesdays), now()), Err(Error::StartOutsideRule));
    assert_eq!(s, before);
}

#[test]
fn from_one_on_all_change() {
    let mut s = mondays(Ends::After(5));
    s.update_one(id("2026-06-08T09:00:00"), &titled("Früher"), &timed("2026-06-08T08:00", "2026-06-08T09:00"), now()).unwrap();
    s.update_one(id("2026-06-22T09:00:00"), &titled("Später"), &timed("2026-06-22T18:00", "2026-06-22T19:00"), now()).unwrap();
    let repeat = s.repeat().unwrap();
    let after = s
        .update_following(
            id("2026-06-15T09:00:00"),
            &titled("Neu"),
            &timed("2026-06-15T11:00", "2026-06-15T12:00"),
            repeat.as_ref(),
            "two",
            now(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01 09:00", "06-08 08:00"]);
    // Three of the five are left for the new one.
    assert_eq!(in_2026(stored(&after)), ["06-15 11:00", "06-22 18:00", "06-29 11:00"]);
    assert_eq!((s.uid(), after.uid()), ("one", "two"));
    assert!(!after.to_ics().contains("UID:one"));
}

#[test]
fn the_end_of_a_cut_series_holds_when_it_moves() {
    let mut s = mondays(Ends::Never);
    assert!(s.delete_following(id("2026-06-15T09:00:00"), now()).unwrap());
    assert_eq!(in_2026(stored(&s)), ["06-01 09:00", "06-08 09:00"]);
    let repeat = s.repeat().unwrap();
    s.update_all(&titled("Runde"), &timed("2026-06-01T07:00", "2026-06-01T08:00"), repeat.as_ref(), now()).unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01 07:00", "06-08 07:00"]);
}

#[test]
fn from_the_first_on_is_all() {
    let mut s = mondays(Ends::After(2));
    let repeat = s.repeat().unwrap();
    let first = id("2026-06-01T09:00:00");
    let rest =
        s.update_following(first, &titled("Neu"), &timed("2026-06-01T11:00", "2026-06-01T12:00"), repeat.as_ref(), "two", now()).unwrap();
    assert!(rest.is_none());
    assert_eq!(in_2026(stored(&s)), ["06-01 11:00", "06-08 11:00"]);
    assert!(!s.delete_following(id("2026-06-01T11:00:00"), now()).unwrap());
}

#[test]
fn the_last_one_deleted_leaves_nothing() {
    let mut s = mondays(Ends::After(2));
    assert!(s.delete_one(id("2026-06-01T09:00:00"), now()).unwrap());
    assert!(!s.delete_one(id("2026-06-08T09:00:00"), now()).unwrap());
    let mut once = Series::new("x", &titled(""), &days("2026-06-01", "2026-06-02"), None, now()).unwrap();
    assert_eq!(once.delete_one(id("2026-06-01T00:00:00"), now()), Err(Error::NotRepeating));
}

#[test]
fn timed_becomes_whole_day_and_another_zone() {
    let mut s = mondays(Ends::On("2026-06-22".parse().unwrap()));
    s.delete_one(id("2026-06-08T09:00:00"), now()).unwrap();
    let repeat = s.repeat().unwrap();
    s.update_all(&titled("Runde"), &days("2026-06-01", "2026-06-02"), repeat.as_ref(), now()).unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01", "06-15", "06-22"]);

    let mut s = mondays(Ends::On("2026-06-22".parse().unwrap()));
    s.delete_one(id("2026-06-08T09:00:00"), now()).unwrap();
    let zone = tiny_ical::Zone::iana("America/New_York");
    let at = |t| tiny_ical::Moment::new(dt(t), zone.clone()).unwrap();
    let when = tiny_ical::When::Timed { start: at("2026-06-01T20:00"), end: at("2026-06-01T21:00") };
    s.update_all(&titled("Runde"), &when, repeat.as_ref(), now()).unwrap();
    assert_eq!(in_2026(stored(&s)), ["06-01 20:00", "06-15 20:00", "06-22 20:00"]);
    let ics = s.to_ics();
    assert!(ics.contains("TZID:America/New_York") && !ics.contains("Europe/Berlin"));
}

#[test]
fn the_end_must_follow_the_start() {
    let when = timed("2026-06-01T09:00", "2026-06-01T08:00");
    assert_eq!(Series::new("x", &titled(""), &when, None, now()), Err(Error::EndBeforeStart));
    let when = days("2026-06-01", "2026-06-01");
    assert_eq!(Series::new("x", &titled(""), &when, None, now()), Err(Error::EndBeforeStart));
}

#[test]
fn rules_for_the_form() {
    let read = |start: &str, rule: &str| series(&format!("DTSTART;TZID=Europe/Berlin:{start}\nRRULE:{rule}")).repeat().unwrap().unwrap();
    let rule = |r| Repeat::Rule(r);
    assert_eq!(read("20260601T090000", "FREQ=WEEKLY;WKST=SU"), rule(RepeatRule::new(Frequency::Weekly)));
    assert_eq!(
        read("20260602T090000", "FREQ=MONTHLY;BYDAY=1TU;COUNT=6"),
        rule(RepeatRule {
            days: vec![Day { weekday: Weekday::Tuesday, nth: Some(1) }],
            ends: Ends::After(6),
            ..RepeatRule::new(Frequency::Monthly)
        })
    );
    assert_eq!(read("20260602T090000", "FREQ=YEARLY;BYMONTH=6;BYMONTHDAY=2"), rule(RepeatRule::new(Frequency::Yearly)));
    // Not for the form, but kept and accepted back.
    let weekdays = "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1";
    let Repeat::Custom(text) = read("20260630T090000", weekdays) else { panic!("custom") };
    let when = timed("2026-06-30T09:00", "2026-06-30T10:00");
    let s = Series::new("x", &titled(""), &when, Some(&Repeat::Custom(text)), now()).unwrap();
    assert_eq!(in_2026(&s)[..3], ["06-30 09:00", "07-31 09:00", "08-31 09:00"]);
}

#[test]
fn one_private_occurrence_makes_the_series_private() {
    let start = "UID:a\nDTSTART;TZID=Europe/Berlin:20260504T090000\nDURATION:PT1H";
    let file = |class: &str| {
        let text = format!(
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\n{start}\nRRULE:FREQ=WEEKLY\nEND:VEVENT\nBEGIN:VEVENT\n{start}\nRECURRENCE-ID;TZID=Europe/Berlin:20260504T090000\nCLASS:{class}\nEND:VEVENT\nEND:VCALENDAR\n"
        );
        Series::parse(&text).unwrap()
    };
    assert!(file("PRIVATE").is_private());
    assert!(!file("PUBLIC").is_private());
}
