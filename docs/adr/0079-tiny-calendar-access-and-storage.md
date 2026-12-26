# 79. tiny-calendar: who sees what, and how events are stored

- Status: accepted
- Date: 2026-12-26
- Plan: [calendar.md](../plans/calendar.md), step 1b
- Extends: [ADR 37](0037-groups-capabilities-guests.md), [ADR 78](0078-calendar-events-and-tiny-ical.md)

## Context

The suite keeps appointments itself (ADR 78). The app around them needs
access rules other apps don't have: a colleague has to see that a time is
taken, and must not learn why. Phones will sync later, and what they need
can't be added to a history afterwards.

## Decision

- **A new app, `tiny-calendar`** (port 3008), with contract and client
  crates. For now it has a REST API and MCP, no pages. Until it has them
  it is not in the app picker and not in the container files.
- **A personal calendar** is made on a person's first visit. Its owner
  shares it as `busy` (the default), `read` or `edit`. **Admins get no
  more than any colleague**; this deviates from ADR 37, where they see
  every record. Guests get nothing from it and have none.
- **A team calendar** is a record as in ADR 37: open to members, or
  restricted to groups, whose guests then see it too. Whoever sees it
  may change its events. Whoever made it, and admins, rename, share and
  delete it.
- **A private event** is taken time for everyone but the owner of the
  calendar and whoever entered it. Only those two can make it private.
  In a series, one private occurrence hides the whole series: the event
  is one text, and handing out a part of it is how a title slips
  through.
- **Taken time is a type of its own** (`BusyEntry`) with no field for a
  title, place, zone or event id. An event someone may not read is a 404.
  A test asks every read path, MCP included, for the hidden words.
- **One row is one series**, exceptions included, as iCalendar text.
  Columns next to it are copies to query by. The window is kept in UTC and
  searched a day wider, since whole days depend on the reader's zone.
- **Each change is one transaction** that reads, checks, writes, gives the
  event a new `etag` and counts up its calendar. `event_changes` keeps the
  last change of each event, deletions included. A caller may send the
  `etag` it read; if it no longer fits, the answer is 409.
- **Times in the API are local time plus zone**, whole days end on their
  last day (iCalendar: the day after). What a change leaves as it was is
  taken over from the event, so a zone only its file describes survives.
- **The trash** keeps deleted events and team calendars for 30 days.
  Single occurrences are not in it.
- **MCP reads and adds** (ADR 10). It notifies nobody.

## Considered

- **Admins see everything, as elsewhere:** a doctor's appointment is not
  a business record. Someone else's calendar can't be repaired by an
  admin; the owner can.
- **A capability for team calendars:** nobody asked for one, and projects
  don't have one either.
- **Rows for each occurrence:** see K5 in the plan.

## Consequences

- The personal calendar of someone who left stays, as busy time, until
  handing over is built (plan, risks).
- Another app acting with the stack secret sees personal calendars as
  colleagues do. To read more it has to ask as the person.
