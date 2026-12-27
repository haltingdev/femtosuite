//! Many series as one calendar for other programs to subscribe to.

use std::collections::HashMap;

use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarEntry, ICalendarParameterName, ICalendarParameterValue,
    ICalendarProperty, ICalendarValue,
};
use jiff::tz::TimeZone;

use crate::file::copy;
use crate::series::Series;
use crate::zone;

/// Before the name and the events. Apple and others go by the first of the
/// two intervals, Outlook by the second.
const HEAD: &str = "BEGIN:VCALENDAR\r\n\
    VERSION:2.0\r\n\
    PRODID:-//FemtoSuite//tiny-calendar//EN\r\n\
    METHOD:PUBLISH\r\n\
    REFRESH-INTERVAL;VALUE=DURATION:PT1H\r\n\
    X-PUBLISHED-TTL:PT1H\r\n\
    END:VCALENDAR\r\n";

/// The iCalendar source of a whole calendar. The alarms in the events stay
/// out: they are those of whoever entered the event.
pub fn write_feed(name: &str, all: &[Series]) -> String {
    let mut cal = ICalendar::parse(HEAD).unwrap_or_default();
    if cal.components.is_empty() {
        cal.components.push(ICalendarComponent::new(ICalendarComponentType::VCalendar));
    }
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    cal.components[0].add_property(ICalendarProperty::Other("X-WR-CALNAME".into()), name);
    let mut zones = Zones::default();
    for series in all {
        let names = zones.take(series, &mut cal);
        for i in series.events() {
            let mut event = ICalendar { components: vec![ICalendarComponent::new(ICalendarComponentType::VCalendar)] };
            let at = copy(&series.cal, i, &mut event, 0);
            let alarm = |i: &u32| event.components.get(*i as usize).is_some_and(|c| c.component_type == ICalendarComponentType::VAlarm);
            let kept: Vec<u32> = event.components[at].component_ids.iter().filter(|i| !alarm(i)).copied().collect();
            event.components[at].component_ids = kept;
            for entry in event.components.iter_mut().flat_map(|c| &mut c.entries) {
                rename(entry, &names);
            }
            copy(&event, at, &mut cal, 0);
        }
    }
    cal.add_missing_timezones();
    crate::source::write(&cal)
}

/// The zones only the files describe, by name. Two files can mean
/// different ones by the same name.
#[derive(Default)]
struct Zones(HashMap<String, Vec<(String, String)>>);

impl Zones {
    /// Puts the zones of a series into the calendar, unless they are there.
    /// The answer has the names that had to change.
    fn take(&mut self, series: &Series, cal: &mut ICalendar) -> HashMap<String, String> {
        let mut names = HashMap::new();
        for (i, c) in series.cal.components.iter().enumerate().filter(|(_, c)| c.component_type == ICalendarComponentType::VTimezone) {
            let Some(id) = c.property(&ICalendarProperty::Tzid).and_then(|e| e.values.first()?.as_text()) else { continue };
            // These are written once for all, for the years of all events.
            if TimeZone::get(id).is_ok() {
                continue;
            }
            let mut alone = ICalendar { components: vec![ICalendarComponent::new(ICalendarComponentType::VCalendar)] };
            copy(&series.cal, i, &mut alone, 0);
            let text = crate::source::write(&alone);
            let there = self.0.entry(id.to_string()).or_default();
            // A common name means the same zone in every file.
            let same = there.iter().find(|(t, _)| *t == text).or_else(|| there.first().filter(|_| zone::is_common(id)));
            let name = match same {
                Some((_, name)) => name.clone(),
                None => {
                    let name = if there.is_empty() { id.to_string() } else { format!("{id} ({})", there.len() + 1) };
                    there.push((text, name.clone()));
                    let at = copy(&series.cal, i, cal, 0);
                    crate::series::put(
                        &mut cal.components[at],
                        ICalendarEntry::new(ICalendarProperty::Tzid).with_value(ICalendarValue::Text(name.clone())),
                    );
                    name
                }
            };
            if name != id {
                names.insert(id.to_string(), name);
            }
        }
        names
    }
}

fn rename(entry: &mut ICalendarEntry, names: &HashMap<String, String>) {
    for param in entry.params.iter_mut().filter(|p| p.name == ICalendarParameterName::Tzid) {
        if let Some(new) = param.value.as_text().and_then(|id| names.get(id)) {
            param.value = ICalendarParameterValue::Text(new.clone());
        }
    }
}
