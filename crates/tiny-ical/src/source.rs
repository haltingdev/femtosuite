//! Reading and writing the text without changing what we don't know.
//!
//! `calcard` 0.3 writes commas and semicolons in every text and address
//! with a backslash. In a `URL`, or in the map point Apple keeps in
//! `X-APPLE-STRUCTURED-LOCATION`, that breaks the address. So values of
//! `X-` properties go around it untouched, and addresses are written here.

use std::fmt::Write;

use calcard::icalendar::{ICalendar, ICalendarEntry, ICalendarProperty, ICalendarValue, Uri};

/// Marks a value kept as it stood in the file, in hex.
const KEPT: &str = "tiny-ical-kept-";
/// calcard reads these to recognise a zone.
const ZONE_HINTS: [&str; 2] = ["X-LIC-LOCATION", "X-MICROSOFT-CDO-TZID"];

/// The text with the values of `X-` properties in hex.
pub(crate) fn keep(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    for line in text.lines() {
        match kept_value(line) {
            Some((head, value)) => {
                out.push_str(head);
                out.push_str(KEPT);
                for b in value.bytes() {
                    let _ = write!(out, "{b:02x}");
                }
            }
            None => out.push_str(line),
        }
        out.push_str("\r\n");
    }
    out
}

/// Name with parameters up to the colon, and the value, if it is to be
/// kept.
fn kept_value(line: &str) -> Option<(&str, &str)> {
    if !line.get(..2)?.eq_ignore_ascii_case("X-") {
        return None;
    }
    let mut quoted = false;
    let colon = line.bytes().position(|b| {
        quoted ^= b == b'"';
        b == b':' && !quoted
    })?;
    let (head, value) = line.split_at(colon + 1);
    let upper = head.to_ascii_uppercase();
    let name = upper.split([';', ':']).next().unwrap_or_default();
    // Other types are read as numbers and the like, which are written back
    // as they were.
    let typed = upper.contains(";ENCODING=") || (upper.contains(";VALUE=") && !upper.contains("=URI") && !upper.contains("=TEXT"));
    (!value.is_empty() && !typed && !ZONE_HINTS.contains(&name)).then_some((head, value))
}

fn unkeep(value: &str) -> Option<String> {
    let hex = value.strip_prefix(KEPT)?;
    let bytes: Option<Vec<u8>> =
        (0..hex.len()).step_by(2).map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    String::from_utf8(bytes?).ok()
}

pub(crate) fn write(cal: &ICalendar) -> String {
    let mut out = String::new();
    if !cal.components.is_empty() {
        write_component(cal, 0, &mut out);
    }
    out
}

fn write_component(cal: &ICalendar, i: usize, out: &mut String) {
    let Some(c) = cal.components.get(i) else { return };
    let name = c.component_type.as_str();
    fold(&format!("BEGIN:{name}"), out);
    for entry in &c.entries {
        match raw_value(entry) {
            Some(value) => {
                let mut head = String::new();
                let bare = ICalendarEntry { values: Vec::new(), ..entry.clone() };
                let _ = bare.write_to(&mut head);
                let head = head.replace("\r\n ", "");
                fold(&format!("{}{value}", head.trim_end_matches("\r\n")), out);
            }
            None => {
                let _ = entry.write_to(out);
            }
        }
    }
    for child in &c.component_ids {
        write_component(cal, *child as usize, out);
    }
    fold(&format!("END:{name}"), out);
}

/// The value to write as it is; `None` leaves the entry to calcard.
fn raw_value(entry: &ICalendarEntry) -> Option<String> {
    let [value] = entry.values.as_slice() else { return None };
    let text = match value {
        ICalendarValue::Uri(Uri::Location(v)) | ICalendarValue::Text(v) if matches!(entry.name, ICalendarProperty::Other(_)) => {
            match unkeep(v) {
                Some(kept) => kept,
                None if matches!(value, ICalendarValue::Uri(_)) => v.clone(),
                None => return None,
            }
        }
        ICalendarValue::Uri(Uri::Location(v)) => v.clone(),
        _ => return None,
    };
    // An escaped line break in an address must not become a real one.
    Some(text.chars().filter(|c| !c.is_control() || *c == '\t').collect())
}

/// Lines of at most 75 bytes, continued after a space.
fn fold(line: &str, out: &mut String) {
    let mut room = 75;
    for c in line.chars() {
        if c.len_utf8() > room {
            out.push_str("\r\n ");
            room = 74;
        }
        out.push(c);
        room -= c.len_utf8();
    }
    out.push_str("\r\n");
}
