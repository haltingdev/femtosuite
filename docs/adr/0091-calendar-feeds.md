# 91. Subscribing to a calendar at a secret address

- Status: accepted
- Date: 2026-12-27
- Plan: [calendar.md](../plans/calendar.md), step 3
- Extends: [ADR 34](0034-tiny-wiki.md) (open prefixes),
  [ADR 68](0068-secrets-tokens-and-who-may-use-them.md),
  [ADR 79](0079-tiny-calendar-access-and-storage.md)

## Context

People want to see a calendar of the suite in the program they already
use. Every calendar program can fetch an iCalendar file from an address
again and again, but most can't sign in for that.

## Decision

- **An address belongs to one person and one calendar.**
  `/feed/{token}.ics` shows what that person may see in that calendar when
  it is fetched: tiny-auth is asked for their present role and groups, and
  the same `Reader` decides as for a page. So a feed ends with the account,
  and pauses while the calendar isn't shared with them or is in the trash.
- **Whoever sees a calendar can subscribe to it**, guests included. Events
  they may read are there from a year ago on, with their repeat rules.
  Everything else is taken time: one event per occurrence called "Busy",
  for a year back and a year ahead, without the event's uid and without a
  sign that some belong together.
- **The database keeps the token's SHA-256.** The address is shown once,
  when it is made. A new one replaces the old one, which stops working at
  once.
- **The token is the only key.** `/feed/` is an open prefix. An unknown
  address and one that has ended give the same 404. If tiny-auth can't be
  asked, the answer is 503 and never an empty calendar, so that programs
  keep what they have.
- **Read only.** The page says so, and that Google may take a day to fetch
  a change; nothing we send makes it faster. For the others the file asks
  for a fetch every hour. An `ETag` saves sending what hasn't changed.
- **Alarms in the events are left out.** They are those of whoever entered
  the event. Zones that only a file describes keep apart when two files use
  one name for different ones (`tiny_ical::write_feed`).
- **The page shows when the address was last fetched**, to about an hour,
  so that a forgotten or a leaked one can be noticed.
- **No MCP tool.** An address opens a calendar to whoever has it; an
  assistant should not make one or repeat it in a chat.

## Considered

- **One address per calendar, for all:** it would go on working for people
  who left, and nobody could end their own without ending everyone's.
- **An address for all calendars of a person:** programs show one colour and
  one switch per subscription.
- **Leaving out the private events in one's own feed:** then the phone
  lacks the very appointments one must not forget. The page says that they
  are included.
- **The suite's dates in the feed** (due tasks, absences): they are read
  with the person's session, which a feed doesn't have.

## Consequences

- An address in the wrong hands opens the calendar until it is replaced.
  The person sees only the time of the last fetch, not who fetched it.
- At the log level `debug`, requests are logged with their path and so with
  the token, as for share links of the wiki. A proxy that logs requests
  does the same.
- Google and Outlook on the web fetch from their own servers, so the
  calendar has to be reachable from the internet.
- Colleagues' busy times change their uid when they move. For a program
  that is one event gone and another one new.
