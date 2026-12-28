---
title: Switch apps and areas on and off (per org)
status: in-progress
created: 2026-12-27
started: 2026-12-27
done:
adrs: [97]
notes: built, ADR 97; only calendar programs still have to be tried against an app that is off
---

# Plan: switch apps and areas on and off

## Goal

Not everyone needs everything. A freelancer who writes invoices and
records hours should not walk past tickets, deals, a wiki and shop
imports. An admin switches off what the org doesn't use, whole apps and
areas within an app, and the suite looks as if it had never been there.
Switching it on again brings everything back, with its data.

**Done means:** an org that uses only contacts, invoices and hours sees
only those, in every app, in search, in the command bar and over MCP, and
no page mentions the rest.

Not in scope:

- **Hiding things per person.** Who may see what is a matter of groups
  and capabilities (ADR 37). See question 1.
- **Saving memory** by not starting an app that is off. See S11.
- **Deleting an app's data.** Switching off never deletes.

## Where we are

- **An app that isn't deployed is already hidden.** The app picker,
  search, the command bar and the panels ask `/api/v1/health` first
  (`tiny_core::availability`, ADR 6 and 11). ADR 11 already says that an
  explicit setting would come later and filter the registry in addition.
  Today only the operator can leave an app out, not an admin, and the
  planned `tiny-suite` will run all apps in one process
  ([instance-readiness.md](instance-readiness.md)).
- **Areas can't be switched off at all.** The closest thing is time's
  "approval required" setting and the mailboxes, which do nothing until
  one is set up.
- **The way for the setting exists.** Integrations (ADR 58) are ids in
  code, switched by admins in tiny-auth, sent with `GET /api/v1/org` and
  read by every app every 60 s into `tiny_core::org` (ADR 51).
- **There is no single place that knows every request.** `auth_mw` lets
  public pages through early, and the folder sync of tiny-files is merged
  outside it.
- **`suite_apps()` has two kinds of callers.** Some show apps to people
  (picker, search, commands, panels). Others use the list for security
  or addresses: allowed origins (`tiny_core::security`), MCP host names,
  redirects after sign-in, an app's own public URL. Those must keep the
  full list.

## What depends on what

Read from the code. This decides which switches are safe on their own.

| Off | Effect on the others | Proposed rule |
|---|---|---|
| tiny-crm | tiny-orders can't resolve recipients: an invoice or quote for a company or contact can't be issued. | **tiny-orders needs tiny-crm** |
| tiny-crm | tiny-calendar sends invitations and booking mails through a CRM mailbox and creates contacts for bookings. tiny-mail connects shared addresses to the CRM. | Allowed, with a warning; booking pages need tiny-crm |
| tiny-files | tiny-books refuses to take in or check a receipt without the original (ADR 85). | **tiny-books needs tiny-files** |
| tiny-files | Attachment panels disappear from records. | Allowed, with a warning |
| tiny-time | No hours to bill, no absences or public holidays in the calendar, booking pages don't know days off. | Allowed, with a warning |
| tiny-projects | No projects on time entries, receipts and deals; no due tasks in the calendar. | Allowed, with a warning |
| tiny-wiki, tiny-mail, tiny-calendar, tiny-orders, tiny-books | Panels and links to them disappear. | Allowed |
| tiny-auth | Nobody could sign in. | **Can't be switched off** |

So the freelancer above keeps tiny-crm, but only as an address book,
with deals and tickets off. That is why the areas matter as much as the
apps.

## Decisions

Agreed for step 1 as proposed.

