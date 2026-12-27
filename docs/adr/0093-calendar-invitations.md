# 93. Invitations: guests beside the event, a copy with their yes

- Status: accepted
- Date: 2026-12-27
- Plan: [calendar.md](../plans/calendar.md), step 5
- Extends: [ADR 43](0043-invoices-by-email-via-crm-mailbox.md) (a mail can carry an
  invitation), [ADR 78](0078-calendar-events-and-tiny-ical.md),
  [ADR 79](0079-tiny-calendar-access-and-storage.md),
  [ADR 90](0090-calendar-reminders.md)

## Context

People arrange appointments with colleagues and with people outside. They
need to know who comes, and guests need to hear of changes. Outside the
suite, invitations travel by mail as iCalendar (iMIP).

## Decision

### Guests

- **Guests are rows of their own**, not `ATTENDEE` lines in the stored
  event. Names and addresses would otherwise reach every feed, phone and
  exported file. What guests get is written from a list of allowed
  properties, so nothing else of an event slips out.
- **Nothing enters a calendar by itself.** An invitation waits on
  `/invitations`. With "yes" or "maybe" the colleague gets a copy in their
  own calendar, under the same uid, which follows the event.
- **The copy isn't theirs to change.** They set their own reminders and
  alarms, also on a phone. Deleting it, there too, declines.
- **An answer is for the whole series.** Single occurrences are open
  (backlog).
- **Only members invite**, on events they may change, at most 50 guests.
  Whoever types a colleague's address invites the colleague. Inviting
  oneself, from a team calendar, is a yes. MCP invites nobody (K12).

### What guests hear

- **A new time asks again:** answers go back to open. A new place or
  title, or another end of a series, is only told. Other changes, such as
  the organiser's alarms, tell nobody.
- **Mail about changes waits a minute**, and changes in that time become
  one mail. Whoever answered in the suite before a mail went out doesn't
  get it.
- Deleting cancels, restoring tells again. Past events send nothing.
- **The organiser hears** when a colleague declines and of each answer
  from outside; the rest shows on the event.
- Mail that is refused is tried three times. If it may have gone out, it
  isn't sent again; the event shows that it failed.

### People outside

- **Mail goes out from one mailbox of tiny-crm**, which an admin chooses
  on `/settings`, not from the organiser's own as K11 had it. Answers then
  come back to a place the suite reads, and tiny-mail need not run.
- **They answer in their mail program or on a page** at a secret address
  (256 random bits). Looking at it changes nothing, since mail servers open
  links. It isn't cached, indexed or passed on, and ends with the
  invitation.
- **tiny-crm hands answers to tiny-calendar** before it looks for noise.
  They count if the sender is the guest, tiny-crm's mail server doesn't
  object to the sender (DMARC), and the answer is to the latest time. Any
  other mail becomes a ticket as before.
- **Without a mailbox** the organiser copies the address and sends it
  themself.
- Colleagues' addresses aren't in these mails, only the organiser's name.

### Free times

`/free` shows the calendars of up to eight people side by side for a day
and the times of that week that suit all, Monday to Friday from 8 to 18 in
the zone of the person looking. It reads through the same `Reader` as every
page, so whoever shares only taken times shows no more here.

## Considered

- **One event in several calendars** instead of copies: access, phones and
  alarms are all decided by calendar, and each would need an exception.
- **Each person's own mailbox** (tiny-mail): answers would land where the
  calendar can't read them until tiny-mail passes them on. It can be added.
- **CalDAV scheduling:** programs would send the mails themselves, each in
  its own way.

## Consequences

- An organiser's name goes to people outside together with the notes of
  the event; the form says so.
- A forged answer passes if the mail server states no verdict, as mailboxes
  without `TINY_MAIL_AUTHSERV_ID` do. It can set the answer of a guest whose
  address and event uid the sender knows, and nothing more.
- Tested against fakes of tiny-crm and tiny-auth. How Gmail, Outlook and
  Apple Mail show the invitation and answer it hasn't been tried (backlog).
- Invitations from others that arrive by mail aren't recognised yet; that
  is tiny-mail's part.
