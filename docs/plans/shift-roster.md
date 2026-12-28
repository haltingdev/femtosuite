---
title: Shift rosters in tiny-time (who works when)
status: done
created: 2026-12-27
started: 2026-12-27
done: 2026-12-28
adrs: [99, 101]
notes:
---

# Plan: shift rosters in tiny-time

## Goal

A team that works in shifts plans its weeks in tiny-time: who works when,
where a shift is still open, and whether the plan fits absences, contracted
hours and the working-time law. When a week is ready it is published, and
everybody finds their shifts in the app, in the calendar and in a mail.

**Done means:** someone who plans for eight people gets next week out of the
usual week in a few minutes, sees every conflict before publishing, and
nobody has to ask when they work.

Not in scope:

- **Planning by itself.** The app warns, a person decides. There is no
  solver that fills a week.
- **Requesting and approving vacation.** The roster shows absences as they
  are recorded today.
- **Clocking in at a terminal**, and pay supplements for nights, Sundays
  and public holidays.

## Where we are

- **Absences** are per person and day, whole or half, and entered by
  admins. The reason is only for the person and for `time.pay.read`;
  colleagues may learn *that* someone is away (ADR 94).
- **Contracted hours, working days and the German state** are part of the
  pay model. Only a fixed salary has contracted hours; people paid by the
  hour have none.
- **The working-time checks** (`worktime.rs`) read time entries. Their rules
  can be used for planned shifts once they take spans of time instead of
  entries.
- **An entry has no break.** A break is the gap between two entries, so a
  shift with a break can't become one entry.
- **The suite's dates** (`GET /api/v1/dates`) belong to a day and have no
  time of day. tiny-calendar shows them next to the events and keeps no
  copy.
- **Mail to one person** can be sent through tiny-auth
  (`POST /api/v1/user-notice`), so tiny-time needs no mailbox.
- **Nobody plans yet.** The capabilities of tiny-time are approving hours,
  reading pay and changing the settings.

## Decisions

Agreed on 2026-12-27, with one change: D8 first proposed that everyone sees
the whole roster.

| # | Decision | Why |
|---|---|---|
| D1 | The roster is part of tiny-time, as the area `time.roster` with a switch of its own (ADR 97) | It needs absences, holidays and the working-time rules, which are all there. Teams without shifts never see it |
| D2 | A new capability `time.roster.manage`; admins have it. Who holds it may plan their own shifts too | Planning is neither approving hours nor reading pay. Unlike hours, a plan needs no second person |
| D3 | A shift has a day, a start, an end, the minutes of break, a position, a note, and a person or nobody. An end before the start is on the next day | Night shifts work, and a gap in the plan is visible as an open shift |
| D4 | Positions ("Bar", "Kitchen", "Branch North") are a list the planner keeps. Each has a name and nothing more | One list covers tasks and places for a small team. Separate rosters per team can come later without changing shifts |
| D5 | A usual week per person: shifts by weekday. A new week is filled from it or copied from another week. Days on which someone is away, and public holidays, stay empty and are listed | Most weeks look like the last one. What was left out has to be named, or it is overlooked |
| D6 | The week being planned and the published week are stored separately. Publishing replaces the published week as a whole | People never see half a change, and the difference between the two says who has to be told |
| D7 | On publishing, everyone whose shifts changed gets one mail with their shifts of that week | No mail for those whose week stayed the same |
| D8 | Members see their own published shifts. A setting shows them the whole published roster. Guests see nothing. Of an absence people see only that someone is away | Whether colleagues may see each other's shifts is for the org to decide, and the careful answer is the default |
| D9 | Problems are warnings and never block: absence, two shifts at once, more than 10 hours, too short a break, less than 11 hours of rest, Sunday, public holiday, more or less than the contracted hours | As in ADR 38, the law has exceptions the app can't see |
| D10 | The planner sees contracted hours next to planned ones, but no pay. Where there are no contracted hours, or `time.pay` is off, only the planned hours are shown | The comparison is needed for planning, the salary isn't |
| D11 | An absence recorded later doesn't remove a shift. The roster marks it until the planner decides | Otherwise a gap would arise that nobody notices |
| D12 | A shift is never turned into hours by itself. On their week, people can take over a past shift, check it and save it | What has to be recorded is the time that was worked |

## How it looks

- **Roster** (`/roster`, in the group "Overviews"): a week, people as rows
  and days as columns, open shifts as the first row. Holidays and absences
  are in the cells. The planner opens a cell to add or change a shift, and
  sees hours and warnings at the end of the row.
- **On a phone** the week becomes a list by day. One's own shifts come
  first.
- **For everyone else** the same page without editing: their own published
  shifts as a list by day, or the whole published roster if the settings
  say so. A week that isn't published yet says so.
- **The usual week** is edited on a page of its own, with the same grid
  without dates.
- **tiny-calendar** gets the layer "My shifts", with the time in the title.

## Steps

Each step ends with green checks and works by itself.

1. **Plan a week.** Migration, positions, shifts, open shifts, the grid for
   planners, capability and switch, REST API. Everything is a draft that
   only planners see. ADR. *Done 2026-12-27 (ADR 99).*
2. **Publish.** The published week, what changed since, the view for
   everyone, one mail per person. *Done 2026-12-27 (ADR 99).*
3. **Usual week.** Shifts by weekday and person, filling and copying weeks,
   with a list of what was left out. *Done 2026-12-27 (ADR 99).*
4. **Warnings.** The working-time rules on planned shifts, absences,
   contracted hours. *Done 2026-12-27 (ADR 99).*
5. **In the rest of the suite.** The layer in tiny-calendar, taking over a
   shift into one's hours, an MCP tool for one's own shifts, CSV and a
   print view for the notice board. *Done 2026-12-27 (ADR 99).*
6. **Later, if wanted.** People take open shifts and swap with each other,
   with the planner's consent. *Done 2026-12-28 (ADR 101).*

## Questions

Answered on 2026-12-27: only their own by default, and a setting for the
whole roster (1); the other two as proposed.

1. **May everyone see the whole roster?** Proposed: yes (D8). The
   alternative is that people see only their own shifts.
2. **Is one roster with positions enough?** Proposed: yes (D4). Separate
   rosters per team would need their own planners and their own publishing.
3. **Swapping shifts** is proposed for later (step 6), because it needs
   rules on who agrees, and planning works without it.

## Risks

- **The grid on a phone** is the hardest part of the interface. That is why
  it becomes a list there instead of a table that scrolls sideways.
- **Two people planning the same week** could overwrite each other. A shift
  is saved on its own, and publishing refuses when the week changed since
  the page was opened.
- **A shift past midnight** belongs to the day it starts on, in the weekly
  hours too, while rest is measured from its real end. Tests cover this,
  also for the days the clock changes.
- **Employment law the app doesn't check:** young people, pregnancy,
  collective agreements and how early a roster has to be announced. The
  page must not suggest that a week without warnings is lawful.
