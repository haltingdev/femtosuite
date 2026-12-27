//! Invitations by mail (iMIP, RFC 5546 and 6047): what guests get of an
//! event, whether a change concerns them, and the answers that come back.

use calcard::icalendar::{
    ICalendar, ICalendarComponentType, ICalendarEntry, ICalendarMethod, ICalendarParameterName, ICalendarParameterValue,
    ICalendarParticipationStatus, ICalendarProperty, ICalendarStatus, ICalendarValue, Uri,
};
use jiff::Timestamp;

use crate::series::{details, put, sequence, Series};
use crate::when::{instant, Stamp};
use crate::{Ends, Error, Repeat, RepeatRule, Result, MAX_SERIES_BYTES};

/// What a mail with an event asks of its reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Invites, or tells what is new.
    Request,
    /// The event is off, or the reader is no longer invited.
    Cancel,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Request => "REQUEST",
            Self::Cancel => "CANCEL",
        }
    }
}

/// How someone answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Open,
    Accepted,
    Maybe,
    Declined,
}

/// The organiser or a guest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Party {
    pub name: String,
    pub email: String,
}

/// What a change means for the guests, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GuestChange {
    /// Nothing they see.
    Nothing,
    /// Title, place or notes.
    Details,
    /// Single occurrences.
    Dates,
    /// When it takes place, so that they have to answer again.
    Time,
}

/// An answer by mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub uid: String,
    /// Who answers, in lower case.
    pub email: String,
    pub answer: Answer,
    /// Of the invitation that is answered.
    pub sequence: i64,
    /// When it was given, by the guest's clock.
    pub at: Option<Timestamp>,
    /// The answer is for one occurrence only.
    pub single: bool,
}

/// The properties guests get. Everything else is the organiser's own
/// business: alarms, attachments, other guests, and whatever programs keep
/// in properties of their own.
fn is_for_guests(name: &ICalendarProperty) -> bool {
    use ICalendarProperty as P;
    matches!(
        name,
        P::Uid
            | P::Dtstamp
            | P::Created
            | P::LastModified
            | P::Sequence
            | P::Dtstart
            | P::Dtend
            | P::Duration
            | P::Rrule
            | P::Rdate
            | P::Exdate
            | P::RecurrenceId
            | P::Summary
            | P::Location
            | P::Description
            | P::Url
            | P::Status
            | P::Transp
            | P::Class
    )
}

impl Series {
    /// The event as guests get it.
    pub fn for_guests(&self) -> Self {
        let mut series = self.clone();
        for i in series.events() {
            series.cal.components[i].entries.retain(|e| is_for_guests(&e.name));
        }
        let below: Vec<usize> =
            series.events().into_iter().flat_map(|i| series.cal.components[i].component_ids.clone()).map(|i| i as usize).collect();
        series.remove(&below);
        series
    }

    /// With the alarms `mine` has, which a guest set in their own copy.
    pub fn with_alarms_of(mut self, mine: &Self) -> Self {
        let (Some(to), Some(from)) = (self.main(), mine.main()) else { return self };
        for i in mine.cal.components[from].component_ids.clone() {
            if mine.cal.components[i as usize].component_type == ICalendarComponentType::VAlarm {
                crate::file::copy(&mine.cal, i as usize, &mut self.cal, to);
            }
        }
        self
    }

    /// What the step from `old` to this means for the guests.
    pub fn change_for_guests(&self, old: &Self) -> Result<GuestChange> {
        // Where a series ends moves none of its occurrences.
        let rule = |s: &Self| -> Result<_> {
            Ok(s.repeat()?.map(|r| match r {
                Repeat::Rule(rule) => Repeat::Rule(RepeatRule { ends: Ends::Never, ..rule }),
                other => other,
            }))
        };
        if self.when()? != old.when()? || rule(self)? != rule(old)? {
            return Ok(GuestChange::Time);
        }
        let dates = |s: &Self| -> Result<_> {
            let start = s.series_start()?;
            let mut changed = Vec::new();
            for i in s.overrides() {
                changed.push((s.original(i, &start)?, s.times(i)?.when));
            }
            changed.sort_by_key(|(at, _)| *at);
            let mut single = [Vec::new(), Vec::new()];
            if let Some(i) = s.master() {
                for (into, name) in single.iter_mut().zip([ICalendarProperty::Rdate, ICalendarProperty::Exdate]) {
                    *into = s.dates(i, &name)?;
                    into.sort_unstable();
                }
            }
            Ok((changed, single))
        };
        if self.repeat()? != old.repeat()? || dates(self)? != dates(old)? {
            return Ok(GuestChange::Dates);
        }
        let texts = |s: &Self| -> Vec<_> {
            let all = s.events().into_iter().map(|i| details(&s.cal.components[i]));
            all.map(|d| (d.title, d.location, d.notes)).collect()
        };
        Ok(if texts(self) == texts(old) { GuestChange::Nothing } else { GuestChange::Details })
    }

