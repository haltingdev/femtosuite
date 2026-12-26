//! When a series takes place.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use calcard::icalendar::ICalendarProperty;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::rule::{self, LAST_DAY};
use crate::series::{covers_following, details, is_cancelled, Details, Series};
use crate::when::{days_between, instant, Stamp, When};
use crate::{Error, Result};

/// Names one occurrence of a series: when it was meant to be, on the clock
/// of the series. It stays the same when that occurrence is moved.
/// Written as `2026-03-30T09:00:00`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OccurrenceId(pub(crate) DateTime);

impl std::fmt::Display for OccurrenceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::str::FromStr for OccurrenceId {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        s.parse().map(Self).map_err(|_| Error::NoSuchOccurrence)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub id: OccurrenceId,
    pub when: When,
    pub details: Arc<Details>,
    /// Differs from the series.
    pub changed: bool,
}

/// Equal for the same occurrence however its time is written: 02:30 on
/// the day the clock skips it is the same as 03:30.
pub(crate) fn key(local: DateTime, start: &Stamp) -> Result<Timestamp> {
    instant(local, start.zone().map_or(&TimeZone::UTC, |z| z.tz()))
}

impl Series {
    /// The occurrences that overlap `from` to `to` (exclusive), by start.
    /// `reader` is the zone of the person asking: whole days and times
    /// without a zone are theirs. Cancelled ones are left out.
    pub fn occurrences(&self, from: Timestamp, to: Timestamp, reader: &TimeZone) -> Result<Vec<Occurrence>> {
        let start = self.series_start()?;
        let mut found = Vec::new();
        let mut changed = HashMap::new();
        for i in self.overrides() {
            changed.insert(key(self.original(i, &start)?, &start)?, i);
        }

        if let Some(master) = self.master().filter(|i| !is_cancelled(&self.cal.components[*i])) {
            // A day more, since zones differ by up to a day.
            let zone = start.zone().map_or(reader, |z| z.tz());
            let last = rule::day_after(zone.to_datetime(to));
            let times = self.times(master)?;
            let shared = Arc::new(details(&self.cal.components[master]));
            let gone = self.deleted(master, &start)?;
            // An override for all that follow: its event, and by how much
            // it moved the start.
            let mut following: Option<(usize, i64, SignedDuration)> = None;

            for local in self.planned(master, &start, last)? {
                let k = key(local, &start)?;
                let own = changed.remove(&k);
                if gone.contains(&k) {
                    continue;
                }
                if let Some(i) = own {
                    let moved = self.times(i)?.start.local_in(&start)?;
                    if covers_following(&self.cal.components[i]) {
                        let time = SignedDuration::from_secs(seconds(moved) - seconds(local));
                        following = Some((i, days_between(local.date(), moved.date()), time));
                    }
                    found.extend(self.changed_occurrence(i, local)?);
                } else if let Some((i, days, time)) = following {
                    let c = &self.cal.components[i];
                    if !is_cancelled(c) {
                        let at = local
                            .checked_add(jiff::Span::new().days(days))
                            .and_then(|t| t.checked_add(time))
                            .map_err(|_| Error::InvalidDate)?;
                        let when = start.at(at).when(self.times(i)?.length)?;
                        found.push(Occurrence { id: OccurrenceId(local), when, details: Arc::new(details(c)), changed: true });
                    }
                } else {
                    let when = start.at(local).when(times.length)?;
                    found.push(Occurrence { id: OccurrenceId(local), when, details: shared.clone(), changed: false });
                }
            }
            changed.retain(|k, _| !gone.contains(k));
        }
        // Meant for a later time but moved into the window, or known
        // without the series.
        for i in changed.into_values() {
            found.extend(self.changed_occurrence(i, self.original(i, &start)?)?);
        }

        let mut timed = Vec::with_capacity(found.len());
        for o in found {
            let (a, b) = o.when.instants(reader)?;
            // An event without length counts where it starts.
            if a < to && (b > from || (a == b && a >= from)) {
                timed.push((a, o));
            }
        }
        timed.sort_by_key(|(a, o)| (*a, o.id));
        Ok(timed.into_iter().map(|(_, o)| o).collect())
    }

    /// One occurrence, if it is still there.
    pub fn occurrence(&self, id: OccurrenceId) -> Result<Occurrence> {
        let start = self.series_start()?;
        let wanted = key(id.0, &start)?;
        for i in self.overrides() {
            let original = self.original(i, &start)?;
            if key(original, &start)? == wanted {
                return self.changed_occurrence(i, original)?.ok_or(Error::NoSuchOccurrence);
            }
        }
        let master = self.master().ok_or(Error::NoSuchOccurrence)?;
        if self.deleted(master, &start)?.contains(&wanted) || is_cancelled(&self.cal.components[master]) {
            return Err(Error::NoSuchOccurrence);
        }
        for local in self.planned(master, &start, rule::day_after(id.0))? {
            if key(local, &start)? == wanted {
                return Ok(Occurrence {
                    id: OccurrenceId(local),
                    when: start.at(local).when(self.times(master)?.length)?,
                    details: Arc::new(details(&self.cal.components[master])),
                    changed: false,
                });
            }
        }
        Err(Error::NoSuchOccurrence)
    }

    /// Whether anything is left after deletions.
    pub fn has_occurrences(&self) -> Result<bool> {
        let start = self.series_start()?;
        for i in self.overrides() {
            if self.changed_occurrence(i, self.original(i, &start)?)?.is_some() {
                return Ok(true);
            }
        }
        let Some(master) = self.master().filter(|i| !is_cancelled(&self.cal.components[*i])) else { return Ok(false) };
        let mut gone = self.deleted(master, &start)?;
        for i in self.overrides() {
            gone.insert(key(self.original(i, &start)?, &start)?);
        }
        for local in self.planned(master, &start, LAST_DAY)? {
            if !gone.contains(&key(local, &start)?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The occurrences by start, rule and extra dates, up to `last`,
    /// before anything is deleted or changed.
    pub(crate) fn planned(&self, master: usize, start: &Stamp, last: DateTime) -> Result<Vec<DateTime>> {
        let mut all = match rule::of(&self.cal.components[master])? {
            Some(r) => {
                let mut all = rule::count_out(r, start, last)?;
                // The start always counts as the first (RFC 5545, 3.8.5.3),
                // even if the rule doesn't fall on it.
                if all.first() != Some(&start.local()) {
                    all.insert(0, start.local());
                    all.truncate(r.count.map_or(usize::MAX, |n| n as usize));
                }
                all
            }
            None => vec![start.local()],
        };
        all.extend(self.dates(master, &ICalendarProperty::Rdate)?.into_iter().filter(|d| *d <= last));
        all.sort_unstable();
        all.dedup();
        Ok(all)
    }

    pub(crate) fn deleted(&self, master: usize, start: &Stamp) -> Result<HashSet<Timestamp>> {
        self.dates(master, &ICalendarProperty::Exdate)?.into_iter().map(|d| key(d, start)).collect()
    }

    fn changed_occurrence(&self, i: usize, original: DateTime) -> Result<Option<Occurrence>> {
        let c = &self.cal.components[i];
        if is_cancelled(c) {
            return Ok(None);
        }
        Ok(Some(Occurrence { id: OccurrenceId(original), when: self.times(i)?.when, details: Arc::new(details(c)), changed: true }))
    }
}

/// Seconds since midnight.
fn seconds(t: DateTime) -> i64 {
    i64::from(t.hour()) * 3600 + i64::from(t.minute()) * 60 + i64::from(t.second())
}
