//! Between the contract's types and tiny-ical's.

use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use tiny_calendar_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_ical::{Day, Details, Ends, Frequency, Moment, Repeat, RepeatRule, When, Zone};

use crate::i18n::validation_err;

/// An instant as stored and sent: UTC, whole seconds, so that texts sort
/// as times do.
pub fn stamp(at: Timestamp) -> String {
    Timestamp::from_second(at.as_second()).unwrap_or(at).to_string()
}

/// A calendar error the person can do something about.
pub fn ical_err(e: tiny_ical::Error) -> AppError {
    use tiny_ical::Error as E;
    match &e {
        E::NoSuchOccurrence => AppError::NotFound("occurrence not found".into()),
        E::UnknownZone(zone) => validation_err(ValidationError::new("ical-zone-unknown").arg("value", zone)),
        _ => validation_err(ValidationError::new(e.code())),
    }
}

fn zone_unknown(name: &str) -> AppError {
    validation_err(ValidationError::new("ical-zone-unknown").arg("value", name))
}

fn invalid_date(text: &str) -> AppError {
    validation_err(ValidationError::new("event-date-invalid").arg("value", text))
}

/// The zone to read a window in: the one asked for, or the person's.
pub fn reader_zone(asked: Option<&str>, own: TimeZone) -> AppResult<TimeZone> {
    match asked.map(str::trim).filter(|z| !z.is_empty()) {
        None => Ok(own),
        Some(name) => Zone::iana(name).map(|z| z.tz().clone()).ok_or_else(|| zone_unknown(name)),
    }
}

/// An end of the window asked for: a date or an instant.
pub fn window_end(text: &str, zone: &TimeZone) -> AppResult<Timestamp> {
    let text = text.trim();
    if text.contains('T') {
        return text.parse().map_err(|_| invalid_date(text));
    }
    let day: Date = text.parse().map_err(|_| invalid_date(text))?;
    zone.to_timestamp(day.at(0, 0, 0, 0)).map_err(|_| invalid_date(text))
}

// ---- Times ----

pub fn time_of(when: &When) -> EventTime {
    match when {
        When::AllDay { start, end } => EventTime {
            all_day: true,
            start: start.to_string(),
            end: end.yesterday().unwrap_or(*end).to_string(),
            zone: None,
            end_zone: None,
        },
        When::Timed { start, end } => {
            let id = |m: &Moment| m.zone().map(|z| z.id().to_string());
            EventTime {
                all_day: false,
                start: start.local().to_string(),
                end: end.local().to_string(),
                zone: id(start),
                end_zone: id(end).filter(|z| Some(z) != id(start).as_ref()),
            }
        }
    }
}

/// `current` is the event's time before the change. What stays the same
/// in it is taken over as it is: a zone only its file describes, or the
/// second of two equal hours, can't be written in an [`EventTime`].
pub fn when_of(time: &EventTime, current: Option<&When>, own: &TimeZone) -> AppResult<When> {
    if time.all_day {
        let day = |text: &str| -> AppResult<Date> {
            Some(text.trim()).filter(|t| !t.contains('T')).and_then(|t| t.parse().ok()).ok_or_else(|| invalid_date(text))
        };
        let (start, last) = (day(&time.start)?, day(&time.end)?);
        let end = last.checked_add(1.day()).map_err(|_| invalid_date(&time.end))?;
        return Ok(When::AllDay { start, end });
    }
    let (was_start, was_end) = match current {
        Some(When::Timed { start, end }) => (Some(start), Some(end)),
        _ => (None, None),
    };
    let known = |name: &str| [was_start, was_end].into_iter().flatten().filter_map(Moment::zone).find(|z| z.id() == name).cloned();
    let named = |name: &str| known(name).or_else(|| Zone::iana(name)).ok_or_else(|| zone_unknown(name));
    let given = |z: &Option<String>| z.as_deref().map(str::trim).filter(|z| !z.is_empty()).map(str::to_string);

    let zone = match (given(&time.zone), was_start) {
        (Some(name), _) => Some(named(&name)?),
        (None, Some(was)) => was.zone().cloned(),
        (None, None) => Some(own.iana_name().and_then(Zone::iana).unwrap_or_else(Zone::utc)),
    };
    let end_zone = match given(&time.end_zone) {
        Some(name) => Some(named(&name)?),
        None => zone.clone(),
    };
    let moment = |text: &str, zone: Option<Zone>, was: Option<&Moment>| -> AppResult<Moment> {
        let local: DateTime =
            Some(text.trim()).filter(|t| t.contains('T')).and_then(|t| t.parse().ok()).ok_or_else(|| invalid_date(text))?;
        match was {
            Some(was) if was.local() == local && was.zone() == zone.as_ref() => Ok(was.clone()),
            _ => Moment::new(local, zone).map_err(ical_err),
        }
    };
    Ok(When::Timed { start: moment(&time.start, zone, was_start)?, end: moment(&time.end, end_zone, was_end)? })
}

