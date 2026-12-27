# 95. Calendars kept elsewhere are taken time, and only their hours are stored

- Status: accepted
- Date: 2026-12-27
- Plan: [calendar.md](../plans/calendar.md), step 6
- Extends: [ADR 58](0058-integrations-modules-consent-brevo.md),
  [ADR 76](0076-security-review-decisions.md) (no internal addresses),
  [ADR 79](0079-tiny-calendar-access-and-storage.md)
- Note: tested against stand-ins only. The test with real accounts at
  Google and Microsoft is open and may change details.

## Context

Many people have a second calendar: a private one, or the one they used
before. While the suite doesn't know it, colleagues find free times that
aren't free.

## Decision

- **Taken time, one way.** The hours show in the person's own calendar and
  wherever it says when they are busy: for colleagues, in the comparison
  of free times, in subscriptions of others. Nothing is written to the
  other calendar.
- **Only hours are stored,** from a month back to a year ahead. No title,
  place or guest reaches the database. The owner sees the name they gave
  the calendar, everyone else only that they are busy.
- **Two ways in:**
  - a secret address (iCalendar), which nearly every calendar has, read
    once an hour;
  - the person's own sign-in with Google or Microsoft, read every 15
    minutes. Each is an integration an admin switches on and sets up with
    an app of the organisation's own, as for mailboxes.
- **The smallest permission there is:** `calendar.freebusy` at Google,
  which gives hours only, and `Calendars.ReadBasic` at Microsoft, of which
  we ask for the hours alone. This covers the main calendar of the account.
- **Addresses and tokens are sealed** with `TINY_CALENDAR_SECRET_KEY`. The
  code for it moved from tiny-crm to `tiny_core::seal`. Without the key
  nothing can be connected; with stored values and another key the app
  refuses to start, like tiny-crm. The address is shown to nobody again,
  its owner included.
- **An address leads outside.** Only `https`, no address in the server's
  own network, checked anew after each redirect. Our own subscription
  addresses are refused: two people could keep each other busy for ever.
  For the same reason one's own subscription leaves these hours out.
- **When it can't be read,** the hours known so far still count, and the
  page says since when and what to do. Where a person has to act, it is
  tried only every 12 hours.
- **Account gone, calendars gone;** an integration that is switched off is
  neither read nor shown.

## Considered

- **Showing titles to the owner.** Useful, but the content of private
  calendars would then lie in the organisation's database and backups.
- **Two-way sync.** Needs write access, conflict rules and three
  protocols. The plan's question 3 stays open for the first customers.
- **Google's and Microsoft's push channels.** They need an address
  reachable from outside and renewing every few days.
- **Choosing among several calendars of an account.** Google's permission
  for hours doesn't list them. Others can be added by address.
- **One key for all apps.** An app would then be able to open what
  another has stored.
- **Revoking the permission at Google when a calendar is removed.** It
  would also end the sign-in of a mailbox that uses the same app. We
  delete the token; the person can revoke it at the provider.

## Consequences

- One more secret to generate and to back up. Installations without it
  work as before and say on the page why nothing can be connected.
- A new appointment elsewhere shows after up to 15 minutes, or an hour
  with an address; some providers write that file only every few hours.
- A file can't say which invitations its owner declined, so those count
  as taken if the provider leaves them in.
- An event we don't understand is missing from the taken time. The page
  says how many there are.
