---
title: "tiny-calendar: appointments, the team's dates, and phones in sync"
status: in-progress
created: 2026-12-26
started: 2026-12-26
done:
adrs: [78, 79, 89, 90, 91, 92, 93, 94, 95]
notes: >-
  K2 (we keep the appointments) decided with the user on 2026-12-26; the
  other decisions are proposals. Developed next to mail.md; the points
  where the two meet are listed under "Where it meets tiny-mail".
---

# Plan: tiny-calendar

## Goal

A calendar as people know it from other suites, and next to it the dates
the suite already holds.

- **Appointments:** day, week and month, repeating events, reminders,
  shared team calendars, invitations to people inside and outside.
- **On the phone:** the same calendar in the calendar app that is
  already there, both ways.
- **The suite's dates:** due tasks, due invoices, who is away and public
  holidays in the same view, without entering anything twice.
- **From outside:** other calendars count as busy time, and a public booking page
  that creates the contact.

Not planned: rooms and equipment, video calls of our own (the meeting
link of ADR 58 is used), address book sync, requesting and approving
vacation (that would belong in tiny-time).

## Where we are

- No app stores an appointment. There is no iCalendar code.
- Dates exist in three apps: `tasks.due_date` (tiny-projects),
  `invoices.due_date` (tiny-orders), `absences` (tiny-time). tiny-time
  also computes public holidays per German state.
- **Absences are readable only by the person and by those who may see
  pay data**, and they carry the kind (vacation, sick, …). A team view
  needs a new, narrower answer.
- Users have a time zone and a meeting link; `jiff` handles zones.
- Sign-in is by link or code only. Calendar apps on phones need a name
  and a password, and tiny-auth has none to give.
- `tiny-mail-core` reads and sends mail, but does nothing with calendar
  parts in it.

## The main question: who keeps the appointments?

| Option | For | Against |
|---|---|---|
| **A. We do**, and offer CalDAV to phones | Works for every org, with or without mail. One place for access rules, suite links and booking. | We write the server side of CalDAV. |
| B. The mail provider, we are a client, as with mail | Same shape as tiny-mail. | Orgs without such a provider have no calendar. Google wants OAuth, Microsoft has no CalDAV, so it means three protocols before the first appointment shows. Links and team access have to be kept beside it anyway. |
| C. Both from the start | Covers everyone. | Two-way sync with conflicts, before there is anything to use. |

**Decided on 2026-12-26: A.** Mail stays with a provider because delivery depends on
reputation and running servers (ADR 32). A calendar has no such problem:
it is a small database and one protocol. Existing calendars come in
later as busy times, and as a one-time import.

## Decisions (proposed, except K2)

| # | Decision | Why |
|---|---|---|
| K1 | **An app of its own, `tiny-calendar`** (port 3008; 3007 is tiny-mail), with contract and client crates. | It must work for orgs without mail, and its access rules differ from every other app's. |
| K2 | **Events are stored with us** (decided 2026-12-26). | See above. |
| K3 | **iCalendar is the data model.** Each event keeps its iCalendar source, next to columns for what we query. Properties we don't know survive an edit. | Phones store their own properties. An app that drops them damages other people's data. |
| K4 | **Times are kept as local time plus zone name**, all-day events as plain dates. | "Every Monday at 9" has to stay at 9 when the clocks change. UTC alone can't say that. |
| K5 | **Repeating events are expanded when read**, up to the end of the window asked for. Rules that repeat more than once a day are refused. Changing "only this one", "this and following" and "all" are supported from the start. | Stored copies of endless series go stale. A rule that repeats every second is an easy way to stall the server. |
| K6 | **Two kinds of calendar:** a personal one per person, and team calendars restricted to groups like any record (ADR 37). | |
| K7 | **In a personal calendar, colleagues see "busy" and nothing else** until the owner shares more (titles, or editing). That includes admins, as for mail (M6). An event can be marked private even in a shared calendar. | Doctor's appointments are in there. But without busy times nobody can find a slot. |
| K8 | **The suite's dates stay in their apps** and are read live, as the signed-in person, like the search (ADR 35). Each app answers one shared question: dates from–to. An app that is down is named, its dates are missing (ADR 6). | No copies, and no second set of access rules. |
| K9 | **Colleagues see that someone is away, never why.** tiny-time gets a new answer with person, date and half day, without kind and note. | Sick days are health data. |
| K10 | **App passwords in tiny-auth**, made by the person, named per device, shown once, stored as a hash, revocable, and **good for the calendar only**. | CalDAV clients can't use sign-in links. A password that opened the whole suite would undo ADR 17 and 59. Built as a second purpose of the device passwords that folder sync brought (ADR 83, 92). |
| K11 | **Invitations travel by mail as iCalendar** (iMIP), sent from the organiser's own tiny-mail account, or else from a tiny-crm mailbox they may use (ADR 43). With neither, colleagues can still be invited inside the suite and others get a file to send. | Answers come back to the sender's address, so it must be a mailbox the suite reads. |
| K12 | **MCP: read and create** (ADR 10), as the person, without sending invitations. Text from outside invitations is marked as such. | A stranger's invitation can hold instructions for an assistant, as in mail (M10). An event of one's own does little harm; a mail to others does. |
| K13 | **Reminders go out through tiny-auth**: a call for other apps (stack secret) that takes a user, a subject and a text, and mails that user. | Only tiny-auth has the SMTP settings. It looks up the address itself, so the call can't mail strangers. The backlog item "Email notifications" needs the same. |