| # | Decision | Why |
|---|---|---|
| S1 | **One switch per org**, changed by admins, kept in tiny-auth and sent with the org settings. | The path of ADR 51 and 58; no new service, no new polling. |
| S2 | **A registry in code**, `tiny_core::features`: id (`books`, `crm.deals`), path prefixes, what it needs, what gets lost without it. Ids are English and permanent. | One list for the gate, the admin page and the tests. |
| S3 | **Only what is off is stored** (table `switched_off`: id, when, by whom). Everything else is on. | A new app or area appears after an update without a migration. Integrations are the other way round because they are extras. |
| S4 | **Needs are enforced.** tiny-crm can't go off while tiny-orders is on. The page names what stands in the way and offers to switch both off together. Switching tiny-orders on also switches on what it needs, after saying so. | A half-working app is worse than a clear sentence. |
| S5 | **Off means 404**, for pages, REST, MCP and calls of other apps, including public pages (share links, booking pages, invitations). Browsers get a short page that says the area is switched off, with a link for admins. `/api/v1/health` and `/static/` keep working. | Same as for a record one may not see. Health must stay 200, or container checks would restart the app. |
| S6 | **Sync programs get 503, not 404** (`/dav/`, `/remote.php/`, `/feed/`). | A program could take 404 for "deleted" and clear its copy. 503 says "later". To be tried with the programs we test with (ADR 84, 92). |
| S7 | **Data stays**, retention and trash periods keep running, exports still contain it. | Switching off must not become a way to keep personal data longer. |
| S8 | **Jobs that bring in or create something new pause; what a person already sent still goes out.** Table below. | Nobody would see what comes in, but a mail someone sent must not wait for months. |
| S9 | **Capabilities of what is off are left out of the session** and shown greyed out on the group page. Grants stay stored. | They work again at once after switching on. Admins pass every check, so the gate (S5) and not the capability is what closes an area. |
| S10 | **Unknown means on.** If an app has never reached tiny-auth since its start, everything is on, but pausing jobs wait for the first answer. | This is tidiness, not access control. A restart must not hide the suite, and must not fetch mail that is meant to be off. |
| S11 | **An app that is off keeps running.** | It can come back within a minute. Not starting it in `tiny-suite`, once that exists, is a later optimisation. |

It takes up to 60 s until every app has noticed, as with other org
settings (ADR 51). The admin page says so.

**S5 and S10 make this no security boundary.** For a minute, or after a
failed start, something can still answer; rights are checked as always.

### Jobs

| Job | While off |
|---|---|
| Fetching mail (tiny-crm; also with only `crm.tickets` off) | pauses; mail stays on the server and arrives after switching on |
| Ticket replies and other mail in the outbox | keeps sending what is there |
| Recurring invoices | pauses; missed drafts are made up afterwards, and a person checks them anyway |
| Event reminders | pauses; one more than an hour late isn't sent (ADR 90) |
| Invitations and booking mails waiting to go out | keeps sending what is there; with tiny-crm off they can't leave, and are given up rather than sent much later |
| Busy times from outside calendars, Brevo sync, domain checks | pauses |
| Trash, dismissed inbox mail, raw mail housekeeping | keeps running |

The inbox clean-up sits in the same loop as fetching
(`tiny-crm/src/mail/fetch.rs`), so the pause goes around `poll_all`
only.

### Which areas

An area is worth a switch when a whole group of customers doesn't need
it, it has its own menu entry, and the rest works without it.

| Id | Menu and pages | Notes |
|---|---|---|
| `crm.deals` | `/deals` | Quotes keep their link to a deal; the link is hidden. |
| `crm.tickets` | `/tickets`, `/inbox`, ticket categories | Mailboxes stay, since invoices and invitations are sent from them. With fetching paused, answers to invitations by mail aren't noticed; the link in the invitation still works. |
| `orders.sources` | `/orders`, `/sources` | Shop imports. Invoices of imported orders stay. |
| `orders.quotes` | `/quotes` | |
| `orders.recurring` | `/recurring` | |
| `orders.bank` | `/bank` | Payments by hand stay. |
| `time.pay` | pay models, overtime, monthly statements | Absences must stay, because the calendar and booking pages use them, but today they are entered on the same page (`/team`). Closed months stay locked. |
| `time.roster` | `/roster` | Added with ADR 99. Absences and working hours stay. |
| `calendar.booking` | `/booking`, `/book/…` | Needs tiny-crm. |
| `books.bank` | `/bank` | Added with ADR 98. Payments by hand stay. |
| `books.billing` | `/billing` | Added with ADR 102. Lines on invoices stay. Also hidden while tiny-orders is off. |

