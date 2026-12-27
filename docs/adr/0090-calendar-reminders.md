# 90. Reminders by mail: tiny-calendar decides, tiny-auth sends

- Status: accepted
- Date: 2026-12-27
- Plan: [calendar.md](../plans/calendar.md), step 1d
- Extends: [ADR 77](0077-tiny-mail-domain-assistant.md),
  [ADR 79](0079-tiny-calendar-access-and-storage.md)

## Context

A person wants a mail before an event. Only tiny-auth has the mail server
and the addresses. The job that finds what is due runs without anyone
being signed in, but it has to know what the person may read, in which
time zone they live and which language they read.

## Decision

- **Everyone sets their own reminder**, one per event and for all its
  occurrences, also on events they can only read. It isn't part of the
  event: it doesn't change the event's `etag`, others don't see it, and it
  isn't in the `.ics` file.
- **Two calls in tiny-auth, only with the stack secret.**
  `GET /api/v1/users/{id}` returns a person as their session does, with
  role, groups, language and time zone, without the meeting link.
  `POST /api/v1/user-notice` mails a plain text to a person by id. An app
  can't name an address, so it can't write to strangers.
- **Access is decided anew for each mail**, through the same
  `access::Reader` as for a page. Whoever lost access gets no mail, and no
  hint that there was one. The mail has title, time, place and a link, but
  not the notes.
- **Better none than two.** A reminder is noted as done before it is
  mailed. If tiny-auth answers that it couldn't send, the note is taken
  back and it is tried twice more, five minutes apart. If there is no
  answer, the mail may be on its way, and it isn't tried again. One that
  is over an hour late is dropped.
- **Times:** minutes and hours count back from the start. Whole days are
  days on the person's clock, so 9:00 stays 9:00 when the clocks change.
  All-day events count from 9:00 in the morning.
- **The job** looks every 30 seconds, one process at a time (ADR 70). It
  notes when each reminder is due next, at most a day ahead, and works it
  out anew when the event or the reminder changes. Without tiny-auth
  (development) it doesn't run.

## Considered

- **Sending from tiny-calendar:** a second place with the mail server's
  password, and with everyone's address.
- **Role, groups and language in the user directory** (`GET /api/v1/users`):
  every signed-in person can read that one.
- **Keeping role, groups and zone with the reminder:** they would be out of
  date exactly when it matters, after access was taken away.
- **A row per mail to send:** a series without an end has no last row, and
  each change of the event would have to rewrite them.
- **Alarms in the event** (`VALARM`): they belong to the event and would
  reach everyone who reads it. Phones set their own once they sync.

## Consequences

- The stack secret now also reads one person's role and groups. An app
  that has it could already read all data of the others (ADR 24).
- Someone who gets access back, or changes their time zone, may wait up to
  an hour or a day until the job notices.
- "Email notifications" for tasks and tickets (backlog) can use the same
  two calls.
