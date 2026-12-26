//! When an event takes place, and how that is written in iCalendar.

use calcard::common::PartialDateTime;
use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarEntry, ICalendarParameter, ICalendarProperty, ICalendarValue, ICalendarValueType,
};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp};

use crate::zone::Zone;
use crate::{Error, Result};

/// A point in time as the event states it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moment {
    /// No zone: this time on the clock wherever the reader is.
    Floating(DateTime),
    Zoned {
        at: Timestamp,
        zone: Zone,
    },
}

impl Moment {
    /// The time on the clock in a zone. In the hour the clock skips it is
    /// moved forward by the gap; in the doubled hour it is the first one.
    pub fn new(local: DateTime, zone: Option<Zone>) -> Result<Self> {
        match zone {
            None => Ok(Self::Floating(local)),
            Some(zone) => {
                let at = instant(local, zone.tz())?;
                Ok(Self::Zoned { at, zone })
            }
        }
    }

    /// The time on the clock where the event takes place.
    pub fn local(&self) -> DateTime {
        match self {
            Self::Floating(local) => *local,
            Self::Zoned { at, zone } => zone.tz().to_datetime(*at),
        }
    }

    /// The instant, for a reader in `reader`'s zone.
    pub fn instant(&self, reader: &TimeZone) -> Result<Timestamp> {
        match self {
            Self::Floating(local) => instant(*local, reader),
            Self::Zoned { at, .. } => Ok(*at),
        }
    }

    pub fn zone(&self) -> Option<&Zone> {
        match self {
            Self::Floating(_) => None,
            Self::Zoned { zone, .. } => Some(zone),
        }
    }

    fn stamp(&self) -> Stamp {
        match self {
            Self::Floating(local) => Stamp::At(*local, None),
            Self::Zoned { at, zone } => {
                let local = self.local();
                if instant(local, zone.tz()) == Ok(*at) {
                    Stamp::At(local, Some(zone.clone()))
                } else {
                    // The second of a doubled hour has no other notation.
                    Stamp::At(TimeZone::UTC.to_datetime(*at), Some(Zone::utc()))
                }
            }
        }
    }
}

/// From when to when. The end is exclusive: an all-day event on the 1st
/// ends on the 2nd.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    AllDay { start: Date, end: Date },
    Timed { start: Moment, end: Moment },
}

impl When {
    pub fn all_day(&self) -> bool {
        matches!(self, Self::AllDay { .. })
    }

    /// Start and end as instants; whole days are the reader's.
    pub fn instants(&self, reader: &TimeZone) -> Result<(Timestamp, Timestamp)> {
        match self {
            Self::AllDay { start, end } => {
                Ok((instant(start.to_datetime(Time::midnight()), reader)?, instant(end.to_datetime(Time::midnight()), reader)?))
            }
            Self::Timed { start, end } => Ok((start.instant(reader)?, end.instant(reader)?)),
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        let years = 1..=9998;
        let (ok, start, end) = match self {
            Self::AllDay { start, end } => (end > start, start.year(), end.year()),
            Self::Timed { start: Moment::Floating(a), end: Moment::Floating(b) } => (b >= a, a.year(), b.year()),
            Self::Timed { start: Moment::Zoned { at: a, .. }, end: Moment::Zoned { at: b, .. } } => {
                (b >= a, TimeZone::UTC.to_datetime(*a).year(), TimeZone::UTC.to_datetime(*b).year())
            }
            // One end with a zone, one without: the length is unknown.
            Self::Timed { .. } => return Err(Error::InvalidDate),
        };
        if !years.contains(&start) || !years.contains(&end) {
            return Err(Error::InvalidDate);
        }
        ok.then_some(()).ok_or(Error::EndBeforeStart)
    }

    pub(crate) fn start_stamp(&self) -> Stamp {
        match self {
            Self::AllDay { start, .. } => Stamp::Date(*start),
            Self::Timed { start, .. } => start.stamp(),
        }
    }

    pub(crate) fn end_stamp(&self) -> Stamp {
        match self {
            Self::AllDay { end, .. } => Stamp::Date(*end),
            Self::Timed { end, .. } => end.stamp(),
        }
    }

    pub(crate) fn length(&self) -> Length {
        match self {
            Self::AllDay { start, end } => Length::Days(days_between(*start, *end)),
            Self::Timed { start, end } => {
                // Both or neither have a zone, see `check`.
                let utc = TimeZone::UTC;
                match (start.instant(&utc), end.instant(&utc)) {
                    (Ok(a), Ok(b)) => Length::Exact(b.duration_since(a)),
                    _ => Length::Exact(SignedDuration::ZERO),
                }
            }
        }
    }
}

/// The instant of a time on the clock, as RFC 5545 (3.3.5) reads it: a
/// skipped time by the offset before the gap, a doubled one the first time.
pub(crate) fn instant(local: DateTime, tz: &TimeZone) -> Result<Timestamp> {
    tz.to_ambiguous_timestamp(local).compatible().map_err(|_| Error::InvalidDate)
}

pub(crate) fn days_between(a: Date, b: Date) -> i64 {
    a.until(b).map_or(0, |s| i64::from(s.get_days()))
}

/// How long an event is, to give each occurrence the same length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Length {
    Days(i64),
    /// From `DTEND`: the same number of seconds each time.
    Exact(SignedDuration),
    /// From `DURATION`: days are days on the calendar, then seconds.
    Nominal {
        days: i64,
        rest: SignedDuration,
    },
}

