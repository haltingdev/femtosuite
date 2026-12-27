# 94. The suite's dates in the calendar, events linked with records, events in the search

- Status: accepted
- Date: 2026-12-27
- Plan: [calendar.md](../plans/calendar.md), step 2
- Extends: [ADR 35](0035-suite-search.md),
  [ADR 79](0079-tiny-calendar-access-and-storage.md),
  [ADR 89](0089-calendar-pages.md)
- Amends: [ADR 38](0038-tiny-time.md) (who learns of absences)

(Numbered 82 until 2026-12-27, when that number was taken twice; the
migration `0004_suite.sql` still says so.)

## Context

Due tasks and invoices, absences and public holidays belong in the week
next to the appointments, but they live in other apps, each with its own
rules about who sees what. An appointment is often about a contact, a deal
or a project, and people look for it there. The search didn't know events.

## Decision

- **One question to all: `GET /api/v1/dates?from=&to=&lang=`.** Shapes and
  checks are in `tiny_core::dates`. Both days are included, 400 at most.
  An answer has kind, date, title, whether it is half a day, and the path
  of the record. tiny-projects gives open tasks, tiny-orders issued
  invoices with an open amount, tiny-time public holidays and absences.
- **tiny-calendar asks live and as the person**, with their session, as the
  search does. It copies nothing and has no second set of rules. It asks
  only the apps whose dates are switched on, and takes from each only the
  kinds that are its own. An app that doesn't answer within 1.5 seconds is
  named above the days (ADR 6).
- **Colleagues learn that someone is away, never why.** Every member gets
  name, day and half day. The query in tiny-time doesn't read kind and
  note, so they can't slip out later. The rest stays with
  `time.pay.read`, and other apps, which come without a person, get no
  absences. This is no reading of pay data and isn't audited as such.
- **Public holidays are those of the person's state** from their pay model
  in tiny-time, as for their target hours. Without one, only the
  nationwide holidays show.
- **Four switches per person**, on until someone switches them off. Guests
  have only the one for tasks, since only tiny-projects lets them in.
- **An event is linked with contacts, deals and projects**, up to 20, as
  loose ids (ADR 5). A link belongs to the whole event and to both parts
  when a series is cut in two. Whoever may change the event may change its
  links. They aren't in the iCalendar source and don't change the `etag`.
- **Names are looked up as the reader.** A record that can't be found, or
  whose app is down, goes by its number. One in an app closed to the
  reader is left out.
- **"Events" on the page of the contact, deal or project** is a shared
  panel of tiny-ui that asks tiny-calendar as the reader. A link is part of
  the event's content, so a colleague who only sees "busy" doesn't learn
  of it, and neither does anyone else of a private event.
- **Events are in the search** by title, place, notes and what differs in
  single occurrences. The filter is in the query, not after it, so private
  events of others can't take up places in the answer. Each hit says when
  the event is on next.

## Considered

- **Copies of the dates in tiny-calendar:** quick to read, but every change
  in four apps would have to arrive, and access would be decided twice.
- **Kind of absence for the team lead:** they have it in tiny-time. The
  calendar is on screens others look at.
- **The organisation's state as a setting:** right for most, but wrong for
  whoever works elsewhere, and a second place next to the pay model.
- **Links in the iCalendar source** (`RELATED-TO`, `X-` lines): phones would
  carry customer numbers around, and an import could bring in made-up
  ones.
- **A link for a single occurrence:** rare, and hard to explain in the
  panel. The occurrence can be made an event of its own.

## Consequences

- An app with dates of its own needs the one answer and an entry in
  `suite::LAYERS` to show in the calendar.
- Tasks have no person they are assigned to, so everyone sees all tasks
  they may read. Once they have one, the switch should offer "mine".
- A record to link with is searched for (since 2026-12-27; before, the page
  asked for all contacts, deals and projects). The search of tiny-crm and
  tiny-projects answers, limited to those with its new `kinds`, so tickets
  and tasks don't take up places. A contact is found by its own name, mail
  address, phone, notes and tags, not by the name of its company.
- Events saved before this step get their text for the search once, at the
  first start with migration 0011, without counting as changed.
