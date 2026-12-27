# 96. Booking pages: free times and nothing else, in the person's own calendar

- Status: accepted
- Date: 2026-12-27
- Plan: [calendar.md](../plans/calendar.md), step 7
- Extends: [ADR 59](0059-sign-in-hardening.md) (limits per client),
  [ADR 93](0093-calendar-invitations.md), [ADR 94](0094-suite-dates-and-links.md)

## Context

Finding a time with someone outside takes several mails. A page where they
choose one themself is the first in the calendar that is open to everyone:
it must not tell what people do, and it must not become a way to send mail
to strangers.

## Decision

### The page

- **One page per person, off until they switch it on,** at
  `/book/{slug}` with a name they choose. It belongs to members with a
  calendar of their own, and is gone when their account is.
- **It shows free times only.** Taken is what stands in the person's own
  calendar and isn't marked as free, the hours of calendars kept elsewhere
  (ADR 95), and days they are away or that are a public holiday. The page
  never says which of these it was. The place or meeting link shows only
  after booking.
- **One span of hours per day of the week.** A lunch break is a repeating
  event in the calendar, where colleagues see it too.
- **Days off come from tiny-time,** which answers the suite's apps with the
  days alone, holidays and absences in one list and without a reason
  (`GET /api/v1/days-off/{user}`). If tiny-time doesn't answer, the page
  works without them.
- The meeting link is copied from the person's profile when they first open
  the settings, since tiny-auth gives it to nobody but its owner.

### Booking

- **The appointment is an event with a guest who has accepted** (ADR 93).
  New times, cancellations, the mails and the page of the appointment are
  those of any invitation.
- **Two people can't take the same time.** Whether it is free is checked
  once more inside the transaction that writes the event, and SQLite lets
  one of these run at a time.
- **Cancelling frees the time and is final,** by page and by mail, since
  someone else may have it by then. The event stays, with the answer, until
  its owner deletes it.
- **The contact in tiny-crm is made afterwards,** with a few tries, so a
  booking doesn't need tiny-crm. A contact with that address is only linked
  and never changed, because nobody has checked whose address it is.

### Against abuse

- Per client, 60 requests a minute and 5 bookings an hour, counted in
  memory. Per page, 20 bookings a day. Per email address, 3 appointments
  ahead, with anyone here. And a field that only programs fill in.
- **The visitor's message goes to the page's owner only.** The mail to the
  address they gave carries nothing they wrote but their name, and a name
  with a web or email address in it is refused.
- What visitors write is data for a model that reads the calendar, not an
  instruction; the MCP server says so.

## Considered

- **Confirming the address by mail before the time is taken.** Safer
  against made-up bookings, but needs a mailbox and loses people halfway.
  The limits come first; this can be added.
- **A CAPTCHA.** Another company would see every visitor.
- **Pages for teams, several kinds of appointment, questions of one's
  own.** Left for when someone asks.
- **Deleting a cancelled event at once.** Its owner would lose what was
  noted on it, and the message.

## Consequences

- A cancelled appointment stays on its owner's page until they delete it,
  marked as free. Colleagues, the comparison of free times and
  subscriptions that show only busy time no longer count it. Its source
  isn't changed, so the owner's own phone still shows it as busy.
- Someone can fill a page with made-up names, up to 20 times a day. The
  owner can close it with one switch.
- A reverse proxy has to let `/book/` through without a sign-in of its own,
  and pass on the client's address, or all visitors share one limit.
- The mail with the confirmation needs the mailbox of ADR 93. Without it
  visitors see their appointment on its page only.
- The page can link to a privacy policy, whose address an admin enters.
  Writing one is up to the organisation.
