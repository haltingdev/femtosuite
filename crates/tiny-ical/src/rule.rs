//! Repeat rules: what a form can show and change, and counting them out.

use calcard::common::timezone::Tz;
use calcard::common::CalendarScale;
use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarDay, ICalendarFrequency, ICalendarProperty, ICalendarRecurrenceRule,
    ICalendarValue, ICalendarWeekday,
};
use jiff::civil::{Date, DateTime, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

use crate::when::{days_between, instant, Stamp};
use crate::zone::Zone;
use crate::{Error, Result};

/// Repeating events are counted out from their start to the end of the
/// window. These years keep that bounded.
const FIRST_YEAR: i16 = 1900;
pub(crate) const LAST_DAY: DateTime = DateTime::constant(2200, 1, 1, 0, 0, 0, 0);

/// How an event repeats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repeat {
    Rule(RepeatRule),
    /// A rule beyond what [`RepeatRule`] holds, as the text after `RRULE:`.
    /// To be shown as it is and handed back unchanged.
    Custom(String),
}

/// A rule simple enough for a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatRule {
    pub frequency: Frequency,
    /// Every how many days, weeks, … (from 1).
    pub interval: u16,
    /// Weekly: the days, none = the day of the start. Monthly: at most one,
    /// such as the first Monday; none = the date of the start.
    pub days: Vec<Day>,
    pub ends: Ends,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub weekday: Weekday,
    /// Monthly only: 1 to 5, or -1 for the last.
    pub nth: Option<i16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ends {
    Never,
    /// The last day it may take place on.
    On(Date),
    /// After so many occurrences, deleted ones included.
    After(u32),
}

impl RepeatRule {
    pub fn new(frequency: Frequency) -> Self {
        Self { frequency, interval: 1, days: Vec::new(), ends: Ends::Never }
    }
}

/// Refuses what would repeat within a day: such a rule could mean millions
/// of occurrences.
pub(crate) fn check(rule: &ICalendarRecurrenceRule) -> Result<()> {
    let within_a_day = matches!(rule.freq, ICalendarFrequency::Hourly | ICalendarFrequency::Minutely | ICalendarFrequency::Secondly)
        || rule.byhour.len() > 1
        || rule.byminute.len() > 1
        || rule.bysecond.len() > 1;
    let other_calendar = rule.rscale.as_ref().is_some_and(|s| *s != CalendarScale::Gregorian) || rule.skip.is_some();
    if within_a_day || other_calendar {
        return Err(Error::UnsupportedRule);
    }
    if rule.interval == Some(0) || rule.count == Some(0) {
        return Err(Error::InvalidRule);
    }
    Ok(())
}

pub(crate) fn of(c: &ICalendarComponent) -> Result<Option<&ICalendarRecurrenceRule>> {
    let mut rules = c.properties(&ICalendarProperty::Rrule);
    let Some(entry) = rules.next() else { return Ok(None) };
    if rules.next().is_some() || c.has_property(&ICalendarProperty::Exrule) {
        return Err(Error::UnsupportedRule);
    }
    match entry.values.first() {
        Some(ICalendarValue::RecurrenceRule(rule)) => Ok(Some(rule)),
        _ => Err(Error::InvalidRule),
    }
}

/// The last day a rule allows an occurrence on.
pub(crate) fn until_day(rule: &ICalendarRecurrenceRule, start: &Stamp) -> Result<Option<Date>> {
    let Some(until) = &rule.until else { return Ok(None) };
    let entry = calcard::icalendar::ICalendarEntry::new(ICalendarProperty::Rrule);
    let stamp = Stamp::read(&ICalendar::default(), &entry, until)?;
    let day = match (&stamp, start) {
        (Stamp::Date(d), _) => return Ok(Some(*d)),
        (_, Stamp::Date(_)) => return Ok(Some(stamp.local().date())),
        _ => stamp.local_in(start)?,
    };
    // An end earlier in the day than the event leaves that day out.
    let last = if day.time() < start.local().time() { day.date().yesterday().map_err(|_| Error::InvalidRule)? } else { day.date() };
    Ok(Some(last))
}

