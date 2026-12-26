//! When things take place: windows, clock changes, zones, exceptions.

mod common;
use common::*;
use jiff::tz::TimeZone;
use tiny_ical::{Error, Series, When};

#[test]
fn a_daily_event_from_long_ago_is_still_there() {
    // calcard alone stops after a number counted from 2010.
    let s = series("DTSTART;TZID=Europe/Berlin:20100101T090000\nDURATION:PT1H\nRRULE:FREQ=DAILY");
    let week = within(&s, "2026-07-06T00:00:00Z", "2026-07-13T00:00:00Z");
    assert_eq!(week.len(), 7);
    assert_eq!(starts(&week[0].when), "07-06 09:00");
}

#[test]
fn nine_stays_nine_over_both_clock_changes() {
    let s = series("DTSTART;TZID=Europe/Berlin:20260323T090000\nDURATION:PT1H\nRRULE:FREQ=WEEKLY");
    let at = |from, to| within(&s, from, to)[0].when.instants(&berlin()).unwrap().0;
    assert_eq!(at("2026-03-23T00:00:00Z", "2026-03-24T00:00:00Z"), ts("2026-03-23T08:00:00Z"));
    assert_eq!(at("2026-03-30T00:00:00Z", "2026-03-31T00:00:00Z"), ts("2026-03-30T07:00:00Z"));
    assert_eq!(at("2026-10-26T00:00:00Z", "2026-10-27T00:00:00Z"), ts("2026-10-26T08:00:00Z"));
}

#[test]
fn the_missing_and_the_doubled_hour() {
    let s = series("DTSTART;TZID=Europe/Berlin:20260101T023000\nDTEND;TZID=Europe/Berlin:20260101T033000\nRRULE:FREQ=DAILY");
    // 29 March has no 02:30: an hour later on the clock, still one long.
    let march = &within(&s, "2026-03-29T00:00:00Z", "2026-03-29T12:00:00Z")[0];
    assert_eq!(march.when.instants(&berlin()).unwrap(), (ts("2026-03-29T01:30:00Z"), ts("2026-03-29T02:30:00Z")));
    assert_eq!(starts(&march.when), "03-29 03:30");
    // 25 October has two: the first one.
    let october = &within(&s, "2026-10-24T22:00:00Z", "2026-10-25T12:00:00Z")[0];
    assert_eq!(october.when.instants(&berlin()).unwrap(), (ts("2026-10-25T00:30:00Z"), ts("2026-10-25T01:30:00Z")));
}

#[test]
fn an_exception_in_the_missing_hour_is_found_either_way() {
    for exception in ["EXDATE;TZID=Europe/Berlin:20260329T023000", "EXDATE:20260329T013000Z"] {
        let s = series(&format!("DTSTART;TZID=Europe/Berlin:20260328T023000\nRRULE:FREQ=DAILY;COUNT=3\n{exception}"));
        assert_eq!(in_2026(&s), ["03-28 02:30", "03-30 02:30"], "{exception}");
    }
}

#[test]
fn an_end_in_utc_includes_the_last_one() {
    // 09:00 in Berlin is 07:00 UTC. Compared as they stand, 30 March is lost.
    let s = series("DTSTART;TZID=Europe/Berlin:20260316T090000\nRRULE:FREQ=WEEKLY;UNTIL=20260330T070000Z");
    assert_eq!(in_2026(&s), ["03-16 09:00", "03-23 09:00", "03-30 09:00"]);
    // A second less leaves it out.
    let s = series("DTSTART;TZID=Europe/Berlin:20260316T090000\nRRULE:FREQ=WEEKLY;UNTIL=20260330T065959Z");
    assert_eq!(in_2026(&s), ["03-16 09:00", "03-23 09:00"]);
    // West of Greenwich the UTC date is a day ahead.
    let s = series("DTSTART;TZID=America/Los_Angeles:20260601T200000\nRRULE:FREQ=DAILY;UNTIL=20260603T030000Z");
    assert_eq!(in_2026(&s), ["06-01 20:00", "06-02 20:00"]);
}

