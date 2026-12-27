//! The event form as it is sent: plain texts, so that whatever was typed
//! can be shown again.

use std::collections::HashMap;

use jiff::civil::Date;
use jiff::ToSpan;
use serde::Deserialize;
use tiny_calendar_api::*;

/// The event repeats in a way the form has no fields for. It stays.
pub const KEEP: &str = "keep";
const MONTHLY_NTH: &str = "monthly-nth";
const MONTHLY_LAST: &str = "monthly-last";
pub const REPEATS: [&str; 6] = ["daily", "weekly", "monthly", MONTHLY_NTH, MONTHLY_LAST, "yearly"];

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct EventForm {
    pub calendar: String,
    pub title: String,
    pub location: String,
    pub notes: String,
    pub all_day: String,
    pub start_date: String,
    pub start_time: String,
    pub end_date: String,
    pub end_time: String,
    pub zone: String,
    pub end_zone: String,
    pub repeat: String,
    pub every: String,
    pub mo: String,
    pub tu: String,
    pub we: String,
    pub th: String,
    pub fr: String,
    pub sa: String,
    pub su: String,
    /// Empty (never), `until` or `count`.
    pub ends: String,
    pub until: String,
    pub count: String,
    pub private: String,
    pub free: String,
    /// Minutes before; only on a new event.
    pub reminder: String,
    /// The record it is about; only on a new event.
    pub link: String,
    /// Addresses to invite; only on a new event.
    pub guests: String,
    // Which event, and where to go back to.
    pub scope: String,
    pub occurrence: String,
    pub etag: String,
    pub view: String,
    /// `with_<id>` for each colleague to invite; only on a new event.
    #[serde(flatten)]
    pub rest: HashMap<String, String>,
}

/// Which one of its weekday in the month: 1 for the first.
fn nth(d: Date) -> i8 {
    (d.day() - 1) / 7 + 1
}

fn is_last(d: Date) -> bool {
    d.day() + 7 > d.days_in_month()
}

fn weekday_name(d: Date) -> String {
    super::text::WEEKDAYS[d.weekday().to_monday_zero_offset() as usize].to_ascii_uppercase()
}

/// The weekdays of a series that moves by some days. If that takes only
/// some of them into another week, it changes which weeks they fall in, so
/// with weeks left out in between they stay for the person to choose.
fn weekdays_moved(on: [bool; 7], by: i32, every: u32) -> [bool; 7] {
    let to = |i: usize| i as i32 + by;
    let mut weeks = (0..7).filter(|i| on[*i]).map(|i| to(i).div_euclid(7));
    let first = weeks.next();
    if every > 1 && weeks.any(|w| Some(w) != first) {
        return on;
    }
    let mut moved = [false; 7];
    for i in (0..7).filter(|i| on[*i]) {
        moved[to(i).rem_euclid(7) as usize] = true;
    }
    moved
}

/// Whom a form invites: a checkbox for each colleague, and addresses with
/// anything between them.
pub fn invited(boxes: &HashMap<String, String>, addresses: &str) -> Invite {
    let mut person_ids: Vec<i64> = boxes.keys().filter_map(|k| k.strip_prefix("with_")?.parse().ok()).collect();
    person_ids.sort_unstable();
    let split = addresses.split(|c: char| c.is_whitespace() || c == ',' || c == ';');
    Invite { person_ids, emails: split.filter(|e| !e.is_empty()).map(str::to_string).collect() }
}

impl EventForm {
    /// The form for an event as it is.
    pub fn of(e: &EventFields) -> Self {
        let on = |b: bool| if b { "1".to_string() } else { String::new() };
        let split = |t: &str| {
            let (date, time) = t.split_once('T').unwrap_or((t, ""));
            (date.to_string(), time.get(..5).unwrap_or_default().to_string())
        };
        let ((start_date, start_time), (end_date, end_time)) = (split(&e.time.start), split(&e.time.end));
        let mut form = EventForm {
            title: e.title.clone(),
            location: e.location.clone(),
            notes: e.notes.clone(),
            all_day: on(e.time.all_day),
            start_date,
            start_time,
            end_date,
            end_time,
            zone: e.time.zone.clone().unwrap_or_default(),
            end_zone: e.time.end_zone.clone().unwrap_or_default(),
            private: on(e.private),
            free: on(e.free),
            every: "1".into(),
            ..Default::default()
        };
        if let Some(r) = &e.repeat {
            form.fill_repeat(r);
        }
        form
    }

    fn days_mut(&mut self) -> [&mut String; 7] {
        [&mut self.mo, &mut self.tu, &mut self.we, &mut self.th, &mut self.fr, &mut self.sa, &mut self.su]
    }

    pub fn days(&self) -> [&str; 7] {
        [&self.mo, &self.tu, &self.we, &self.th, &self.fr, &self.sa, &self.su]
    }