/// A date value as it stands in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stamp {
    Date(Date),
    At(DateTime, Option<Zone>),
}

impl Stamp {
    pub fn read(cal: &ICalendar, entry: &ICalendarEntry, value: &PartialDateTime) -> Result<Self> {
        let part = |v: Option<u8>| i8::try_from(v.unwrap_or(0)).map_err(|_| Error::InvalidDate);
        let year = value.year.and_then(|y| i16::try_from(y).ok()).filter(|y| (1..=9998).contains(y)).ok_or(Error::InvalidDate)?;
        let date = Date::new(year, part(value.month)?, part(value.day)?).map_err(|_| Error::InvalidDate)?;
        if value.hour.is_none() {
            return Ok(Self::Date(date));
        }
        // 60 is a leap second, which no clock here knows.
        let time = Time::new(part(value.hour)?, part(value.minute)?, part(value.second)?.min(59), 0).map_err(|_| Error::InvalidDate)?;
        let zone = if value.tz_hour.is_some() {
            Some(Zone::utc())
        } else {
            match entry.tz_id() {
                Some(id) => Some(Zone::resolve(cal, id).ok_or_else(|| Error::UnknownZone(id.chars().take(100).collect()))?),
                None => None,
            }
        };
        Ok(Self::At(date.to_datetime(time), zone))
    }

    /// The date of the first value of a property.
    pub fn of(cal: &ICalendar, c: &ICalendarComponent, name: &ICalendarProperty) -> Result<Option<Self>> {
        let Some(entry) = c.property(name) else { return Ok(None) };
        match entry.values.first() {
            Some(ICalendarValue::PartialDateTime(v)) => Self::read(cal, entry, v).map(Some),
            _ => Err(Error::InvalidDate),
        }
    }

    pub fn zone(&self) -> Option<&Zone> {
        match self {
            Self::Date(_) => None,
            Self::At(_, zone) => zone.as_ref(),
        }
    }

    pub fn is_date(&self) -> bool {
        matches!(self, Self::Date(_))
    }

    /// The time on the clock; midnight for a date.
    pub fn local(&self) -> DateTime {
        match self {
            Self::Date(d) => d.to_datetime(Time::midnight()),
            Self::At(local, _) => *local,
        }
    }

    /// The same kind of value (date, zone) at another time.
    pub fn at(&self, local: DateTime) -> Self {
        match self {
            Self::Date(_) => Self::Date(local.date()),
            Self::At(_, zone) => Self::At(local, zone.clone()),
        }
    }

    /// This value on the clock of the series that starts at `start`. A
    /// bare date in a series with times means that day's occurrence.
    pub fn local_in(&self, start: &Stamp) -> Result<DateTime> {
        Ok(match (self, start) {
            (Self::Date(d), Self::At(first, _)) => d.to_datetime(first.time()),
            (Self::At(local, _), Self::Date(_)) => local.date().to_datetime(Time::midnight()),
            (Self::At(local, Some(own)), Self::At(_, Some(series))) if own != series => series.tz().to_datetime(instant(*local, own.tz())?),
            _ => self.local(),
        })
    }