#[test]
fn whole_days_are_the_readers() {
    let s = series("DTSTART;VALUE=DATE:20260328\nRRULE:FREQ=DAILY;COUNT=3");
    assert_eq!(in_2026(&s), ["03-28", "03-29", "03-30"]);
    let o = &within(&s, "2026-03-28T23:00:00Z", "2026-03-29T12:00:00Z")[0];
    // The day of the change has 23 hours.
    assert_eq!(o.when.instants(&berlin()).unwrap(), (ts("2026-03-28T23:00:00Z"), ts("2026-03-29T22:00:00Z")));
    let tokyo = TimeZone::get("Asia/Tokyo").unwrap();
    assert_eq!(o.when.instants(&tokyo).unwrap().0, ts("2026-03-28T15:00:00Z"));
}

#[test]
fn leap_days_and_short_months() {
    let s = series("DTSTART;VALUE=DATE:20240229\nRRULE:FREQ=YEARLY");
    let all = within(&s, "2024-01-01T00:00:00Z", "2033-01-01T00:00:00Z");
    assert_eq!(all.len(), 3);
    let s = series("DTSTART;TZID=Europe/Berlin:20260131T100000\nRRULE:FREQ=MONTHLY;COUNT=3");
    assert_eq!(in_2026(&s), ["01-31 10:00", "03-31 10:00", "05-31 10:00"]);
}

#[test]
fn a_duration_in_days_goes_by_the_calendar() {
    let s = series("DTSTART;TZID=Europe/Berlin:20260328T120000\nDURATION:P1D");
    assert_eq!(within(&s, "2026-03-28T00:00:00Z", "2026-03-30T00:00:00Z")[0].when, timed("2026-03-28T12:00", "2026-03-29T12:00"));
    let s = series("DTSTART;TZID=Europe/Berlin:20260328T120000\nDURATION:PT24H");
    assert_eq!(within(&s, "2026-03-28T00:00:00Z", "2026-03-30T00:00:00Z")[0].when, timed("2026-03-28T12:00", "2026-03-29T13:00"));
}

#[test]
fn the_window_takes_what_overlaps() {
    let s = series("DTSTART:20260701T220000Z\nDTEND:20260702T020000Z");
    assert_eq!(within(&s, "2026-07-02T01:59:00Z", "2026-07-03T00:00:00Z").len(), 1);
    assert_eq!(within(&s, "2026-07-02T02:00:00Z", "2026-07-03T00:00:00Z").len(), 0);
    assert_eq!(within(&s, "2026-07-01T00:00:00Z", "2026-07-01T22:00:00Z").len(), 0);
    // Without a length it counts where it starts.
    let s = series("DTSTART:20260701T220000Z");
    assert_eq!(within(&s, "2026-07-01T22:00:00Z", "2026-07-02T00:00:00Z").len(), 1);
}

#[test]
fn moved_cancelled_and_extra_ones() {
    let text = event("DTSTART;TZID=Europe/Berlin:20260601T090000\nDURATION:PT1H\nRRULE:FREQ=WEEKLY;COUNT=4\nRDATE;TZID=Europe/Berlin:20260603T110000\nSUMMARY:Runde").replace(
        "END:VCALENDAR",
        "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID:20260608T070000Z\r\nDTSTART;TZID=Europe/Berlin:20260702T150000\r\nDURATION:PT2H\r\nSUMMARY:Verlegt\r\nEND:VEVENT\r\n\
         BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID;TZID=Europe/Berlin:20260615T090000\r\nDTSTART;TZID=Europe/Berlin:20260615T090000\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nEND:VCALENDAR",
    );
    let s = Series::parse(&text).unwrap();
    assert_eq!(in_2026(&s), ["06-01 09:00", "06-03 11:00", "06-22 09:00", "07-02 15:00"]);
    // A window that only holds the new time of the one from 8 June.
    let july = within(&s, "2026-07-01T00:00:00Z", "2026-07-31T00:00:00Z");
    assert_eq!(
        (july[0].id.to_string().as_str(), july[0].details.title.as_str(), july[0].changed),
        ("2026-06-08T09:00:00", "Verlegt", true)
    );
    // Its old place is empty.
    assert_eq!(within(&s, "2026-06-08T00:00:00Z", "2026-06-09T00:00:00Z").len(), 0);
    assert_eq!(s.occurrence("2026-06-15T09:00:00".parse().unwrap()), Err(Error::NoSuchOccurrence));
}

