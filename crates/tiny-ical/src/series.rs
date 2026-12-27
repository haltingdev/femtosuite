//! One UID: the event and its changed occurrences.

use calcard::icalendar::{
    ICalendar, ICalendarClassification, ICalendarComponent, ICalendarComponentType, ICalendarEntry, ICalendarParameterName,
    ICalendarPeriod, ICalendarProperty, ICalendarStatus, ICalendarTransparency, ICalendarValue,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::rule::{self, Repeat, LAST_DAY};
use crate::when::{instant, Stamp, Times, When};
use crate::{Error, Result, MAX_EXCEPTIONS, MAX_SERIES_BYTES};

/// What a person sees and edits, apart from the time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub title: String,
    pub location: String,
    pub notes: String,
    /// Whether the time counts as taken.
    pub busy: bool,
    /// Private or confidential: others see at most that the time is taken.
    pub private: bool,
}

impl Default for Details {
    fn default() -> Self {
        Self { title: String::new(), location: String::new(), notes: String::new(), busy: true, private: false }
    }
}

/// An event that happens once or repeats, with everything stored under its
/// UID.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// `VCALENDAR` first, then its zones and events.
    pub(crate) cal: ICalendar,
    pub(crate) uid: String,
}

impl Series {
    /// A new event. The start has to be a day the rule repeats on.
    pub fn new(uid: &str, details: &Details, when: &When, repeat: Option<&Repeat>, now: Timestamp) -> Result<Self> {
        when.check()?;
        let mut root = ICalendarComponent::new(ICalendarComponentType::VCalendar);
        root.add_property(ICalendarProperty::Version, "2.0");
        root.add_property(ICalendarProperty::Prodid, "-//FemtoSuite//tiny-calendar//EN");
        root.component_ids.push(1);
        let mut event = ICalendarComponent::new(ICalendarComponentType::VEvent);
        let uid = clean(uid, false);
        event.add_uid(&uid);
        event.add_property(ICalendarProperty::Created, utc_value(now));
        event.add_sequence(0);
        let mut series = Self { cal: ICalendar { components: vec![root, event] }, uid };
        series.set_when(1, when);
        if let Some(repeat) = repeat {
            series.set_rule(1, repeat)?;
        }
        set_details(&mut series.cal.components[1], details);
        series.touch(1, false, now);
        series.finish()
    }