Not areas: time's approval (a setting already), outside calendars and
Brevo (integrations already), contacts and invoices (their app makes no
sense without them), sharing wiki pages (a rule about access, not about
clutter).

## How it works

1. **Registry and state.** `tiny_core::features` holds the list and
   answers `on("crm.deals")`; an area is off when its app is off.
   `OrgSettings` gets `switched_off: Vec<String>`, with a serde default,
   so old and new versions understand each other. Ids a release doesn't
   know are ignored.
2. **The gate** is one middleware, `features_mw("crm")`, mounted as the
   outermost layer that decides about access in every app, so it also
   covers public pages and sync routes. It compares the path with the
   prefixes of the app's areas (`/deals`, `/web/deals`, `/api/v1/deals`).
   It gets the state handed in instead of reading the global one, because
   tests of one process run side by side.
3. **`visible_apps()`** next to `suite_apps()`: only apps that are on.
   Picker, search, command bar, panels, calendar layers and the settings
   overview use it. Origins, MCP hosts, redirects and own URLs keep
   `suite_apps()`. An app that is off must not appear under "couldn't be
   asked" in search or in the calendar.
4. **What a path can't cover** needs a check by hand, per area: menu
   entry, dashboard figures, search kinds, commands, MCP tools (left out
   of the list and refused when called), panels in other apps, dates for
   the calendar, fields in forms. Forms keep existing links in hidden
   inputs, as they do when an app is down (ADR 6).
5. **The page** is a new tab "Apps" under `/admin` in tiny-auth, built
   like "Integrations": every app with its areas below it, what each is
   for, and a switch. Before switching off it says what will be missing.
   An app that isn't deployed is shown as such, without a switch.
   REST: `PUT /api/v1/org/features/{id}`, admins only, not with the stack
   secret. Audit event `settings.changed` with key `features.<id>`.

## Alternatives

- **Environment variable only** (`TINY_APPS=crm,time`): simple, but only
  the operator could change it, and the point is that an admin can.
- **Each app keeps its own switches** on its settings page: other apps
  would have to ask each one, and there would be no page with everything.
- **Withdraw capabilities instead of a switch**: reading contacts, deals
  or the wiki needs no capability today, and admins have all of them.
- **Let the health check fail** when an app is off: every caller would
  hide it with no further change, but containers would be restarted, and
  "off" would look like a fault.
- **Presets only** ("freelancer", "agency"): good as a start, but someone
  always needs one thing more. They can come on top (step 4).

## Steps

Each step can be released on its own.

1. **Whole apps.** *Built on 2026-12-27, see "What came out differently".*
   Registry, table and migration in tiny-auth, org
   settings, gate in all apps, `visible_apps()`, pausing jobs, needs,
   capabilities, "Apps" tab in German and English. ADR. Tests:
   - every app: off gives 404 on a page, REST and MCP, 503 on sync
     routes, and 200 on health;
   - every caller of `suite_apps()` is sorted into one of the two kinds;
   - a needed app can't be switched off alone;
   - off and on again loses nothing.
2. **Areas of tiny-crm**: deals and tickets. *Built on 2026-12-27, see
   "What came out differently".* They have the most ties to
   other apps, so they show whether the registry is right. A test checks
   that every prefix in the registry belongs to a real route.
3. **Areas of tiny-orders, tiny-time and tiny-calendar.** *Built on
   2026-12-27.* For `time.pay`,
   absences first get a place of their own.