    fn fill_repeat(&mut self, r: &EventRepeat) {
        let start: Option<Date> = self.start_date.parse().ok();
        let plain: Option<Vec<usize>> = r
            .days
            .iter()
            .map(|d| super::text::WEEKDAYS.iter().position(|w| w.eq_ignore_ascii_case(d)))
            .collect::<Option<Vec<_>>>()
            .filter(|_| r.frequency == "weekly");
        let repeat = match (r.frequency.as_str(), r.days.as_slice(), start) {
            (f @ ("daily" | "monthly" | "yearly"), [], _) => f,
            ("weekly", _, _) if plain.is_some() => "weekly",
            ("monthly", [day], Some(d)) if *day == format!("{}{}", nth(d), weekday_name(d)) => MONTHLY_NTH,
            ("monthly", [day], Some(d)) if *day == format!("-1{}", weekday_name(d)) && is_last(d) => MONTHLY_LAST,
            _ => KEEP,
        };
        self.repeat = repeat.into();
        self.every = r.interval.unwrap_or(1).to_string();
        for i in plain.unwrap_or_default() {
            *self.days_mut()[i] = "1".into();
        }
        if let Some(until) = &r.until {
            (self.ends, self.until) = ("until".into(), until.clone());
        } else if let Some(n) = r.count {
            (self.ends, self.count) = ("count".into(), n.to_string());
        }
    }

    /// How many days later the event starts in `new`.
    fn days_to(&self, new: &EventForm) -> i32 {
        let day = |f: &EventForm| f.start_date.trim().parse::<Date>().ok();
        day(self).zip(day(new)).and_then(|(old, new)| old.until(new).ok()).map_or(0, |s| s.get_days())
    }

    /// Everything but the repeat.
    pub fn fields(&self) -> Result<EventFields, ValidationError> {
        let all_day = !self.all_day.is_empty();
        let at = |date: &str, time: &str| {
            let (date, time) = (date.trim(), time.trim());
            if date.is_empty() || (time.is_empty() && !all_day) {
                return Err(ValidationError::new("event-time-required"));
            }
            Ok(if all_day { date.to_string() } else { format!("{date}T{time}") })
        };
        let given = |z: &str| Some(z.trim().to_string()).filter(|z| !z.is_empty() && !all_day);
        Ok(EventFields {
            title: self.title.clone(),
            location: self.location.clone(),
            notes: self.notes.clone(),
            free: !self.free.is_empty(),
            private: !self.private.is_empty(),
            time: EventTime {
                all_day,
                start: at(&self.start_date, &self.start_time)?,
                end: at(&self.end_date, &self.end_time)?,
                zone: given(&self.zone),
                end_zone: given(&self.end_zone),
            },
            repeat: None,
        })
    }