    /// Reads the source of one series, as [`Series::to_ics`] writes it or
    /// a phone sends it. Several UIDs are an error; see
    /// [`read_file`](crate::read_file) for files.
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > MAX_SERIES_BYTES {
            return Err(Error::TooLarge);
        }
        let mut found = crate::file::split(text)?;
        match (found.len(), found.pop()) {
            (1, Some(one)) => one.series,
            (0, _) => Err(Error::NoEvent),
            _ => Err(Error::SeveralSeries),
        }
    }

    /// The iCalendar source.
    pub fn to_ics(&self) -> String {
        crate::source::write(&self.cal)
    }

    /// Without alarms, for someone else than whoever set them.
    pub fn without_alarms(mut self) -> Self {
        let alarm = |i: &usize| self.cal.components[*i].component_type == ICalendarComponentType::VAlarm;
        let alarms: Vec<usize> = (0..self.cal.components.len()).filter(alarm).collect();
        self.remove(&alarms);
        self
    }

    pub fn uid(&self) -> &str {
        &self.uid
    }

    /// The details of the series; if only single occurrences are known, of
    /// the first of them.
    pub fn details(&self) -> Details {
        self.main().map(|i| details(&self.cal.components[i])).unwrap_or_default()
    }

    /// The details of the series and of every occurrence that differs.
    pub fn all_details(&self) -> Vec<Details> {
        self.events().into_iter().map(|i| details(&self.cal.components[i])).collect()
    }

    /// Whether anything in it is private: the series, or a single changed
    /// occurrence.
    pub fn is_private(&self) -> bool {
        self.events().into_iter().any(|i| details(&self.cal.components[i]).private)
    }

    /// The first occurrence by the event's own start, even if that one was
    /// deleted or moved.
    pub fn when(&self) -> Result<When> {
        let i = self.main().ok_or(Error::NoEvent)?;
        Ok(Times::read(&self.cal, &self.cal.components[i])?.when)
    }

    pub fn repeat(&self) -> Result<Option<Repeat>> {
        let Some(i) = self.master() else { return Ok(None) };
        let start = self.times(i)?.start;
        rule::of(&self.cal.components[i])?.map(|r| Repeat::read(r, &start)).transpose()
    }

    /// Whether single occurrences can be told apart: it has a rule, extra
    /// dates, or is itself a changed occurrence.
    pub fn is_repeating(&self) -> bool {
        self.master().is_none_or(|i| {
            let c = &self.cal.components[i];
            c.has_property(&ICalendarProperty::Rrule) || c.has_property(&ICalendarProperty::Rdate)
        })
    }

    /// `SEQUENCE`: rises when the time changes.
    pub fn sequence(&self) -> i64 {
        self.main().map_or(0, |i| sequence(&self.cal.components[i]))
    }

    /// From when to when the series can have occurrences, to find it in a
    /// database; no end if it goes on for ever. Floating times and whole
    /// days are taken in `reader`'s zone.
    pub fn bounds(&self, reader: &TimeZone) -> Result<Option<(Timestamp, Option<Timestamp>)>> {
        let endless = match self.master() {
            Some(i) => rule::of(&self.cal.components[i])?.is_some_and(|r| r.until.is_none() && r.count.is_none()),
            None => false,
        };
        // An endless series needs only its start; a year covers any change
        // that was moved ahead of it.
        let to = if endless { self.when()?.instants(reader)?.0 + jiff::SignedDuration::from_hours(366 * 24) } else { latest() };
        let all = self.occurrences(Timestamp::MIN, to, reader)?;
        let mut range: Option<(Timestamp, Timestamp)> = None;
        for o in &all {
            let (a, b) = o.when.instants(reader)?;
            range = Some(range.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
        }
        if endless {
            let own = self.when()?.instants(reader)?.0;
            return Ok(Some((range.map_or(own, |(a, _)| a.min(own)), None)));
        }
        Ok(range.map(|(a, b)| (a, Some(b))))
    }

    // ---- Inside ----

    /// Checks everything that is read later, so that a stored series can
    /// always be shown.
    pub(crate) fn finish(mut self) -> Result<Self> {
        self.refresh_zones();
        self.check()?;
        Ok(self)
    }

    pub(crate) fn check(&self) -> Result<()> {
        let events = self.events();
        if events.is_empty() {
            return Err(Error::NoEvent);
        }
        if events.len() > MAX_EXCEPTIONS {
            return Err(Error::TooManyExceptions);
        }
        for i in events {
            self.times(i)?;
        }
        if let Some(i) = self.master() {
            let start = self.times(i)?.start;
            if let Some(r) = rule::of(&self.cal.components[i])? {
                rule::count_out(r, &start, start.local())?;
            }
            let dates = self.dates(i, &ICalendarProperty::Rdate)?.len() + self.dates(i, &ICalendarProperty::Exdate)?.len();
            if dates > MAX_EXCEPTIONS {
                return Err(Error::TooManyExceptions);
            }
        }
        let start = self.series_start()?;
        for i in self.overrides() {
            self.original(i, &start)?;
        }
        Ok(())
    }

    pub(crate) fn events(&self) -> Vec<usize> {
        (0..self.cal.components.len()).filter(|i| self.cal.components[*i].component_type.is_event()).collect()
    }

    pub(crate) fn master(&self) -> Option<usize> {
        self.events().into_iter().find(|i| !is_override(&self.cal.components[*i]))
    }

    pub(crate) fn main(&self) -> Option<usize> {
        self.master().or_else(|| self.events().first().copied())
    }

    pub(crate) fn overrides(&self) -> Vec<usize> {
        self.events().into_iter().filter(|i| is_override(&self.cal.components[*i])).collect()
    }

    pub(crate) fn times(&self, i: usize) -> Result<Times> {
        Times::read(&self.cal, &self.cal.components[i])
    }

    /// The start that gives the series its zone and kind.
    pub(crate) fn series_start(&self) -> Result<Stamp> {
        match self.master() {
            Some(i) => Ok(self.times(i)?.start),
            None => {
                let i = self.main().ok_or(Error::NoEvent)?;
                Stamp::of(&self.cal, &self.cal.components[i], &ICalendarProperty::RecurrenceId)?.ok_or(Error::InvalidDate)
            }
        }
    }

    /// When a changed occurrence would have been, on the series' clock.
    pub(crate) fn original(&self, i: usize, start: &Stamp) -> Result<DateTime> {
        Stamp::of(&self.cal, &self.cal.components[i], &ICalendarProperty::RecurrenceId)?.ok_or(Error::InvalidDate)?.local_in(start)
    }

    /// `RDATE` or `EXDATE` on the series' clock.
    pub(crate) fn dates(&self, i: usize, name: &ICalendarProperty) -> Result<Vec<DateTime>> {
        let c = &self.cal.components[i];
        if !c.has_property(name) {
            return Ok(Vec::new());
        }
        let start = self.times(i)?.start;
        let mut found = Vec::new();
        for entry in c.properties(name) {
            for value in &entry.values {
                let value = match value {
                    ICalendarValue::PartialDateTime(v) => v.as_ref(),
                    ICalendarValue::Period(ICalendarPeriod::Range { start, .. } | ICalendarPeriod::Duration { start, .. }) => start,
                    // `EXDATE:` with nothing after it.
                    ICalendarValue::Text(t) if t.is_empty() => continue,
                    _ => return Err(Error::InvalidDate),
                };
                found.push(Stamp::read(&self.cal, entry, value)?.local_in(&start)?);
            }
        }
        Ok(found)
    }

    /// Whether a changed occurrence stands for all after it.
    pub(crate) fn has_range(&self) -> bool {
        self.overrides().into_iter().any(|i| covers_following(&self.cal.components[i]))
    }

    pub(crate) fn set_when(&mut self, i: usize, when: &When) {
        let c = &mut self.cal.components[i];
        c.entries.retain(|e| e.name != ICalendarProperty::Duration);
        put(c, when.start_stamp().entry(ICalendarProperty::Dtstart));
        put(c, when.end_stamp().entry(ICalendarProperty::Dtend));
    }

    pub(crate) fn set_rule(&mut self, i: usize, repeat: &Repeat) -> Result<()> {
        let start = self.times(i)?.start;
        let rule = repeat.write(&start)?;
        if !rule::starts_on_rule(&rule, &start)? {
            return Err(Error::StartOutsideRule);
        }
        put(&mut self.cal.components[i], ICalendarEntry::new(ICalendarProperty::Rrule).with_value(rule));
        Ok(())
    }

    /// Notes a change, and in `SEQUENCE` one of the time.
    pub(crate) fn touch(&mut self, i: usize, rescheduled: bool, now: Timestamp) {
        let c = &mut self.cal.components[i];
        put(c, ICalendarEntry::new(ICalendarProperty::Dtstamp).with_value(utc_value(now)));
        put(c, ICalendarEntry::new(ICalendarProperty::LastModified).with_value(utc_value(now)));
        if rescheduled {
            let next = sequence(c).saturating_add(1);
            put(c, ICalendarEntry::new(ICalendarProperty::Sequence).with_value(next));
        }
    }

    pub(crate) fn remove(&mut self, events: &[usize]) {
        let ids: Vec<u32> = events.iter().filter_map(|i| u32::try_from(*i).ok()).collect();
        if !ids.is_empty() {
            self.cal.remove_component_ids(&ids);
        }
    }

    /// `VTIMEZONE`s cover the years an event had when it was written. Known
    /// zones are written anew; ones only the file describes stay.
    pub(crate) fn refresh_zones(&mut self) {
        let known: Vec<usize> = (0..self.cal.components.len())
            .filter(|i| {
                let c = &self.cal.components[*i];
                c.component_type == ICalendarComponentType::VTimezone
                    && c.property(&ICalendarProperty::Tzid)
                        .and_then(|e| e.values.first()?.as_text())
                        .is_some_and(|id| TimeZone::get(id).is_ok())
            })
            .collect();
        self.remove(&known);
        self.cal.add_missing_timezones();
    }
}

