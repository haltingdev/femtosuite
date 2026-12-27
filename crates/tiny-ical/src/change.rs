//! Changes to one occurrence, to one and all after it, or to all.
//!
//! Each works on a copy and takes effect only as a whole.

use calcard::icalendar::{ICalendarComponent, ICalendarEntry, ICalendarProperty};
use jiff::civil::DateTime;
use jiff::{Span, Timestamp};

use crate::occurrences::{key, Occurrence, OccurrenceId};
use crate::rule::{self, Repeat};
use crate::series::{details, put, set_details, Details, Series};
use crate::when::{days_between, Length, Stamp, When};
use crate::{Error, Result};

impl Series {
    /// Changes the whole series. `repeat` as from [`Series::repeat`] leaves
    /// the rule alone.
    ///
    /// Occurrences that were changed before keep what was changed in them
    /// and take over the rest. Where a new time or rule leaves no
    /// occurrence for them, they go. When the first day moves, the last day
    /// of the rule moves by as many days, unless `repeat` is new.
    pub fn update_all(&mut self, new: &Details, when: &When, repeat: Option<&Repeat>, now: Timestamp) -> Result<()> {
        when.check()?;
        let mut next = self.clone();
        let master = next.master().ok_or(Error::NoSeries)?;
        if next.has_range() {
            return Err(Error::UnsupportedRange);
        }
        let old = next.times(master)?;
        let old_details = details(&next.cal.components[master]);
        let old_repeat = next.repeat()?;
        let moved = old.when != *when;
        let new_rule = old_repeat.as_ref() != repeat;

        // Read all by the old start before it changes.
        let extra = next.dates(master, &ICalendarProperty::Rdate)?;
        let gone = next.dates(master, &ICalendarProperty::Exdate)?;
        let changed: Vec<(usize, DateTime)> =
            next.overrides().into_iter().map(|i| Ok((i, next.original(i, &old.start)?))).collect::<Result<_>>()?;

        if moved {
            next.set_when(master, when);
        }
        let start = next.times(master)?.start;
        match (repeat, new_rule) {
            (None, true) => {
                let c = &mut next.cal.components[master];
                c.entries.retain(|e| !matches!(e.name, ICalendarProperty::Rrule | ICalendarProperty::Rdate | ICalendarProperty::Exdate));
            }
            (Some(repeat), true) => next.set_rule(master, repeat)?,
            (_, false) if moved => next.move_rule(master, &old.start, &start)?,
            (_, false) => {}
        }

        if repeat.is_none() && new_rule {
            next.remove(&changed.iter().map(|(i, _)| *i).collect::<Vec<_>>());
        } else {
            let shift = Shift { from: old.start.local(), to: start.local() };
            if moved {
                next.set_dates(master, &ICalendarProperty::Rdate, &start, shift.all(&extra)?);
                next.set_dates(master, &ICalendarProperty::Exdate, &start, shift.all(&gone)?);
            }
            for (i, original) in &changed {
                next.follow(*i, *original, &old.start, &start, old.length, when.length(), &shift)?;
                let merged = merge(&details(&next.cal.components[*i]), &old_details, new);
                set_details(&mut next.cal.components[*i], &merged);
                next.touch(*i, moved || new_rule, now);
            }
            if moved || new_rule {
                next.drop_orphans(&start)?;
            }
        }
        // Dropping orphans can have moved it.
        let master = next.master().ok_or(Error::NoSeries)?;
        set_details(&mut next.cal.components[master], new);
        next.touch(master, moved || new_rule, now);
        *self = next.finish()?;
        Ok(())
    }

    /// Changes one occurrence.
    pub fn update_one(&mut self, id: OccurrenceId, new: &Details, when: &When, now: Timestamp) -> Result<()> {
        when.check()?;
        if !self.is_repeating() {
            return Err(Error::NotRepeating);
        }
        if self.has_range() {
            return Err(Error::UnsupportedRange);
        }
        let known = self.occurrence(id)?;
        let mut next = self.clone();
        let start = next.series_start()?;
        let i = match next.override_at(id, &start)? {
            Some(i) => i,
            None => {
                let master = next.master().ok_or(Error::NoSeries)?;
                let source = next.cal.clone();
                let i = crate::file::copy(&source, master, &mut next.cal, 0);
                let c = &mut next.cal.components[i];
                c.entries.retain(|e| !matches!(e.name, ICalendarProperty::Rrule | ICalendarProperty::Rdate | ICalendarProperty::Exdate));
                put(c, start.at(known.id.0).entry(ICalendarProperty::RecurrenceId));
                next.set_when(i, &known.when);
                i
            }
        };
        let moved = known.when != *when;
        if moved {
            next.set_when(i, when);
        }
        set_details(&mut next.cal.components[i], new);
        next.touch(i, moved, now);
        *self = next.finish()?;
        Ok(())
    }