    /// `start` is the first day, `current` how the event repeats now, and
    /// `shown` the form the person was given. What was left alone in it
    /// moves along when the event goes to another day.
    pub fn repeats(
        &self,
        start: &str,
        current: Option<&EventRepeat>,
        shown: Option<&EventForm>,
    ) -> Result<Option<EventRepeat>, ValidationError> {
        let chosen = |f: &EventForm| {
            let days = f.days().map(|d| !d.is_empty());
            (f.repeat.clone(), f.every.clone(), days, f.ends.clone(), f.until.clone(), f.count.clone())
        };
        let moved = shown.map_or(0, |s| s.days_to(self));
        let by_weekday = |f: &EventForm| match f.repeat.as_str() {
            "weekly" => f.days().iter().any(|d| !d.is_empty()),
            other => other == MONTHLY_NTH || other == MONTHLY_LAST,
        };
        let untouched = shown.is_some_and(|s| chosen(s) == chosen(self));
        if self.repeat == KEEP || (untouched && (moved == 0 || !by_weekday(self))) {
            return Ok(current.cloned());
        }
        if self.repeat.is_empty() {
            return Ok(None);
        }
        let number = |text: &str| text.trim().parse::<u32>().map_err(|_| ValidationError::new("event-repeat-invalid").arg("value", text));
        let every = if self.every.trim().is_empty() { 1 } else { number(&self.every)? };
        let interval = u16::try_from(every).map_err(|_| ValidationError::new("event-repeat-invalid").arg("value", self.every.as_str()))?;
        let first = start.get(..10).and_then(|d| d.parse::<Date>().ok());
        let (frequency, days) = match (self.repeat.as_str(), first) {
            ("weekly", _) => {
                let mut on = self.days().map(|d| !d.is_empty());
                if shown.is_some_and(|s| s.days().map(|d| !d.is_empty()) == on) {
                    on = weekdays_moved(on, moved, every);
                }
                let all = super::text::WEEKDAYS.iter().zip(on);
                ("weekly", all.filter(|(_, on)| *on).map(|(d, _)| d.to_ascii_uppercase()).collect())
            }
            (MONTHLY_NTH, Some(d)) => ("monthly", vec![format!("{}{}", nth(d), weekday_name(d))]),
            (MONTHLY_LAST, Some(d)) => ("monthly", vec![format!("-1{}", weekday_name(d))]),
            (other, _) => (other, Vec::new()),
        };
        let (until, count) = match self.ends.as_str() {
            "until" if self.until.trim().is_empty() => return Err(ValidationError::new("event-repeat-end-required")),
            "count" if self.count.trim().is_empty() => return Err(ValidationError::new("event-repeat-end-required")),
            "until" => {
                let until = self.until.trim();
                let day = until.parse::<Date>().ok();
                let same = shown.is_some_and(|s| (&s.ends, &s.until) == (&self.ends, &self.until));
                let last = day.filter(|_| same).and_then(|d| d.checked_add(moved.days()).ok()).or(day);
                if last.zip(first).is_some_and(|(last, first)| last < first) {
                    return Err(ValidationError::new("event-repeat-end-before-start"));
                }
                (Some(last.map_or_else(|| until.to_string(), |d| d.to_string())), None)
            }
            "count" => (None, Some(number(&self.count)?)),
            _ => (None, None),
        };
        Ok(Some(EventRepeat { frequency: frequency.into(), interval: Some(interval), days, until, count, rule: None }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(repeat: EventRepeat) -> EventFields {
        EventFields {
            time: EventTime { start: "2026-03-31T09:00:00".into(), end: "2026-03-31T10:00:00".into(), ..Default::default() },
            repeat: Some(repeat),
            ..Default::default()
        }
    }

    #[test]
    fn repeats_survive_the_form() {
        // 31 March 2026 is the fifth and last Tuesday.
        for (frequency, days, shown) in [
            ("weekly", vec!["TU", "FR"], "weekly"),
            ("daily", vec![], "daily"),
            ("monthly", vec!["5TU"], MONTHLY_NTH),
            ("monthly", vec!["-1TU"], MONTHLY_LAST),
            ("monthly", vec!["-1FR"], KEEP),
            ("yearly", vec!["1MO"], KEEP),
        ] {
            let r = EventRepeat {
                frequency: frequency.into(),
                interval: Some(2),
                days: days.into_iter().map(Into::into).collect(),
                until: Some("2027-01-01".into()),
                ..Default::default()
            };
            let form = EventForm::of(&event(r.clone()));
            assert_eq!(form.repeat, shown);
            assert_eq!(form.repeats("2026-03-31", Some(&r), None).unwrap(), Some(r));
        }
    }

    #[test]
    fn a_series_takes_its_weekdays_along() {
        let on = |frequency: &str, days: &[&str]| EventRepeat {
            frequency: frequency.into(),
            interval: Some(1),
            days: days.iter().map(|d| d.to_string()).collect(),
            until: Some("2026-06-30".into()),
            ..Default::default()
        };
        // From Tuesday, 31 March, by some days.
        let to = |r: &EventRepeat, day: &str| {
            let shown = EventForm::of(&event(r.clone()));
            let sent = EventForm { start_date: day.into(), ..shown.clone() };
            sent.repeats(day, Some(r), Some(&shown)).unwrap().unwrap()
        };
        let moved = to(&on("weekly", &["TU"]), "2026-04-02");
        assert_eq!((moved.days, moved.until.as_deref()), (vec!["TH".to_string()], Some("2026-07-02")));
        assert_eq!(to(&on("weekly", &["TU", "SU"]), "2026-04-01").days, ["MO", "WE"]);
        assert_eq!(to(&on("weekly", &["TU"]), "2026-04-07").days, ["TU"]);
        assert_eq!(to(&on("monthly", &["5TU"]), "2026-04-02").days, ["1TH"]);
        // Every other week, Sunday would come a week too early or late.
        let other = EventRepeat { interval: Some(2), ..on("weekly", &["TU", "SU"]) };
        assert_eq!(to(&other, "2026-04-01").days, ["TU", "SU"]);
        // Other weekdays chosen: as chosen.
        let r = on("weekly", &["TU"]);
        let shown = EventForm::of(&event(r.clone()));
        let sent = EventForm { start_date: "2026-04-02".into(), fr: "1".into(), th: "1".into(), tu: String::new(), ..shown.clone() };
        assert_eq!(sent.repeats("2026-04-02", Some(&r), Some(&shown)).unwrap().unwrap().days, ["TH", "FR"]);
        let early = EventForm { until: "2026-03-01".into(), ..shown.clone() };
        assert_eq!(early.repeats("2026-03-31", Some(&r), Some(&shown)).unwrap_err().code, "event-repeat-end-before-start");
    }

    #[test]
    fn an_untouched_repeat_stays_as_it_is_and_a_new_one_is_read() {
        let r = EventRepeat { frequency: "weekly".into(), days: vec!["TU".into()], ..Default::default() };
        let shown = EventForm::of(&event(r.clone()));
        // Moved to another day: the rule is the event's to move.
        assert_eq!(shown.repeats("2026-04-01", Some(&r), Some(&shown)).unwrap(), Some(r.clone()));
        let off = EventForm { repeat: String::new(), ..shown.clone() };
        assert_eq!(off.repeats("2026-03-31", Some(&r), Some(&shown)).unwrap(), None);
        let open = EventForm { ends: "until".into(), ..shown.clone() };
        assert_eq!(open.repeats("2026-03-31", Some(&r), Some(&shown)).unwrap_err().code, "event-repeat-end-required");
        assert_eq!(EventForm { end_time: String::new(), ..shown }.fields().unwrap_err().code, "event-time-required");
    }
}