fn latest() -> Timestamp {
    instant(LAST_DAY, &TimeZone::UTC).unwrap_or(Timestamp::MAX)
}

pub(crate) fn is_override(c: &ICalendarComponent) -> bool {
    c.has_property(&ICalendarProperty::RecurrenceId)
}

pub(crate) fn covers_following(c: &ICalendarComponent) -> bool {
    c.property(&ICalendarProperty::RecurrenceId).is_some_and(|e| e.has_parameter(&ICalendarParameterName::Range))
}

pub(crate) fn is_cancelled(c: &ICalendarComponent) -> bool {
    matches!(c.status(), Some(ICalendarStatus::Cancelled))
}

pub(crate) fn sequence(c: &ICalendarComponent) -> i64 {
    c.property(&ICalendarProperty::Sequence).and_then(|e| e.values.first()?.as_integer()).unwrap_or(0)
}

pub(crate) fn utc_value(at: Timestamp) -> calcard::common::PartialDateTime {
    Stamp::At(TimeZone::UTC.to_datetime(at), Some(crate::Zone::utc())).value()
}

/// Puts a property where the old one was, or at the end.
pub(crate) fn put(c: &mut ICalendarComponent, entry: ICalendarEntry) {
    let at = c.entries.iter().position(|e| e.name == entry.name);
    c.entries.retain(|e| e.name != entry.name);
    c.entries.insert(at.unwrap_or(c.entries.len()), entry);
}

