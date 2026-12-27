//! Time zones as iCalendar files name them.

use calcard::common::timezone::Tz;
use calcard::common::PartialDateTime;
use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarFrequency, ICalendarProperty, ICalendarValue, ICalendarWeekday,
};
use jiff::tz::{Offset, TimeZone};

/// A zone under the name the file uses for it, which can differ from the
/// IANA name (`W. Europe Standard Time`).
#[derive(Debug, Clone)]
pub struct Zone {
    id: String,
    tz: TimeZone,
}

impl PartialEq for Zone {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Zone {}

impl Zone {
    /// A zone by its IANA name.
    pub fn iana(name: &str) -> Option<Self> {
        if matches!(name, "UTC" | "Etc/UTC") {
            return Some(Self::utc());
        }
        let tz = TimeZone::get(name).ok()?;
        // The lookup ignores case; keep the proper spelling.
        Some(Self { id: tz.iana_name().unwrap_or(name).to_string(), tz })
    }

    pub fn utc() -> Self {
        Self { id: "UTC".to_string(), tz: TimeZone::UTC }
    }

    pub fn is_utc(&self) -> bool {
        self.id == "UTC"
    }

    /// The name as in the file.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn tz(&self) -> &TimeZone {
        &self.tz
    }

    /// The zone a `TZID` means: an IANA name, a known other name (Windows,
    /// Outlook), or what the file's own `VTIMEZONE` describes.
    pub(crate) fn resolve(cal: &ICalendar, id: &str) -> Option<Self> {
        let tz = TimeZone::get(id).ok().or_else(|| known(cal, id)).or_else(|| described(cal, id))?;
        Some(Self { id: id.to_string(), tz })
    }
}

fn known(cal: &ICalendar, id: &str) -> Option<TimeZone> {
    match cal.build_tz_resolver().resolve(id)? {
        Tz::Floating => None,
        Tz::Fixed(offset) => Some(Offset::from_seconds(offset.local_minus_utc()).ok()?.to_time_zone()),
        tz => TimeZone::get(&tz.name()?).ok(),
    }
}

/// Whether a name means a zone without a description, as Windows names do.
pub(crate) fn is_common(id: &str) -> bool {
    known(&ICalendar::default(), id).is_some()
}

/// Builds the zone from its `VTIMEZONE`, as Outlook writes one for its
/// "Customized Time Zone". Takes the latest standard and daylight rule;
/// older ones, for dates long past, are ignored.
fn described(cal: &ICalendar, id: &str) -> Option<TimeZone> {
    let zone = cal.timezones().find(|c| c.property(&ICalendarProperty::Tzid).and_then(|e| e.values.first()?.as_text()) == Some(id))?;
    let latest = |kind: ICalendarComponentType| {
        zone.component_ids
            .iter()
            .filter_map(|i| cal.components.get(*i as usize))
            .filter(|c| c.component_type == kind)
            .filter_map(Turn::read)
            .max_by_key(|t| t.since)
    };
    let standard = latest(ICalendarComponentType::Standard)?;
    let Some(daylight) = latest(ICalendarComponentType::Daylight) else {
        return Some(Offset::from_seconds(standard.offset).ok()?.to_time_zone());
    };
    // POSIX counts offsets the other way round.
    let offset = |t: &Turn| {
        let (sign, s) = if t.offset > 0 { ("-", t.offset) } else { ("", -t.offset) };
        format!("{sign}{}:{:02}", s / 3600, s % 3600 / 60)
    };
    let posix = format!("<STD>{}<DST>{},{},{}", offset(&standard), offset(&daylight), daylight.posix_rule()?, standard.posix_rule()?);
    TimeZone::posix(&posix).ok()
}

/// One `STANDARD` or `DAYLIGHT` part: when the clock turns, and to what.
struct Turn {
    since: (u16, u8, u8),
    /// Local time of the turn, by the clock before it.
    hour: u8,
    minute: u8,
    /// Seconds east of UTC from then on.
    offset: i32,
    /// Month, week (1 to 4, 5 = last) and weekday (0 = Sunday).
    yearly: Option<(u8, i16, u8)>,
}

impl Turn {
    fn read(c: &ICalendarComponent) -> Option<Self> {
        let date = |name| match c.property(&name)?.values.first()? {
            ICalendarValue::PartialDateTime(d) => Some(d.as_ref()),
            _ => None,
        };
        let start: &PartialDateTime = date(ICalendarProperty::Dtstart)?;
        let to = date(ICalendarProperty::Tzoffsetto)?;
        let seconds = i32::from(to.tz_hour?) * 3600 + i32::from(to.tz_minute.unwrap_or(0)) * 60;
        let yearly = match c.property(&ICalendarProperty::Rrule).and_then(|e| e.values.first()) {
            Some(ICalendarValue::RecurrenceRule(r)) if r.freq == ICalendarFrequency::Yearly => {
                let week = match r.byday.first().and_then(|d| d.ordwk) {
                    Some(-1) => Some(5),
                    Some(n @ 1..=4) => Some(n),
                    _ => None,
                };
                r.bymonth.first().zip(week).zip(r.byday.first()).map(|((m, w), d)| (m.month(), w, sunday_first(d.weekday)))
            }
            _ => None,
        };
        Some(Self {
            since: (start.year?, start.month?, start.day?),
            hour: start.hour.unwrap_or(0),
            minute: start.minute.unwrap_or(0),
            offset: if to.tz_minus { -seconds } else { seconds },
            yearly,
        })
    }

    fn posix_rule(&self) -> Option<String> {
        let (month, week, day) = self.yearly?;
        Some(format!("M{month}.{week}.{day}/{}:{:02}", self.hour, self.minute))
    }
}

fn sunday_first(day: ICalendarWeekday) -> u8 {
    match day {
        ICalendarWeekday::Sunday => 0,
        ICalendarWeekday::Monday => 1,
        ICalendarWeekday::Tuesday => 2,
        ICalendarWeekday::Wednesday => 3,
        ICalendarWeekday::Thursday => 4,
        ICalendarWeekday::Friday => 5,
        ICalendarWeekday::Saturday => 6,
    }
}