    /// Changes an occurrence and all after it: this series ends before it,
    /// and the returned one, under `new_uid`, goes on from there. For the
    /// first occurrence that is the whole series; then it is changed in
    /// place and nothing is returned.
    ///
    /// `repeat` as from [`Series::repeat`] keeps the rule; of a fixed number
    /// of occurrences, the new series gets the ones that are left.
    pub fn update_following(
        &mut self,
        id: OccurrenceId,
        new: &Details,
        when: &When,
        repeat: Option<&Repeat>,
        new_uid: &str,
        now: Timestamp,
    ) -> Result<Option<Self>> {
        let Some((mut before, mut after)) = self.split(id, new_uid, now)? else {
            self.update_all(new, when, repeat, now)?;
            return Ok(None);
        };
        let left = after.repeat()?;
        let repeat = if repeat == self.repeat()?.as_ref() { left.as_ref() } else { repeat };
        after.update_all(new, when, repeat, now)?;
        before = before.finish()?;
        *self = before;
        Ok(Some(after))
    }

    /// Deletes one occurrence. False when none is left, so that the caller
    /// deletes the event.
    pub fn delete_one(&mut self, id: OccurrenceId, now: Timestamp) -> Result<bool> {
        if !self.is_repeating() {
            return Err(Error::NotRepeating);
        }
        if self.has_range() {
            return Err(Error::UnsupportedRange);
        }
        let id = self.occurrence(id)?.id;
        let Some(mut next) = self.without(&[id])? else { return Ok(false) };
        if let Some(master) = next.master() {
            next.touch(master, true, now);
        }
        *self = next;
        Ok(true)
    }

    /// The series without some of its occurrences; `None` when no other is
    /// left. What isn't there anyway is passed over.
    pub fn without(&self, ids: &[OccurrenceId]) -> Result<Option<Self>> {
        if self.has_range() {
            return Err(Error::UnsupportedRange);
        }
        let mut next = self.clone();
        let start = next.series_start()?;
        let mut cut = Vec::new();
        for id in ids {
            match self.occurrence(*id) {
                Ok(o) => cut.push(o.id),
                Err(Error::NoSuchOccurrence) => {}
                Err(e) => return Err(e),
            }
        }
        for id in &cut {
            if let Some(i) = next.override_at(*id, &start)? {
                next.remove(&[i]);
            }
        }
        if let Some(master) = next.master().filter(|_| !cut.is_empty()) {
            let mut gone = next.dates(master, &ICalendarProperty::Exdate)?;
            gone.extend(cut.iter().map(|id| id.0));
            next.set_dates(master, &ICalendarProperty::Exdate, &start, gone);
        }
        if next.events().is_empty() || !next.has_occurrences()? {
            return Ok(None);
        }
        next.finish().map(Some)
    }

    /// Some occurrences without the series they are from; `None` when none
    /// of them is there.
    pub fn only(&self, ids: &[OccurrenceId], now: Timestamp) -> Result<Option<Self>> {
        let mut next = self.clone();
        let mut kept = Vec::new();
        for id in ids {
            match next.occurrence(*id) {
                Ok(o) => {
                    next.set_apart(&o, now)?;
                    kept.push(o.id);
                }
                Err(Error::NoSuchOccurrence) => {}
                Err(e) => return Err(e),
            }
        }
        if kept.is_empty() {
            return Ok(None);
        }
        let start = next.series_start()?;
        let mut others: Vec<usize> = next.master().into_iter().collect();
        for i in next.overrides() {
            if !kept.contains(&OccurrenceId(next.original(i, &start)?)) {
                others.push(i);
            }
        }
        next.remove(&others);
        next.finish().map(Some)
    }

    /// Gives an occurrence an event of its own, with nothing changed.
    pub(crate) fn set_apart(&mut self, o: &Occurrence, now: Timestamp) -> Result<()> {
        if self.has_range() {
            return Err(Error::UnsupportedRange);
        }
        if o.changed {
            return Ok(());
        }
        self.update_one(o.id, &o.details, &o.when, now)
    }

