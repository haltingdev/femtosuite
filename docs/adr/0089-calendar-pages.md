# 89. The calendar's pages: one markup for grid and list, changes to a series, import

- Status: accepted
- Date: 2026-12-26
- Plan: [calendar.md](../plans/calendar.md), step 1c
- Extends: [ADR 79](0079-tiny-calendar-access-and-storage.md)

## Context

A calendar is the one page of the suite that is neither a list nor a form.
It has to work on a phone and without JavaScript, like the others, and it
must not become a second place where access is decided.

## Decision

- **One markup.** A week is seven days with their events in order. On a
  wide screen CSS places them on a grid of hours; on a phone the same
  HTML reads as a list. The server works out hours and lanes and hands
  them over as CSS variables. There is no calendar library.
- **The pages read through `access::Reader`**, like API and MCP, and the
  tests that look for hidden words ask the pages too. Taken time is shown
  without a link.
- **Which calendars show** is kept per person on the server. One's own and
  the team's are on, those of colleagues are off until switched on.
- **What changes for a whole series is what differs in the form** from
  the occurrence it was opened on. A new time moves the series by the same
  amount, and its weekdays with it. A field left alone keeps the value the
  series has, so opening a moved occurrence and correcting the place for
  all doesn't move the rest.
- **Moving to another calendar** takes the whole event. The old calendar
  notes it as deleted, the new one as added, which is what a phone in sync
  needs to hear.
- **Import in two steps.** The first shows what is new, what is there
  already and what can't be taken over, with the reason, and saves
  nothing. The second gets the same file again and reads it anew, so
  nothing is stored in between. An event is known by its `uid` within the
  calendar, and a known one is left alone. One in the trash is not known,
  so it can be imported again; restoring the old one is then refused.
- **Scripts only make the form shorter**: they hide what doesn't apply and
  let the end follow the start. Without them all fields show, and the
  server ignores the ones that don't apply.

## Considered

- **FullCalendar or a similar library:** dragging for free, but the page
  is empty without JavaScript, and it needs restyling and a JSON view of
  everything.
- **A separate list for phones:** two templates that drift apart.
- **An import that updates known events:** it would silently undo changes
  made here. A subscription, which follows its source, is a step of its
  own in the plan.

## Consequences

- Events can't be dragged yet. That can be added on top, since the form
  can already do what dragging would.
- The suite's search doesn't find events until step 2 of the plan.