// ---- Details ----

pub fn details_of(e: &EventFields) -> Details {
    let line = |s: &str| s.split(char::is_control).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ").trim().to_string();
    Details {
        title: line(&e.title),
        location: line(&e.location),
        notes: e.notes.replace("\r\n", "\n").trim_end().to_string(),
        busy: !e.free,
        private: e.private,
    }
}

pub fn fields_of(details: &Details, when: &When, repeat: Option<&Repeat>) -> EventFields {
    EventFields {
        title: details.title.clone(),
        location: details.location.clone(),
        notes: details.notes.clone(),
        free: !details.busy,
        private: details.private,
        time: time_of(when),
        repeat: repeat.map(repeat_out),
    }
}

// ---- Repeating ----

const DAYS: [(&str, Weekday); 7] = [
    ("MO", Weekday::Monday),
    ("TU", Weekday::Tuesday),
    ("WE", Weekday::Wednesday),
    ("TH", Weekday::Thursday),
    ("FR", Weekday::Friday),
    ("SA", Weekday::Saturday),
    ("SU", Weekday::Sunday),
];

fn repeat_out(repeat: &Repeat) -> EventRepeat {
    let rule = match repeat {
        Repeat::Custom(rule) => return EventRepeat { frequency: CUSTOM.into(), rule: Some(rule.clone()), ..Default::default() },
        Repeat::Rule(rule) => rule,
    };
    let frequency = match rule.frequency {
        Frequency::Daily => "daily",
        Frequency::Weekly => "weekly",
        Frequency::Monthly => "monthly",
        Frequency::Yearly => "yearly",
    };
    let day = |d: &Day| {
        let name = DAYS.iter().find(|(_, w)| *w == d.weekday).map_or("", |(n, _)| n);
        d.nth.map_or_else(|| name.to_string(), |n| format!("{n}{name}"))
    };
    let (until, count) = match rule.ends {
        Ends::Never => (None, None),
        Ends::On(day) => (Some(day.to_string()), None),
        Ends::After(n) => (None, Some(n)),
    };
    EventRepeat {
        frequency: frequency.into(),
        interval: Some(rule.interval),
        days: rule.days.iter().map(day).collect(),
        until,
        count,
        rule: None,
    }
}