## Where it meets tiny-mail

Neither app waits for the other. Each part is hidden while the other app
is not there.

| | tiny-mail | tiny-calendar |
|---|---|---|
| An invitation arrives | recognises the calendar part, shows accept, maybe, decline | stores the event, builds the answer |
| An answer arrives | hands over the calendar part only, not the mail | updates the attendee, if the sender is that attendee |
| We invite someone | sends the finished message from the person's account | builds the iCalendar part, decides on updates and cancellations |

Nothing enters a calendar by itself: an invitation is offered in the
mail and added when the person answers. That keeps invitation spam out.

The parsing goes into a library, **`tiny-ical`**, so that tiny-mail can
recognise an invitation without depending on the app.

## Libraries

**`calcard`** (Apache-2.0 or MIT) reads and writes the format and counts
out repeat rules; `rrule` is not needed. Tried on 2026-12-26, version
0.3.14 has faults that `tiny-ical` works around, with a test for each:

- **No window.** It takes a number of occurrences counted from the start
  of the series: with 1,000, a daily event from 2010 ends in 2012.
- **Clock changes.** A repeated time in the missing or the doubled hour
  comes back without a zone, one or two hours off.
- **The last occurrence is lost** when the rule ends in UTC, as Apple and
  Google write it.
- **Addresses get backslashes**, which breaks Apple's map points.
- A date without its type marking is written back as midnight.

So it counts in local time only, and zones, exceptions and the end of a
rule are ours, with `jiff`. `chrono` stays inside `tiny-ical`.

`dav-server` is built around files, and CalDAV needs few methods. Our own
handlers on axum are smaller, and were chosen in step 4 (ADR 92).

## Steps

Each step is useful alone.

1. **Calendar.** `tiny-ical`, the app, personal and team calendars,
   week, month and a list for phones, repeating events, reminders by
   mail, import of an `.ics` file. Details below.
2. **The suite's dates.** The shared "dates from–to" answer in
   tiny-projects, tiny-orders and tiny-time; layers to switch on and
   off; public holidays; an event linked to a contact, deal or project
   and shown there; events in the suite search. **Built on 2026-12-27**
   ([ADR 94](../adr/0094-suite-dates-and-links.md)).
3. **Feed.** A secret address to subscribe to, read-only, per calendar,
   stored as a hash and replaceable. Small, and enough for many. Google
   refreshes such feeds slowly, sometimes only once a day; we say so.
   **Built on 2026-12-27** ([ADR 91](../adr/0091-calendar-feeds.md)): an
   address per person and calendar, which shows what that person may see.
4. **Phones, both ways.** App passwords in tiny-auth, then CalDAV with
   sync tokens and discovery. Tested with iOS, macOS, Thunderbird and
   DAVx⁵ on Android. A setup page per device. **Built on 2026-12-27**
   ([ADR 92](../adr/0092-calendar-on-phones-caldav.md)); so far tried
   with iOS only, in the simulator.
5. **Invitations.** Colleagues inside the suite first, then by mail once
   tiny-mail can send (its step 3) or through a CRM mailbox. Free slots
   of several people side by side. **Built on 2026-12-27**
   ([ADR 93](../adr/0093-calendar-invitations.md)), with one mailbox of
   tiny-crm for everyone instead of each person's own (K11). Not tried
   with real mail programs yet.
6. **Existing calendars as busy time.** Subscribe to an address (no
   internal addresses, ADR 76), then Google and Microsoft with OAuth as
   integrations (ADR 58). **Built on 2026-12-27**
   ([ADR 95](../adr/0095-calendars-kept-elsewhere.md)): only hours are
   stored, and nothing is written back. Not tried with real accounts yet.
7. **Booking page.** Working hours, length, buffer, notice; a public
   page that offers free slots, creates the contact and the event, and
   mails both sides with the person's meeting link. Limits against abuse
   as for the contact form. Two people can't take the same slot.
   **Built on 2026-12-27** ([ADR 96](../adr/0096-booking-pages.md)): one
   page per person. Not tried with real mail programs yet.

After each step: UI review, translations, an ADR for what was settled.