pub(crate) fn details(c: &ICalendarComponent) -> Details {
    let text = |name| c.property(&name).and_then(|e| e.values.first()?.as_text()).unwrap_or_default().to_string();
    Details {
        title: text(ICalendarProperty::Summary),
        location: text(ICalendarProperty::Location),
        notes: text(ICalendarProperty::Description),
        busy: !matches!(c.transparency(), Some(ICalendarTransparency::Transparent)),
        // Anything but PUBLIC counts as private (RFC 5545, 3.8.1.3).
        private: c
            .property(&ICalendarProperty::Class)
            .and_then(|e| e.values.first())
            .is_some_and(|v| !matches!(v, ICalendarValue::Classification(ICalendarClassification::Public))),
    }
}

/// Writes what differs, and drops the copies other programs keep of a text
/// that is no longer true.
pub(crate) fn set_details(c: &mut ICalendarComponent, new: &Details) {
    let old = details(c);
    let mut text = |name: ICalendarProperty, old: &str, new: &str, copies: &[&str]| {
        if old == new {
            return;
        }
        c.entries.retain(|e| !copies.iter().any(|x| e.name.as_str().eq_ignore_ascii_case(x)));
        if new.is_empty() {
            c.entries.retain(|e| e.name != name);
        } else {
            put(c, ICalendarEntry::new(name).with_value(new));
        }
    };
    text(ICalendarProperty::Summary, &old.title, &clean(&new.title, false), &[]);
    text(ICalendarProperty::Location, &old.location, &clean(&new.location, true), &["GEO", "X-APPLE-STRUCTURED-LOCATION"]);
    text(ICalendarProperty::Description, &old.notes, &clean(&new.notes, true), &["X-ALT-DESC", "STYLED-DESCRIPTION"]);
    if old.busy != new.busy {
        let value = if new.busy { ICalendarTransparency::Opaque } else { ICalendarTransparency::Transparent };
        c.entries.retain(|e| !e.name.as_str().eq_ignore_ascii_case("X-MICROSOFT-CDO-BUSYSTATUS"));
        put(c, ICalendarEntry::new(ICalendarProperty::Transp).with_value(value));
    }
    if old.private != new.private {
        let value = if new.private { ICalendarClassification::Private } else { ICalendarClassification::Public };
        put(c, ICalendarEntry::new(ICalendarProperty::Class).with_value(value));
    }
}

/// Text for a property: no control characters, line breaks as `\n`.
fn clean(text: &str, lines: bool) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .filter_map(|c| match c {
            '\n' if lines => Some('\n'),
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}