pub fn repeat_in(repeat: &EventRepeat) -> AppResult<Repeat> {
    let invalid = |value: &str| validation_err(ValidationError::new("event-repeat-invalid").arg("value", value));
    let frequency = match repeat.frequency.as_str() {
        CUSTOM => return repeat.rule.clone().map(Repeat::Custom).ok_or_else(|| invalid(CUSTOM)),
        "daily" => Frequency::Daily,
        "weekly" => Frequency::Weekly,
        "monthly" => Frequency::Monthly,
        "yearly" => Frequency::Yearly,
        other => return Err(invalid(other)),
    };
    let mut rule = RepeatRule::new(frequency);
    rule.interval = repeat.interval.unwrap_or(1);
    if rule.interval == 0 {
        return Err(invalid("0"));
    }
    for text in &repeat.days {
        let upper = text.trim().to_ascii_uppercase();
        let (weekday, number) = DAYS.iter().find_map(|(n, w)| upper.strip_suffix(n).map(|rest| (*w, rest))).ok_or_else(|| invalid(text))?;
        let nth = if number.is_empty() { None } else { Some(number.parse().map_err(|_| invalid(text))?) };
        rule.days.push(Day { weekday, nth });
    }
    rule.ends = match (repeat.until.as_deref().map(str::trim).filter(|u| !u.is_empty()), repeat.count) {
        (None, None) => Ends::Never,
        (Some(day), None) => Ends::On(day.parse().map_err(|_| invalid_date(day))?),
        (None, Some(n)) if n > 0 => Ends::After(n),
        (_, Some(n)) => return Err(invalid(&n.to_string())),
    };
    Ok(Repeat::Rule(rule))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn berlin() -> TimeZone {
        TimeZone::get("Europe/Berlin").unwrap()
    }

    fn timed(start: &str, end: &str, zone: Option<&str>) -> EventTime {
        EventTime { all_day: false, start: start.into(), end: end.into(), zone: zone.map(Into::into), end_zone: None }
    }

    #[test]
    fn whole_days_end_on_their_last_day() {
        let time = EventTime { all_day: true, start: "2026-02-27".into(), end: "2026-02-28".into(), ..Default::default() };
        let when = when_of(&time, None, &berlin()).unwrap();
        assert_eq!(when, When::AllDay { start: "2026-02-27".parse().unwrap(), end: "2026-03-01".parse().unwrap() });
        assert_eq!(time_of(&when), time);
        assert!(when_of(&EventTime { all_day: true, ..timed("2026-02-27T09:00", "2026-02-27", None) }, None, &berlin()).is_err());
        assert!(when_of(&timed("2026-02-27", "2026-02-28", None), None, &berlin()).is_err(), "a time needs a clock time");
    }

    #[test]
    fn a_zone_is_the_persons_unless_given_and_stays_on_a_change() {
        let new = when_of(&timed("2026-06-01T09:00", "2026-06-01T10:00", None), None, &berlin()).unwrap();
        assert_eq!(time_of(&new).zone.as_deref(), Some("Europe/Berlin"));
        let later = when_of(&timed("2026-06-01T11:00", "2026-06-01T12:00", None), Some(&new), &TimeZone::UTC).unwrap();
        assert_eq!(time_of(&later).zone.as_deref(), Some("Europe/Berlin"));
        let floating = Moment::Floating("2026-06-01T09:00".parse().unwrap());
        let floating = When::Timed { start: floating.clone(), end: floating };
        let kept = when_of(&timed("2026-06-01T11:00", "2026-06-01T12:00", None), Some(&floating), &berlin()).unwrap();
        assert_eq!(time_of(&kept).zone, None);
        assert!(when_of(&timed("2026-06-01T09:00", "2026-06-01T10:00", Some("Mars/Olympus")), None, &berlin()).is_err());
    }

    #[test]
    fn the_second_of_a_doubled_hour_survives_a_change_of_title() {
        let zone = Zone::iana("Europe/Berlin").unwrap();
        let at = |s: &str| Moment::Zoned { at: s.parse().unwrap(), zone: zone.clone() };
        // 02:30 for the second time.
        let when = When::Timed { start: at("2026-10-25T01:30:00Z"), end: at("2026-10-25T02:30:00Z") };
        assert_eq!(when_of(&time_of(&when), Some(&when), &berlin()).unwrap(), when);
    }

    #[test]
    fn repeats_go_both_ways() {
        let r = EventRepeat {
            frequency: "monthly".into(),
            interval: Some(2),
            days: vec!["-1FR".into()],
            until: Some("2026-12-31".into()),
            ..Default::default()
        };
        assert_eq!(repeat_out(&repeat_in(&r).unwrap()), r);
        for bad in [
            EventRepeat { frequency: "hourly".into(), ..Default::default() },
            EventRepeat { interval: Some(0), ..r.clone() },
            EventRepeat { days: vec!["XX".into()], ..r.clone() },
            EventRepeat { count: Some(3), ..r.clone() },
            EventRepeat { frequency: CUSTOM.into(), ..Default::default() },
        ] {
            assert!(repeat_in(&bad).is_err(), "{bad:?}");
        }
    }
}
