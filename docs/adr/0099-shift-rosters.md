# 99. Shift rosters: a draft for planners, a published week for the others

- Status: accepted
- Date: 2026-12-27
- Plan: [shift-roster.md](../plans/shift-roster.md), steps 1 to 5
- Extends: [ADR 38](0038-tiny-time.md),
  [ADR 94](0094-suite-dates-and-links.md),
  [ADR 97](0097-switching-apps-off.md)

## Context

Teams that work in shifts have to know who works when, and which shift
nobody has yet. tiny-time has the absences and the public holidays a
roster is planned around. tiny-auth can already mail one person for
another app (ADR 90).

## Decision

- **The roster is an area of tiny-time,** `time.roster`, with a switch of
  its own. While it is off there is no menu entry, no setting and no mail.
- **A capability of its own,** `time.roster.manage`, plans and publishes.
  Admins have it. Its holders may plan their own shifts, unlike with hours.
- **A shift** has a day, a start, an end, minutes of break, a position, a
  note, and a person or nobody. An end before the start is on the next
  day, and the shift counts for the day it starts on. Guests and people
  without an account can't be given one.
- **Positions** are one list of names. One that a shift has is only hidden
  when it is deleted, so that the shift keeps its name.
- **Draft and published week are stored apart.** Planners change the
  draft; everyone else reads the published copy, which publishing replaces
  as a whole. The difference between the two is what the planner sees
  marked, and it says who gets a mail. Ids don't count for it: a shift
  deleted and planned again the same way hasn't changed.
- **Nobody publishes what they haven't seen.** Every change raises the
  week's revision. Publishing names the revision that was read and is
  refused with 409 when it is another one.
- **People see their own shifts unless the settings say more.**
  `roster_for_everyone` (`time.settings.manage`, off at first) shows all
  members the whole published roster, open shifts included. Guests never
  see it. Of an absence the roster says that someone is away and never why,
  to planners too.
- **One mail per person whose shifts changed,** with all their shifts of
  that week, in their language. Whoever publishes gets none, and nobody
  does once the week is over. What has to be sent is stored with the
  publication, so a restart loses nothing; a job sends it within half a
  minute, under a lease (ADR 70), and tries for about a day.
- **Publishing is audited** as `time.roster_published`, with the week and
  the number of people told, not with their shifts.
- **A usual week** holds shifts by weekday, for a person or open. A week is
  filled from it or from an earlier week. Filling only adds: a person who
  already has a shift on a day keeps that day as it is, so filling twice
  changes nothing. Shifts on a public holiday, on a day when their person
  is away, or of someone without an account aren't planned but named, with
  the reason. The usual week has no link to weeks filled from it.
- **Warnings never block.** The draft is compared with absences, with other
  shifts of the same person and with the working-time rules of ADR 38,
  which now take spans of time, so that entries and shifts share them.
  Rest is measured in time that really passes, across midnight, the edge
  of the week and a change of the clock. Only planners see warnings.
- **Contracted hours stand next to planned ones, without pay,** and only
  for planners. Every absence lowers them the same way, so the number
  doesn't tell why someone is away. Without contracted hours, or while
  `time.pay` is off, only the planned hours show.
- **A published shift is a date of the suite** (ADR 94) of the kind
  `shift`, for its own person only. tiny-calendar shows it as the layer
  "My shifts", with the times in the title. The MCP tool `my_shifts` lists
  the same shifts. Both are gone while the area is off.
- **Taking over a shift is a form, not a booking.** One's week lists past
  published shifts on which no time is recorded. The form is filled in
  with the shift and a suggested break, and only saving it writes hours:
  one entry, or two around the break, both or none. What comes after a
  break past midnight belongs to the next day.
- **CSV and print show no more than the page.** The print view, meant for a
  notice board, leaves out hours, warnings, absences and dropped shifts.

## Consequences

- Planners can look at the draft and at what is published, and take a
  published week back by emptying it and publishing again.
- Renaming a position shows at once in published weeks, and nobody is
  mailed about it.
- An absence recorded later leaves the shift where it is, and the draft
  warns about it.
- A planned shift is no recorded work and never becomes hours by itself.
- Holders of `time.roster.manage` learn everyone's contracted weekly hours.
- The rules on young people, expectant mothers and collective agreements
  aren't checked. The page says so, because a week without warnings can
  still be unlawful.
- Rest before next Monday's shift is checked on the page of the next week.
- A night shift taken over with a break after midnight is two entries on
  two days. The working-time sheet, which goes by day, can then show too
  little rest between them.
