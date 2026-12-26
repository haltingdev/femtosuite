# 78. The suite keeps appointments itself, as iCalendar, through tiny-ical

- Status: accepted
- Date: 2026-12-26
- Plan: [calendar.md](../plans/calendar.md), step 1a

## Context

The suite gets a calendar. With mail, the provider keeps the data and we
are a client. For appointments that would leave an org without such a
provider with no calendar, and would need three protocols (CalDAV,
Google, Microsoft) before the first one shows.

Phones are to sync with the calendar later. They store properties of
their own in an event and expect them back.

## Decision

- **We store the appointments.** Other calendars come in as busy times
  or by a one-time import.
- **iCalendar is what we store.** A series, its changed occurrences
  included, is one iCalendar text under one UID. Changes are made in that
  text, so what we don't know survives.
- **A library, `tiny-ical`**, holds everything about the format: reading
  files, when a series takes place, and changes to one occurrence, to
  one and all after it, or to all. No database, no network, no clock. The
  app and later tiny-mail use it.
- **`calcard` reads and writes the format and counts out the repeat
  rule**, in local time. The rest is ours, with `jiff`: zones, clock
  changes, the end of a rule, exceptions, extra dates. calcard 0.3.14 has
  no window for its occurrences, loses the zone of a time in the missing
  or doubled hour, loses the last occurrence when `UNTIL` is in UTC, and
  writes backslashes into addresses. Its types stay inside the library.
- **At most one occurrence a day.** Hourly rules and rules with several
  times a day are refused, by name, in a file as in the app.
- **An unknown zone is an error**, not a guess. Known are IANA and
  Windows names, and zones a file describes by yearly rules, as Outlook's
  "Customized Time Zone".
- **Input is limited**: 1 MB for a series, 10 MB for a file, 5,000
  exceptions, eight levels of nesting.

What a change to a series does:

- To one and all after it: the series ends the day before, and a new one
  with its own UID goes on. We don't write `RANGE=THISANDFUTURE`, which
  phones hardly support. A series that has it is shown, but not changed.
- To all: occurrences changed earlier keep what was changed in them and
  take over the rest. Where a new time or rule leaves no occurrence for
  them, they go.

## Considered

- **The provider keeps the appointments**, as with mail: see Context.
- **Events in columns, iCalendar only at the edge**: loses what other
  programs store.
- **The `rrule` crate**: counts out rules too, but doesn't read the format.
- **calcard's own expansion with zones**: the faults above are in it.

## Consequences

- We hold the only copy; backups matter more than for mail.
- An event several times a day needs several events.
- After an update of `calcard`, the tests show whether the ways around it
  are still needed.
- The files the tests read are written by hand after what Apple, Google,
  Outlook and Thunderbird write. Real exports should replace them before
  the import is offered.
