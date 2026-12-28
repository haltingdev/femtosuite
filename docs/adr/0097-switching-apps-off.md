# 97. An admin switches off the apps the org doesn't use

- Status: accepted
- Date: 2026-12-27
- Plan: [switch-apps.md](../plans/switch-apps.md), steps 1 to 5
- Amends: [ADR 11](0011-app-picker-lists-only-available-apps.md) (the
  setting it announced)
- Extends: [ADR 6](0006-graceful-degradation-hide-dependent-ui.md),
  [ADR 37](0037-groups-capabilities-guests.md),
  [ADR 51](0051-org-settings-and-app-settings.md)
- Note: rclone (ADR 84) was tried against tiny-files while it was off. It
  stops, deletes nothing, and carries on afterwards. Calendar programs
  (ADR 92) and subscribed calendars haven't been tried.

## Context

Not every org needs every app. Until now only the operator could leave
one out, by not deploying it; an admin could not. Integrations (ADR 58)
already had a way for such a setting: ids in code, switched in tiny-auth,
sent with the org settings and read by every app once a minute.

## Decision

### The switch

- **One switch per app and org,** at `/admin/apps` in tiny-auth or
  `PUT /api/v1/org/features/{id}`, for an admin's own session only. The
  stack secret can't do it. Every change is a `settings.changed` audit
  event with the key `features.<id>`.
- **Only what is off is stored** (table `switched_off`). An app that a
  release brings along is on without a migration.
- **The list and the needs are in code** (`tiny_core::features`).
  tiny-orders needs tiny-crm for its recipients, tiny-books needs
  tiny-files for its originals (ADR 85). Apps that need each other change
  together, after the page has named them; the API answers 409 unless
  `with_related` is set. tiny-auth can't be switched off.

### What off means

- **The app answers 404** for pages, REST, MCP and public pages, through
  one middleware (`tiny_ui::features_mw`) around all of its routes. People
  get a short page. The health check and static files go on, because
  containers are watched by the health check.
- **Programs that keep a copy or a queue get 503** with `Retry-After`:
  calendar programs, folder sync, subscribed calendars and shops that
  deliver orders. They could take 404 for "deleted".
- **The other apps leave it out,** as if it weren't deployed (ADR 6), but
  don't call it a fault. `config::visible_apps()` is the list to show to
  people. `suite_apps()` stays for addresses and allowed origins, and a
  test wants a reason for each file that uses it.
- **Data stays.** Trash and retention periods keep running, so that
  switching off is no way to keep personal data longer.
- **Capabilities of the app are left out of the session,** and the grants
  stay with the group.

### Areas within an app

- **An area has a switch of its own,** in the same table and with the same
  call: `crm.deals`, `crm.tickets`, `orders.sources`, `orders.quotes`,
  `orders.recurring`, `orders.bank`, `time.pay`, `calendar.booking`,
  `books.bank` (ADR 98) and `books.billing` (ADR 102). It is off whenever
  its app is, and keeps its own switch meanwhile. No app needs an area to work.
- **The registry names its paths** (`tiny_core::features::AREAS`), and the
  same middleware answers for them, at the root and below `/web` and
  `/api/v1`. A test compares the registry with the routes of the app, so
  that a new route for deals can't be forgotten.
- **What a path can't cover asks for itself:** menu entries, panels,
  figures, search kinds, commands, tags, and MCP tools, which are neither
  listed nor callable.
- **Other apps keep their link to a record** and don't show it. A form
  sends it along in a hidden field, and an accepted quote leaves its deal
  as it is.
- **Without tickets, no mail is fetched,** neither by the job nor by hand,
  since nobody would see it. The mailboxes stay, because invoices and
  invitations are sent from them. Answers to an invitation by mail go
  unnoticed until tickets are on again; the link in it still works.
- **What was made with an area stays.** Invoices from an order, a quote or
  a series are invoices like any other and only lose the link to it.
  Payments that were matched stay recorded, and new ones are recorded by
  hand. A booked appointment stays, with its link for the visitor.
- **Absences are no part of `time.pay`.** The calendar and the booking
  pages need them, so they have a page of their own, `/absences`, with
  each person's own days for them and everyone's for `time.pay.read`. The
  working days and the state still come from the stored pay model, and
  from Monday to Friday without one. Closed months stay locked, and can
  only be reopened with the area on.
- **`calendar.booking` doesn't need tiny-crm:** a page takes appointments
  without it, as ADR 96 has it.

### A new org

`TINY_SWITCHED_OFF` names the apps and areas a new org starts without.
tiny-auth reads it at a start while there is no account yet, stores it as
if an admin had chosen it, and ignores it from then on. Apps that need one
of them go along, and unknown ids are logged and skipped. Without it
everything is on.

### Jobs

Jobs that bring in or create something pause: fetching mail, recurring
invoices, reminders, calendars kept elsewhere, the Brevo sync and domain
checks. What someone has already sent still goes out, and so do the notes
that an email address ends, since the addresses themselves keep working. With tiny-crm off, the calendar's mails to people outside
count as not sent, and the contact of a booking is made up for later.

### Not knowing

Everything counts as on until an app has read the org settings. Pausing
jobs are the exception and wait for them, so that a restart doesn't fetch
mail for an app that is off. This is about clutter and not about access:
rights are checked as before, and a change takes up to a minute to arrive.

## Considered

- **Only an environment variable.** An admin couldn't change anything.
- **Asking the first admin what they want to use.** The page with the
  switches says the same without another step before the first sign-in is
  done.
- **Letting the health check fail.** Every other app would hide it with no
  further change, but containers would be restarted.
- **Taking capabilities away instead.** Much of the reading needs none, and
  admins have all.
- **Stopping the process.** It couldn't be back within a minute.

## Consequences

- A new app needs an entry in `tiny_core::features::FEATURES` and the gate
  in its router; tests fail without the first, and each app has a test for
  the second.
- **Switching off is part of every new app** and not a later step: it gets
  its switch from the start, and so does every part that not everyone
  needs (CLAUDE.md, README "Adding an app").
- A new area needs an entry in `AREAS`, its texts, and a look at every page
  that mentions it, in all apps.
- With tiny-projects off, hours that are booked on projects can't be billed
  or reported by customer until it is on again.
- After a long pause all mail since then arrives at once.
- An app that is off uses as much memory as before.
