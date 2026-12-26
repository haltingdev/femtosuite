//! Files with any number of events: an export, or an attachment.

use std::collections::HashMap;

use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarParameter, ICalendarParameterName, ICalendarProperty, ICalendarValue,
    ICalendarValueType,
};
use calcard::{Entry, Parser};
use sha2::{Digest, Sha256};

use crate::series::{details, sequence, Series};
use crate::source::keep;
use crate::{Error, Result, MAX_FILE_BYTES, MAX_FILE_SERIES};

/// What was in a file.
#[derive(Debug, Clone, Default)]
pub struct ReadFile {
    pub series: Vec<Series>,
    /// Events that can't be read, to be shown to the person.
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub title: String,
    pub error: Error,
}

/// Reads an `.ics` file. One broken event doesn't stop the others. Tasks
/// and journal entries are ignored. An event without a UID gets one made
/// from its content, so that the same file read twice gives the same.
pub fn read_file(text: &str) -> Result<ReadFile> {
    if text.len() > MAX_FILE_BYTES {
        return Err(Error::TooLarge);
    }
    let mut file = ReadFile::default();
    for one in split(text)? {
        match one.series {
            Ok(_) if file.series.len() >= MAX_FILE_SERIES => file.skipped.push(Skipped { title: one.title, error: Error::TooLarge }),
            Ok(series) => file.series.push(series),
            Err(error) => file.skipped.push(Skipped { title: one.title, error }),
        }
    }
    if file.series.is_empty() && file.skipped.is_empty() {
        return Err(Error::NoEvent);
    }
    Ok(file)
}

pub(crate) struct Found {
    pub title: String,
    pub series: Result<Series>,
}

/// Takes the calendars in a text apart by UID, in the order of the file.
pub(crate) fn split(text: &str) -> Result<Vec<Found>> {
    let text = keep(text);
    let mut parser = Parser::new(&text);
    let mut found = Vec::new();
    loop {
        match parser.entry() {
            Entry::ICalendar(cal) => split_calendar(&cal, &mut found),
            Entry::TooManyComponents => return Err(Error::TooLarge),
            Entry::Eof => return Ok(found),
            _ => {}
        }
    }
}

fn split_calendar(cal: &ICalendar, found: &mut Vec<Found>) {
    let Some(root) = cal.components.first().filter(|c| c.component_type == ICalendarComponentType::VCalendar) else { return };
    if too_deep(cal) {
        found.push(Found { title: String::new(), series: Err(Error::TooLarge) });
        return;
    }
    let mut order: Vec<(String, Vec<usize>)> = Vec::new();
    let mut place: HashMap<String, usize> = HashMap::new();
    for i in children(cal, root).filter(|i| cal.components[*i].component_type.is_event()) {
        let uid = match cal.components[i].uid().map(str::trim) {
            Some(uid) if !uid.is_empty() => uid.to_string(),
            _ => made_up_uid(&cal.components[i]),
        };
        let at = *place.entry(uid.clone()).or_insert_with(|| {
            order.push((uid, Vec::new()));
            order.len() - 1
        });
        order[at].1.push(i);
    }
    let mut zones: HashMap<&str, usize> = HashMap::new();
    for i in children(cal, root).filter(|i| cal.components[*i].component_type == ICalendarComponentType::VTimezone) {
        if let Some(id) = cal.components[i].property(&ICalendarProperty::Tzid).and_then(|e| e.values.first()?.as_text()) {
            zones.insert(id, i);
        }
    }
    for (uid, events) in order {
        let title = details(&cal.components[events[0]]).title;
        found.push(Found { title, series: build(cal, root, &zones, uid, &events) });
    }
}