#[test]
fn a_change_for_all_that_follow_is_shown() {
    let text = event("DTSTART;TZID=Europe/Berlin:20260601T090000\nDURATION:PT1H\nRRULE:FREQ=WEEKLY;COUNT=4").replace(
        "END:VCALENDAR",
        "BEGIN:VEVENT\r\nUID:one\r\nRECURRENCE-ID;RANGE=THISANDFUTURE;TZID=Europe/Berlin:20260615T090000\r\nDTSTART;TZID=Europe/Berlin:20260616T100000\r\nDURATION:PT1H\r\nEND:VEVENT\r\nEND:VCALENDAR",
    );
    let mut s = Series::parse(&text).unwrap();
    assert_eq!(in_2026(&s), ["06-01 09:00", "06-08 09:00", "06-16 10:00", "06-23 10:00"]);
    assert_eq!(s.delete_one("2026-06-08T09:00:00".parse().unwrap(), now()), Err(Error::UnsupportedRange));
}

#[test]
fn the_start_counts_even_off_the_rule() {
    // A Wednesday, repeated on Mondays.
    let s = series("DTSTART;TZID=Europe/Berlin:20260603T090000\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=3");
    assert_eq!(in_2026(&s), ["06-03 09:00", "06-08 09:00", "06-15 09:00"]);
}

#[test]
fn an_invitation_to_one_occurrence_stands_alone() {
    let mut s =
        series("RECURRENCE-ID;TZID=Europe/Berlin:20260608T090000\nDTSTART;TZID=Europe/Berlin:20260608T100000\nDURATION:PT1H\nSUMMARY:Gast");
    assert_eq!(in_2026(&s), ["06-08 10:00"]);
    assert_eq!(s.details().title, "Gast");
    assert_eq!(s.update_all(&titled("x"), &timed("2026-06-08T10:00", "2026-06-08T11:00"), None, now()), Err(Error::NoSeries));
}

#[test]
fn rules_within_a_day_are_refused() {
    for rule in [
        "FREQ=SECONDLY",
        "FREQ=MINUTELY",
        "FREQ=HOURLY;COUNT=2",
        "FREQ=DAILY;BYHOUR=9,15",
        "FREQ=DAILY;BYMINUTE=0,30",
        "FREQ=DAILY;BYSECOND=1,2",
        "RSCALE=HEBREW;FREQ=YEARLY",
    ] {
        assert_eq!(Series::parse(&event(&format!("DTSTART:20260101T000000Z\nRRULE:{rule}"))), Err(Error::UnsupportedRule), "{rule}");
    }
}

#[test]
fn a_rule_that_never_fits_ends_by_itself() {
    let s = series("DTSTART;TZID=Europe/Berlin:20260101T090000\nRRULE:FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30");
    assert_eq!(in_2026(&s), ["01-01 09:00"]);
    assert!(s.has_occurrences().unwrap());
}

#[test]
fn bounds_for_the_database() {
    let b = |lines: &str| series(lines).bounds(&berlin()).unwrap().unwrap();
    assert_eq!(b("DTSTART:20260601T090000Z\nDTEND:20260601T100000Z"), (ts("2026-06-01T09:00:00Z"), Some(ts("2026-06-01T10:00:00Z"))));
    assert_eq!(b("DTSTART:20260601T090000Z\nDURATION:PT1H\nRRULE:FREQ=DAILY;COUNT=3").1, Some(ts("2026-06-03T10:00:00Z")));
    assert_eq!(b("DTSTART:20260601T090000Z\nRRULE:FREQ=DAILY"), (ts("2026-06-01T09:00:00Z"), None));
}

#[test]
fn times_without_a_zone_follow_the_reader() {
    let s = series("DTSTART:20260701T090000\nDTEND:20260701T100000");
    let When::Timed { start, .. } = s.when().unwrap() else { panic!("timed") };
    assert!(start.zone().is_none());
    assert_eq!(start.instant(&berlin()).unwrap(), ts("2026-07-01T07:00:00Z"));
    assert_eq!(start.instant(&TimeZone::UTC).unwrap(), ts("2026-07-01T09:00:00Z"));
}