/// `UNTIL` for a last day: a date for all-day events, UTC where there is a
/// zone, else local time (RFC 5545, 3.3.10).
pub(crate) fn set_until_day(rule: &mut ICalendarRecurrenceRule, last: Date, start: &Stamp) -> Result<()> {
    let evening = last.to_datetime(Time::constant(23, 59, 59, 0));
    let stamp = match start {
        Stamp::Date(_) => Stamp::Date(last),
        Stamp::At(_, None) => Stamp::At(evening, None),
        Stamp::At(_, Some(zone)) => Stamp::At(TimeZone::UTC.to_datetime(instant(evening, zone.tz())?), Some(Zone::utc())),
    };
    rule.until = Some(stamp.value());
    rule.count = None;
    Ok(())
}

/// Counts the rule out in local time, from the start up to and including
/// `to`, without regard to exceptions.
pub(crate) fn count_out(rule: &ICalendarRecurrenceRule, start: &Stamp, to: DateTime) -> Result<Vec<DateTime>> {
    check(rule)?;
    let first = start.local();
    if first.year() < FIRST_YEAR || first >= LAST_DAY {
        return Err(Error::UnsupportedRule);
    }
    let mut last = to.min(LAST_DAY);
    if let Some(day) = until_day(rule, start)? {
        last = last.min(day.to_datetime(Time::constant(23, 59, 59, 0)));
    }
    if last < first {
        return Ok(Vec::new());
    }

    // calcard gets a series without a zone and without exceptions.
    let mut plain = rule.clone();
    plain.until = Some(Stamp::At(last, None).value());
    let mut event = ICalendarComponent::new(ICalendarComponentType::VEvent);
    event.add_property(ICalendarProperty::Dtstart, Stamp::At(first, None).value());
    event.add_property(ICalendarProperty::Rrule, plain);
    let cal = ICalendar { components: vec![event] };

    // At most one a day, see `check`.
    let most = usize::try_from(days_between(first.date(), last.date())).unwrap_or(0) + 2;
    let expanded = cal.expand_dates(Tz::Floating, most);
    if !expanded.errors.is_empty() {
        return Err(Error::InvalidRule);
    }
    expanded
        .events
        .iter()
        .map(|e| Timestamp::from_second(e.start.naive_local().and_utc().timestamp()).map(|t| TimeZone::UTC.to_datetime(t)))
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| Error::InvalidRule)
}

/// Whether the start is itself a day the rule repeats on.
pub(crate) fn starts_on_rule(rule: &ICalendarRecurrenceRule, start: &Stamp) -> Result<bool> {
    Ok(count_out(rule, start, start.local())?.first() == Some(&start.local()))
}

impl Repeat {
    pub(crate) fn read(rule: &ICalendarRecurrenceRule, start: &Stamp) -> Result<Self> {
        Ok(simple(rule, start)?.map_or_else(|| Self::Custom(rule.to_string()), Self::Rule))
    }

    pub(crate) fn write(&self, start: &Stamp) -> Result<ICalendarRecurrenceRule> {
        let rule = match self {
            Self::Custom(text) => parse(text)?,
            Self::Rule(r) => {
                let monthly = r.frequency == Frequency::Monthly;
                let fits = match r.frequency {
                    Frequency::Weekly => r.days.iter().all(|d| d.nth.is_none()),
                    Frequency::Monthly => r.days.len() <= 1 && r.days.iter().all(|d| matches!(d.nth, Some(-1 | 1..=5))),
                    Frequency::Daily | Frequency::Yearly => r.days.is_empty(),
                };
                if !fits {
                    return Err(Error::InvalidRule);
                }
                let mut rule = ICalendarRecurrenceRule {
                    freq: match r.frequency {
                        Frequency::Daily => ICalendarFrequency::Daily,
                        Frequency::Weekly => ICalendarFrequency::Weekly,
                        Frequency::Monthly => ICalendarFrequency::Monthly,
                        Frequency::Yearly => ICalendarFrequency::Yearly,
                    },
                    interval: (r.interval != 1).then_some(r.interval),
                    byday: r.days.iter().map(|d| ICalendarDay { ordwk: d.nth.filter(|_| monthly), weekday: to_ical(d.weekday) }).collect(),
                    ..Default::default()
                };
                match r.ends {
                    Ends::Never => {}
                    Ends::On(day) => set_until_day(&mut rule, day, start)?,
                    Ends::After(n) => rule.count = Some(n),
                }
                rule
            }
        };
        check(&rule)?;
        Ok(rule)
    }
}