    /// The occurrences someone took out of this series who has `newer` now.
    /// Nothing if they changed more than that.
    pub fn taken_out(&self, newer: &Self) -> Result<Vec<OccurrenceId>> {
        if self.master().is_some() != newer.master().is_some() || self.repeat()? != newer.repeat()? {
            return Ok(Vec::new());
        }
        let start = newer.series_start()?;
        let mut asked = Vec::new();
        if let Some(master) = newer.master() {
            if self.when()? != newer.when()? {
                return Ok(Vec::new());
            }
            asked = newer.dates(master, &ICalendarProperty::Exdate)?;
        }
        for i in newer.overrides() {
            asked.push(newer.original(i, &start)?);
        }
        let own = self.series_start()?;
        for i in self.overrides() {
            asked.push(self.original(i, &own)?);
        }
        let mut gone = Vec::new();
        for id in asked.into_iter().map(OccurrenceId) {
            if let (Ok(o), Err(Error::NoSuchOccurrence)) = (self.occurrence(id), newer.occurrence(id)) {
                gone.push(o.id);
            }
        }
        gone.sort_unstable();
        gone.dedup();
        Ok(gone)
    }

    /// Deletes an occurrence and all after it. False when none is left, so
    /// that the caller deletes the event.
    pub fn delete_following(&mut self, id: OccurrenceId, now: Timestamp) -> Result<bool> {
        let Some((before, _)) = self.split(id, "", now)? else { return Ok(false) };
        if !before.has_occurrences()? {
            return Ok(false);
        }
        *self = before.finish()?;
        Ok(true)
    }

    // ---- Inside ----

    /// Two series, before `id` and from it on; `None` if it is the first.
    fn split(&self, id: OccurrenceId, new_uid: &str, now: Timestamp) -> Result<Option<(Self, Self)>> {
        let master = self.master().ok_or(Error::NoSeries)?;
        if !self.is_repeating() {
            return Err(Error::NotRepeating);
        }
        if self.has_range() {
            return Err(Error::UnsupportedRange);
        }
        let id = self.occurrence(id)?.id.0;
        let times = self.times(master)?;
        let start = times.start;
        if id <= start.local() {
            return Ok(None);
        }
        let extra = self.dates(master, &ICalendarProperty::Rdate)?;
        let gone = self.dates(master, &ICalendarProperty::Exdate)?;
        let earlier = |dates: &[DateTime]| dates.iter().copied().filter(|d| *d < id).collect::<Vec<_>>();
        let later = |dates: &[DateTime]| dates.iter().copied().filter(|d| *d >= id).collect::<Vec<_>>();
        let (mut drop_before, mut drop_after) = (Vec::new(), Vec::new());
        for i in self.overrides() {
            let original = self.original(i, &start)?;
            if original >= id {
                drop_before.push(i);
            }
            // A change of the very occurrence gives way to the new one.
            if original <= id {
                drop_after.push(i);
            }
        }
        let rule = rule::of(&self.cal.components[master])?.cloned();

        let mut before = self.clone();
        before.set_dates(master, &ICalendarProperty::Rdate, &start, earlier(&extra));
        before.set_dates(master, &ICalendarProperty::Exdate, &start, earlier(&gone));
        if let Some(mut rule) = rule.clone() {
            // At most one a day, so the day before is the last.
            rule::set_until_day(&mut rule, id.date().yesterday().map_err(|_| Error::InvalidDate)?, &start)?;
            put(&mut before.cal.components[master], ICalendarEntry::new(ICalendarProperty::Rrule).with_value(rule));
        }
        before.touch(master, true, now);
        before.remove(&drop_before);

        let mut after = self.clone();
        after.set_when(master, &start.at(id).when(times.length)?);
        after.set_dates(master, &ICalendarProperty::Rdate, &start, later(&extra).into_iter().filter(|d| *d > id).collect());
        after.set_dates(master, &ICalendarProperty::Exdate, &start, later(&gone));
        if let Some(mut rule) = rule {
            if let Some(count) = rule.count {
                let past = rule::count_out(&rule, &start, id)?.into_iter().filter(|d| *d < id).count();
                rule.count = Some(count.saturating_sub(u32::try_from(past).unwrap_or(u32::MAX)).max(1));
            }
            put(&mut after.cal.components[master], ICalendarEntry::new(ICalendarProperty::Rrule).with_value(rule));
        }
        for i in after.events() {
            put(&mut after.cal.components[i], ICalendarEntry::new(ICalendarProperty::Uid).with_value(new_uid));
        }
        after.uid = new_uid.to_string();
        after.remove(&drop_after);
        Ok(Some((before, after)))
    }