    /// The event as the calendar part of a mail to one guest. `sequence`
    /// tells the guest's program which of several mails is the newest.
    pub fn invitation(
        &self,
        method: Method,
        organizer: &Party,
        guest: &Party,
        answer: Answer,
        sequence: i64,
        now: Timestamp,
    ) -> Result<String> {
        let mut series = self.for_guests();
        let head = format!("BEGIN:VCALENDAR\r\nMETHOD:{}\r\nEND:VCALENDAR\r\n", method.as_str());
        let method_entry = entries_of(&head, 0)?;
        series.cal.components[0].entries.retain(|e| e.name != ICalendarProperty::Method);
        series.cal.components[0].entries.extend(method_entry);
        let partstat = match answer {
            Answer::Open => "NEEDS-ACTION",
            Answer::Accepted => "ACCEPTED",
            Answer::Maybe => "TENTATIVE",
            Answer::Declined => "DECLINED",
        };
        let people = format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nORGANIZER;CN={}:mailto:{}\r\n\
             ATTENDEE;CN={};CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT={partstat};RSVP=TRUE:mailto:{}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            quoted(organizer),
            address(&organizer.email)?,
            quoted(guest),
            address(&guest.email)?,
        );
        let people = entries_of(&people, 1)?;
        for i in series.events() {
            // Whether the time counts as taken, and who may see it, is
            // decided in the guest's own calendar.
            series.cal.components[i].entries.retain(|e| !matches!(e.name, ICalendarProperty::Transp | ICalendarProperty::Class));
            series.touch(i, false, now);
            let c = &mut series.cal.components[i];
            put(c, ICalendarEntry::new(ICalendarProperty::Sequence).with_value(sequence));
            if method == Method::Cancel {
                put(c, ICalendarEntry::new(ICalendarProperty::Status).with_value(ICalendarStatus::Cancelled));
            }
            c.entries.extend(people.iter().cloned());
        }
        series.refresh_zones();
        Ok(series.to_ics())
    }
}

/// An address for a `mailto:`. Anything that could end the line, or start
/// another parameter, is refused.
fn address(email: &str) -> Result<&str> {
    let fine = |c: char| !c.is_whitespace() && !c.is_control() && !matches!(c, '<' | '>' | '"' | ',' | ';' | ':' | '\\');
    let email = email.trim();
    if email.contains('@') && email.chars().all(fine) {
        Ok(email)
    } else {
        Err(Error::InvalidAddress)
    }
}

/// A name as a quoted parameter, or the address where there is none.
fn quoted(who: &Party) -> String {
    let name: String = who.name.chars().filter(|c| !c.is_control() && *c != '"').collect();
    let name = name.trim();
    format!("\"{}\"", if name.is_empty() { who.email.trim() } else { name })
}

fn entries_of(text: &str, component: usize) -> Result<Vec<ICalendarEntry>> {
    let mut cal = ICalendar::parse(text).map_err(|_| Error::InvalidAddress)?;
    let c = cal.components.get_mut(component).ok_or(Error::InvalidAddress)?;
    Ok(std::mem::take(&mut c.entries))
}

/// Reads the calendar part of a mail if it is an answer to an invitation.
pub fn read_reply(text: &str) -> Option<Reply> {
    if text.len() > MAX_SERIES_BYTES {
        return None;
    }
    let cal = ICalendar::parse(text).ok()?;
    let method = cal.components.first()?.property(&ICalendarProperty::Method)?.values.first()?;
    let is_reply = match method {
        ICalendarValue::Method(m) => *m == ICalendarMethod::Reply,
        other => other.as_text().is_some_and(|t| t.eq_ignore_ascii_case("REPLY")),
    };
    let mut events = cal.components.iter().filter(|c| c.component_type.is_event());
    let event = events.next().filter(|_| is_reply)?;
    let mut guests = event.properties(&ICalendarProperty::Attendee);
    // An answer is one person's.
    let guest = guests.next().filter(|_| guests.next().is_none())?;
    let address = match guest.values.first()? {
        ICalendarValue::Uri(Uri::Location(v)) | ICalendarValue::Text(v) => v,
        _ => return None,
    };
    let email = address.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).and_then(|_| address.get(7..))?;
    let status = guest.params.iter().find(|p| p.name == ICalendarParameterName::Partstat)?;
    let answer = match &status.value {
        ICalendarParameterValue::Partstat(ICalendarParticipationStatus::Accepted) => Answer::Accepted,
        ICalendarParameterValue::Partstat(ICalendarParticipationStatus::Tentative) => Answer::Maybe,
        ICalendarParameterValue::Partstat(ICalendarParticipationStatus::Declined) => Answer::Declined,
        _ => return None,
    };
    Some(Reply {
        uid: event.uid()?.to_string(),
        email: email.trim().to_lowercase(),
        answer,
        sequence: sequence(event),
        at: Stamp::of(&cal, event, &ICalendarProperty::Dtstamp).ok().flatten().and_then(|s| {
            let zone = s.zone().map_or(jiff::tz::TimeZone::UTC, |z| z.tz().clone());
            instant(s.local(), &zone).ok()
        }),
        single: event.has_property(&ICalendarProperty::RecurrenceId) || events.next().is_some(),
    })
}