/// The rule as a form shows it, if it fits.
fn simple(rule: &ICalendarRecurrenceRule, start: &Stamp) -> Result<Option<RepeatRule>> {
    let first = start.local();
    let frequency = match rule.freq {
        ICalendarFrequency::Daily => Frequency::Daily,
        ICalendarFrequency::Weekly => Frequency::Weekly,
        ICalendarFrequency::Monthly => Frequency::Monthly,
        ICalendarFrequency::Yearly => Frequency::Yearly,
        _ => return Ok(None),
    };
    // Apple and Google spell out what the start says anyway.
    let own_day = rule.bymonthday.is_empty() || (rule.bymonthday == [first.day()] && frequency != Frequency::Weekly);
    let own_month = rule.bymonth.is_empty()
        || (frequency == Frequency::Yearly
            && rule.bymonth.len() == 1
            && !rule.bymonth[0].is_leap()
            && i8::try_from(rule.bymonth[0].month()) == Ok(first.month()));
    let days: Vec<Day> = rule.byday.iter().map(|d| Day { weekday: from_ical(d.weekday), nth: d.ordwk }).collect();
    let days_fit = match frequency {
        Frequency::Weekly => days.iter().all(|d| d.nth.is_none()),
        Frequency::Monthly => days.is_empty() || (days.len() == 1 && matches!(days[0].nth, Some(-1 | 1..=5)) && rule.bymonthday.is_empty()),
        Frequency::Daily | Frequency::Yearly => days.is_empty(),
    };
    // Where a week begins matters only for every other week.
    let week_fits = rule.wkst.is_none_or(|w| w == ICalendarWeekday::Monday) || rule.interval.unwrap_or(1) == 1;
    let nothing_else = rule.byhour.is_empty()
        && rule.byminute.is_empty()
        && rule.bysecond.is_empty()
        && rule.byyearday.is_empty()
        && rule.byweekno.is_empty()
        && rule.bysetpos.is_empty();
    if !(own_day && own_month && days_fit && week_fits && nothing_else) {
        return Ok(None);
    }
    let ends = match (until_day(rule, start)?, rule.count) {
        (Some(day), _) => Ends::On(day),
        (None, Some(n)) => Ends::After(n),
        (None, None) => Ends::Never,
    };
    Ok(Some(RepeatRule { frequency, interval: rule.interval.unwrap_or(1), days, ends }))
}

fn parse(text: &str) -> Result<ICalendarRecurrenceRule> {
    // A line break would start another property.
    if text.chars().any(char::is_control) {
        return Err(Error::InvalidRule);
    }
    let cal = ICalendar::parse(format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nRRULE:{text}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"))
        .map_err(|_| Error::InvalidRule)?;
    let event = cal.components.iter().find(|c| c.component_type.is_event()).ok_or(Error::InvalidRule)?;
    of(event)?.cloned().ok_or(Error::InvalidRule)
}

/// How far to look for an occurrence that must exist by `local`.
pub(crate) fn day_after(local: DateTime) -> DateTime {
    local.saturating_add(Span::new().days(1))
}

fn to_ical(day: Weekday) -> ICalendarWeekday {
    match day {
        Weekday::Monday => ICalendarWeekday::Monday,
        Weekday::Tuesday => ICalendarWeekday::Tuesday,
        Weekday::Wednesday => ICalendarWeekday::Wednesday,
        Weekday::Thursday => ICalendarWeekday::Thursday,
        Weekday::Friday => ICalendarWeekday::Friday,
        Weekday::Saturday => ICalendarWeekday::Saturday,
        Weekday::Sunday => ICalendarWeekday::Sunday,
    }
}

fn from_ical(day: ICalendarWeekday) -> Weekday {
    match day {
        ICalendarWeekday::Monday => Weekday::Monday,
        ICalendarWeekday::Tuesday => Weekday::Tuesday,
        ICalendarWeekday::Wednesday => Weekday::Wednesday,
        ICalendarWeekday::Thursday => Weekday::Thursday,
        ICalendarWeekday::Friday => Weekday::Friday,
        ICalendarWeekday::Saturday => Weekday::Saturday,
        ICalendarWeekday::Sunday => Weekday::Sunday,
    }
}