    fn override_at(&self, id: OccurrenceId, start: &Stamp) -> Result<Option<usize>> {
        let wanted = key(id.0, start)?;
        for i in self.overrides() {
            if key(self.original(i, start)?, start)? == wanted {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    /// Writes `RDATE` or `EXDATE` anew, in the form of the start.
    fn set_dates(&mut self, i: usize, name: &ICalendarProperty, start: &Stamp, mut dates: Vec<DateTime>) {
        dates.sort_unstable();
        dates.dedup();
        let c: &mut ICalendarComponent = &mut self.cal.components[i];
        c.entries.retain(|e| e.name != *name);
        c.entries.extend(dates.into_iter().map(|d| start.at(d).entry(name.clone())));
    }

    /// Fits an unchanged rule to a new start: its last day moves along, and
    /// is written for the new zone.
    fn move_rule(&mut self, master: usize, old: &Stamp, new: &Stamp) -> Result<()> {
        let Some(rule) = rule::of(&self.cal.components[master])? else { return Ok(()) };
        let mut rule = rule.clone();
        if let Some(last) = rule::until_day(&rule, old)? {
            let days = days_between(old.local().date(), new.local().date());
            rule::set_until_day(&mut rule, last.checked_add(Span::new().days(days)).map_err(|_| Error::InvalidDate)?, new)?;
        }
        if !rule::starts_on_rule(&rule, new)? {
            return Err(Error::StartOutsideRule);
        }
        put(&mut self.cal.components[master], ICalendarEntry::new(ICalendarProperty::Rrule).with_value(rule));
        Ok(())
    }

    /// Takes a changed occurrence along when the series moves. Its own time
    /// and length stay if they had been changed.
    #[expect(clippy::too_many_arguments, reason = "old and new of the same three things")]
    fn follow(
        &mut self,
        i: usize,
        original: DateTime,
        old: &Stamp,
        new: &Stamp,
        old_length: Length,
        new_length: Length,
        shift: &Shift,
    ) -> Result<()> {
        let own = self.times(i)?;
        let at = shift.one(original)?;
        put(&mut self.cal.components[i], new.at(at).entry(ICalendarProperty::RecurrenceId));
        let own_start = own.start.is_date() != old.is_date() || key(own.start.local_in(old)?, old)? != key(original, old)?;
        let own_length = own.when.length() != old.at(original).when(old_length)?.length();
        if !own_start {
            let length = if own_length && old.is_date() == new.is_date() { own.length } else { new_length };
            self.set_when(i, &new.at(at).when(length)?);
        }
        Ok(())
    }

    /// Removes changes and deletions of occurrences the series no longer has.
    fn drop_orphans(&mut self, start: &Stamp) -> Result<()> {
        let master = self.master().ok_or(Error::NoSeries)?;
        let gone = self.dates(master, &ICalendarProperty::Exdate)?;
        let changed: Vec<(usize, DateTime)> =
            self.overrides().into_iter().map(|i| Ok((i, self.original(i, start)?))).collect::<Result<_>>()?;
        let Some(last) = gone.iter().chain(changed.iter().map(|(_, d)| d)).max() else { return Ok(()) };
        let planned = self
            .planned(master, start, rule::day_after(*last))?
            .into_iter()
            .map(|d| key(d, start))
            .collect::<Result<std::collections::HashSet<_>>>()?;
        let mut kept = Vec::new();
        for d in gone {
            if planned.contains(&key(d, start)?) {
                kept.push(d);
            }
        }
        self.set_dates(master, &ICalendarProperty::Exdate, start, kept);
        let mut orphans = Vec::new();
        for (i, d) in changed {
            if !planned.contains(&key(d, start)?) {
                orphans.push(i);
            }
        }
        self.remove(&orphans);
        Ok(())
    }
}

/// How the occurrences move when the first one does: by whole days, and to
/// its new time of day.
struct Shift {
    from: DateTime,
    to: DateTime,
}

impl Shift {
    fn one(&self, d: DateTime) -> Result<DateTime> {
        let days = Span::new().days(days_between(self.from.date(), self.to.date()));
        let date = d.date().checked_add(days).map_err(|_| Error::InvalidDate)?;
        // An extra date at another time of day keeps that.
        let time = if d.time() == self.from.time() { self.to.time() } else { d.time() };
        Ok(date.to_datetime(time))
    }

    fn all(&self, dates: &[DateTime]) -> Result<Vec<DateTime>> {
        dates.iter().map(|d| self.one(*d)).collect()
    }
}

/// `own` with the parts that were as in the old series taken from the new.
fn merge(own: &Details, old: &Details, new: &Details) -> Details {
    let text = |own: &String, old: &String, new: &String| if own == old { new.clone() } else { own.clone() };
    let flag = |own: bool, old: bool, new: bool| if own == old { new } else { own };
    Details {
        title: text(&own.title, &old.title, &new.title),
        location: text(&own.location, &old.location, &new.location),
        notes: text(&own.notes, &old.notes, &new.notes),
        busy: flag(own.busy, old.busy, new.busy),
        private: flag(own.private, old.private, new.private),
    }
}