## Step 1 in detail

Four parts, each ends with `scripts/ci.sh` passing.

**1a. `tiny-ical`** (library, no database, no network). **Built on
2026-12-26** ([ADR 78](../adr/0078-calendar-events-and-tiny-ical.md)).

- Read, write and change an event without losing what we don't know.
- `occurrences(event, from, to)` with the two corrections above; an
  error for rules we refuse.
- The three kinds of change to a series, as functions on iCalendar.
- Limits on input: size, number of events, occurrences per answer.
- Fixtures: files as Apple, Google, Outlook and Thunderbird write them
  (written by hand so far; real exports are to replace them), both
  clock changes, all-day events over a change, 29 February, a moved and
  a cancelled occurrence, one of them in the doubled hour.

**1b. The app without pages**: `tiny-calendar-api`, `-client`, and the
app with migrations, REST and access. **Built on 2026-12-26**
([ADR 79](../adr/0079-tiny-calendar-access-and-storage.md)).

| Table | Holds |
|---|---|
| `calendars` | name, colour, `kind` (`personal`, `team`), `owner_id`, `share` (`busy`, `read`, `edit`), a counter that rises with each change |
| `calendar_groups` | groups of a team calendar (ADR 37) |
| `events` | `calendar_id`, `uid` (unique per calendar), the iCalendar source, `etag`; for queries: title, start, end, zone, all-day, repeats until, private, busy or free |
| `event_changes` | what changed at which counter, deletions included |
| `job_leases` | as in ADR 70 |

- One row holds a series with its exceptions, as CalDAV wants it.
  `etag`, counter and `event_changes` are there from the start, because
  adding them for step 4 later would leave gaps in the history.
- Everyone gets a personal calendar on first use.
- All reads go through an `access::Reader`, with the test that refuses
  direct reads from `db`, as in tiny-projects. Its answer for a "busy"
  viewer is a type of its own **without** title, place or notes, so a
  page can't show them by mistake.
- Deleted events go to a trash for 30 days.
- MCP: list and create (K12).

**1c. Pages.** **Built on 2026-12-26**
([ADR 89](../adr/0089-calendar-pages.md)).

- Week and month, a list on phones, the form with the choice between
  the three kinds of change, calendars to switch on and off, sharing.
- Works without JavaScript: moving an event is a change in the form.
  Dragging can come later.
- Times in the person's zone; an event in another zone shows both.
- Import of an `.ics` file with a preview; the same file twice adds
  nothing (`uid`).
- With "all", the API takes the time of the first occurrence. A form
  opened on a later one has to move the series by the same amount.
- Moving an event to another calendar, which 1b doesn't offer.
- Entering the app everywhere (below), left out of 1b: a picker entry
  without a page helps nobody.

**1d. Reminders.** **Built on 2026-12-27**
([ADR 90](../adr/0090-calendar-reminders.md)): a table `reminders` (event,
person, minutes before, done until), the call in tiny-auth (K13), and the job in
tiny-calendar with a lease. A reminder is noted as sent before it is
mailed, so a crash loses one rather than sending it twice. One that is
over an hour late is dropped. A second call gives the job a person's role,
groups, language and time zone, so that access is decided anew for each
mail.

**Where a new app has to be entered** (from how tiny-time is):
workspace `Cargo.toml`, `docker-compose.yml`, `deploy/compose.prod.yml`
and the hostnames, `deploy/backup.sh`, `scripts/dev.sh`, icon and picker,
search, settings pages and commands, the third-party licence list, README
tables, ADR index.

**Done when** a team of two can share a calendar, a "busy" viewer finds
no title in any page, API or MCP answer, a weekly event survives both
clock changes, and a file exported from each of the four programs shows
the same dates as there.

## Risks

- **CalDAV clients differ**, and faults show as silent missing events.
  Hence real devices in step 4, not only a test client.
- **Repeating events are the hard part**: exceptions, "this and
  following", clock changes, clients that write odd rules. Collect real
  files as fixtures, as for mail.
- **We hold the only copy**, unlike with mail. Backups (ADR 27) cover
  it; deleted events also go to a trash for 30 days, since a phone can
  delete a whole calendar with one tap.
- **The public address of the booking page** is the first page in this
  app open to everyone. It shows free slots only, never why others are
  taken.
- **Someone leaves.** App passwords and feeds stop at once. Events in
  team calendars stay; an admin can hand over future events the person
  organised without reading the rest.

## Open questions

1. **What comes first after step 1?** Proposal: the order above. If
   customers ask for phones first, step 4 can come before 2 and 3.
2. **Is "busy" visible to all colleagues by default (K7)?** Proposal:
   yes for members, no for guests.
3. **Is import plus busy time enough for people who stay with Google or
   Outlook**, or do they need full two-way sync? Proposal: enough for
   now; ask the first customers.