    pub fn when(&self, length: Length) -> Result<When> {
        let overflow = |_| Error::InvalidDate;
        match self {
            Self::Date(start) => {
                let days = match length {
                    Length::Days(d) | Length::Nominal { days: d, .. } => d,
                    Length::Exact(d) => d.as_hours() / 24,
                };
                let span = Span::new().try_days(days.max(1)).map_err(overflow)?;
                Ok(When::AllDay { start: *start, end: start.checked_add(span).map_err(overflow)? })
            }
            Self::At(local, zone) => {
                let start = Moment::new(*local, zone.clone())?;
                let (days, rest) = match length {
                    Length::Days(d) => (d, SignedDuration::ZERO),
                    Length::Exact(d) => (0, d),
                    Length::Nominal { days, rest } => (days, rest),
                };
                let span = Span::new().try_days(days).map_err(overflow)?;
                let end = match &start {
                    Moment::Floating(at) => Moment::Floating(at.checked_add(span).and_then(|t| t.checked_add(rest)).map_err(overflow)?),
                    // Whole days go by the calendar, the rest by the clock.
                    Moment::Zoned { at, zone } => {
                        let day = if days == 0 { *at } else { instant(start.local().checked_add(span).map_err(overflow)?, zone.tz())? };
                        Moment::Zoned { at: day.checked_add(rest).map_err(overflow)?, zone: zone.clone() }
                    }
                };
                Ok(When::Timed { start, end })
            }
        }
    }

    pub fn value(&self) -> PartialDateTime {
        let local = self.local();
        // Years are 1 to 9998 and the rest smaller still.
        let part = |v: i8| Some(u8::try_from(v).unwrap_or(0));
        let mut value = PartialDateTime {
            year: Some(u16::try_from(local.year()).unwrap_or(0)),
            month: part(local.month()),
            day: part(local.day()),
            ..Default::default()
        };
        if !self.is_date() {
            (value.hour, value.minute, value.second) = (part(local.hour()), part(local.minute()), part(local.second()));
        }
        if self.zone().is_some_and(Zone::is_utc) {
            (value.tz_hour, value.tz_minute) = (Some(0), Some(0));
        }
        value
    }

    pub fn entry(&self, name: ICalendarProperty) -> ICalendarEntry {
        let entry = ICalendarEntry::new(name).with_value(self.value());
        match self {
            Self::Date(_) => entry.with_param(ICalendarParameter::value(ICalendarValueType::Date)),
            Self::At(_, Some(zone)) if !zone.is_utc() => entry.with_param(ICalendarParameter::tzid(zone.id().to_string())),
            Self::At(..) => entry,
        }
    }
}

/// Start, length and times of a `VEVENT`.
pub(crate) struct Times {
    pub start: Stamp,
    pub length: Length,
    pub when: When,
}

impl Times {
    pub fn read(cal: &ICalendar, c: &ICalendarComponent) -> Result<Self> {
        let start = Stamp::of(cal, c, &ICalendarProperty::Dtstart)?.ok_or(Error::InvalidDate)?;
        if let Some(end) = Stamp::of(cal, c, &ICalendarProperty::Dtend)? {
            let when = match (&start, &end) {
                (Stamp::Date(a), Stamp::Date(b)) => {
                    // Some programs write the same day twice for one day.
                    let next = a.tomorrow().map_err(|_| Error::InvalidDate)?;
                    When::AllDay { start: *a, end: (*b).max(next) }
                }
                (Stamp::At(a, za), Stamp::At(b, zb)) if za.is_some() == zb.is_some() => {
                    When::Timed { start: Moment::new(*a, za.clone())?, end: Moment::new(*b, zb.clone())? }
                }
                _ => return Err(Error::InvalidDate),
            };
            when.check()?;
            return Ok(Self { start, length: when.length(), when });
        }
        let length = match c.property(&ICalendarProperty::Duration).and_then(|e| e.values.first()) {
            Some(ICalendarValue::Duration(d)) if d.neg && !d.is_empty() => return Err(Error::EndBeforeStart),
            Some(ICalendarValue::Duration(d)) => Length::Nominal {
                days: i64::from(d.weeks) * 7 + i64::from(d.days),
                rest: SignedDuration::from_secs(i64::from(d.hours) * 3600 + i64::from(d.minutes) * 60 + i64::from(d.seconds)),
            },
            Some(_) => return Err(Error::InvalidDate),
            None if start.is_date() => Length::Days(1),
            None => Length::Exact(SignedDuration::ZERO),
        };
        let when = start.when(length)?;
        when.check()?;
        Ok(Self { start, length, when })
    }
}