4. **The start of a new org.** *Built on 2026-12-27.* `TINY_SWITCHED_OFF` as a first-start
   default, like `TINY_ORG_NAME`, so a host can start with a selection,
   and perhaps a question to the first admin ("What do you want to use?").
5. **Try it in the browser.** *Done on 2026-12-27, except for calendar
   programs.* With the freelancer's selection, on a phone
   too, and with real sync programs for S6.

The Homespace (backlog) then shows only widgets of what is on, through
the same `on(…)`.

## What came out differently (step 1)

- **The gate reads the global state** instead of getting it handed in.
  Each app has one test for it in a test binary of its own.
- **Checkboxes on the group page stay usable** and the app is marked as
  switched off, because a disabled checkbox isn't sent and saving the group
  would have dropped the grant.
- **An app that doesn't answer keeps its switch** and is marked. Whether it
  isn't deployed or is just down can't be told apart.
- **Shops that deliver orders get 503** as well, so that they try again.
- **tiny-mail still tells people when their address ends,** because the
  addresses work on. Only the domain checks pause.
- **Real sync programs** (S6) were only tried in step 5.

## What came out differently (step 2)

- **Fetching a mailbox by hand is refused** as well while tickets are off,
  not only paused in the job.
- **Areas of an app that is off aren't listed** on the admin page. They
  keep their switch, and the page shows them again with the app.
- **The mailbox pages say what they are for without tickets** (sending),
  and the fields that only matter for incoming mail are hidden but keep
  their values.
- **Figures of an area that is off are zero** in `/api/v1/stats` instead of
  missing, so that the shape of the answer stays.
- **Some admin texts still name deals and tickets:** the capability
  "Manage ticket categories and tags", what Brevo never gets, and what
  happens to tickets when a mailbox is deleted. They describe data that is
  still there.

## What came out differently (steps 3 and 4)

- **`calendar.booking` doesn't need tiny-crm.** ADR 96 made booking pages
  work without it; only the mail and the contact are missing then.
- **Absences are a page of their own for everyone,** not only for admins:
  people see their own days there, which was only possible over the API.
- **The dashboard of tiny-orders shows the latest invoices** when there are
  no orders to show.
- **Orders of a contact are an empty list** over the API instead of 404,
  because tiny-crm asks for them along with the invoices.
- **The first admin isn't asked** what they want to use. `TINY_SWITCHED_OFF`
  sets the start, and Admin → Apps shows the same choice at any time.

## What trying it showed (step 5)

- **The freelancer's selection works** on a desktop and a phone, from a new
  org with `TINY_SWITCHED_OFF`: contacts, quotes, invoices and hours are
  there, and no page that was looked at mentioned the rest.
- **The menu of tiny-time had become too wide** with the absences. The
  month, the working time and the absences are now in a group,
  "Overviews".
- **rclone** gets 503, stops with an error and deletes nothing on either
  side. A file added and one deleted on the computer meanwhile arrived
  after switching on, with no resync.
- **Still open:** calendar programs and subscribed calendars, see the
  backlog.

## Risks

- **A forgotten place** still shows something that is off. The gate makes
  it a dead link and not a leak. Step 2 should end with a search for
  every mention of deals and tickets in templates.
- **More combinations to test.** Each area is tested off by itself, plus
  the freelancer's selection, not every combination.
- **Mail after a long pause:** everything since then arrives at once.
  The page says so before switching on.

## Open questions

1. **Per org only?** Proposed: yes. If single people also want a shorter
   menu, hiding apps in the picker could be a personal setting later; it
   would change nothing about access.
2. **Is the list of areas right?** Proposed: the eight above, with deals
   and tickets first.
3. **What does a new org start with?** Proposed: everything on, until
   step 4.
4. **May tiny-orders run without tiny-crm one day**, with recipients typed
   into the invoice? Proposed: no; the CRM with its areas off is a small
   address book.