fn build(cal: &ICalendar, root: &ICalendarComponent, zones: &HashMap<&str, usize>, uid: String, events: &[usize]) -> Result<Series> {
    let mut head = root.clone();
    head.component_ids.clear();
    // A stored event is no message (`METHOD`), and the name of the calendar
    // it came from isn't its own.
    head.entries.retain(|e| {
        let name = e.name.as_str().to_ascii_uppercase();
        e.name != ICalendarProperty::Method && !name.starts_with("X-WR-")
    });
    let mut out = ICalendar { components: vec![head] };

    let mut used: Vec<&str> =
        events.iter().flat_map(|i| &cal.components[*i].entries).filter_map(calcard::icalendar::ICalendarEntry::tz_id).collect();
    used.sort_unstable();
    used.dedup();
    for i in used.into_iter().filter_map(|id| zones.get(id)) {
        copy(cal, *i, &mut out, 0);
    }

    // The same event twice: the newer one counts.
    let mut kept: Vec<usize> = Vec::new();
    let mut place: HashMap<String, usize> = HashMap::new();
    for i in events {
        let c = &cal.components[*i];
        let mut id = String::new();
        if let Some(entry) = c.property(&ICalendarProperty::RecurrenceId) {
            let _ = entry.write_to(&mut id);
        }
        match place.get(&id) {
            Some(at) if sequence(c) >= sequence(&cal.components[kept[*at]]) => kept[*at] = *i,
            Some(_) => {}
            None => {
                place.insert(id, kept.len());
                kept.push(*i);
            }
        }
    }
    for i in kept {
        let at = copy(cal, i, &mut out, 0);
        mark_dates(&mut out.components[at]);
        if out.components[at].uid().is_none_or(|u| u != uid) {
            crate::series::put(
                &mut out.components[at],
                calcard::icalendar::ICalendarEntry::new(ICalendarProperty::Uid).with_value(uid.as_str()),
            );
        }
    }
    let series = Series { cal: out, uid };
    series.check()?;
    Ok(series)
}

/// Some programs write a bare date without `VALUE=DATE`. calcard would
/// write it back as midnight, which is no longer a whole day.
fn mark_dates(c: &mut ICalendarComponent) {
    for entry in &mut c.entries {
        let is_date = |v: &ICalendarValue| matches!(v, ICalendarValue::PartialDateTime(d) if d.has_date() && !d.has_time());
        if !entry.values.is_empty() && entry.values.iter().all(is_date) && !entry.has_parameter(&ICalendarParameterName::Value) {
            entry.add_param(ICalendarParameter::value(ICalendarValueType::Date));
        }
    }
}

/// Copies a component with all below it; returns where it went.
pub(crate) fn copy(from: &ICalendar, i: usize, to: &mut ICalendar, parent: usize) -> usize {
    let mut c = from.components[i].clone();
    let below = std::mem::take(&mut c.component_ids);
    let at = to.components.len();
    to.components.push(c);
    to.components[parent].component_ids.push(u32::try_from(at).unwrap_or(u32::MAX));
    for child in below {
        copy(from, child as usize, to, at);
    }
    at
}

/// Copying and writing go down recursively. A real file has four levels:
/// calendar, event, alarm, and its location.
fn too_deep(cal: &ICalendar) -> bool {
    // Parents come before what they hold.
    let mut depth = vec![0_u8; cal.components.len()];
    for (i, c) in cal.components.iter().enumerate() {
        if depth[i] > 8 {
            return true;
        }
        for child in children(cal, c) {
            depth[child] = depth[i] + 1;
        }
    }
    false
}

fn children<'a>(cal: &'a ICalendar, c: &'a ICalendarComponent) -> impl Iterator<Item = usize> + 'a {
    c.component_ids.iter().map(|i| *i as usize).filter(|i| *i < cal.components.len())
}

fn made_up_uid(c: &ICalendarComponent) -> String {
    let mut c = c.clone();
    c.component_ids.clear();
    // The time of the export differs each time.
    c.entries.retain(|e| e.name != ICalendarProperty::Dtstamp);
    let hash = Sha256::digest(ICalendar { components: vec![c] }.to_string());
    let hex: String = hash.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("{hex}@imported")
}
