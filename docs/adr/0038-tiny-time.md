# 38. tiny-time: time entries, timer, weekly submission

- Status: accepted
- Date: 2026-12-20
- Plan: [time-tracking.md](../plans/time-tracking.md), steps 1–5
- Extends: [ADR 5](0005-interop-loose-ids-read-time-resolution.md), [ADR 14](0014-docker-compose-deployment.md), [ADR 17](0017-stack-auth.md), [ADR 37](0037-groups-capabilities-guests.md)
- Amended by: [ADR 69](0069-exact-credits-and-no-guessed-customers.md),
  [ADR 94](0094-suite-dates-and-links.md)

## Context

Employees need to record their hours, both hourly and salaried staff.
The hours feed pay and customer billing
([customer-billing.md](../plans/customer-billing.md)). German law also
requires recording working time (start, end, length). This ADR covers
all five steps of the plan: recording, submitting and approving hours;
pay data; working time; reports and hours in other apps; and the
billing API.

## Decision

A seventh app, **tiny-time** (port 3004, icon `clock`), with the usual
layout: `tiny-time-api` (contract), `tiny-time-client`, `tiny-time`
(web UI, REST at `/api/v1`, MCP at `/mcp`, own SQLite).

### Entries, timer, weeks

- **A time entry** belongs to one user (tiny-auth id) and has a date,
  minutes (1 to 1440), an optional start and end time (`HH:MM`, local
  time), a description, `billable`, and loose links to a tiny-projects
  project and task and a tiny-crm company or contact (ADR 5). Names
  resolve at read time, as the reader (ADR 37): someone who can't see a
  project sees its id, not its name. Two more loose ids serve billing
  (below): `service_id` and `invoice_id`.
- **Durations** are typed as people say them: `1:30`, `1,5`, `1.5`,
  `90m`, `2h`, `2h 15m`. A plain number means hours. The parser lives
  in the contract crate, so the web UI, REST and MCP agree.
- **One running timer per user.** Stopping it writes an entry on the
  start's local date with start and end time; the length is rounded
  up to the rounding step (setting, default 1 minute).
- **Weeks are submitted** (ISO weeks, Monday to Sunday). Entries are
  `open`, `submitted`, `approved` or `billed`. Only `open` entries can
  be changed, and only by their owner.
- **Approval is a setting, off by default** (decided 2026-12-20). Off:
  submitting a week approves its entries at once. On: holders of the
  capability **`time.entries.approve`** approve a submitted week or
  send it back with a note (entries return to `open`). A user can
  withdraw a submitted week before it is approved. Admins can reopen
  an approved week (audit event `time.week_reopened`); billed entries
  stay locked.
- **Who sees entries:** members see their own. Approvers
  (`time.entries.approve`) and admins see everyone's; so do other apps
  calling with the stack secret (for the hours panels). tiny-time is
  closed to guests.
- **Settings** (admins): approval on or off, rounding step. They live
  in tiny-time's database, in a key/value table.
- **Screens:** "My week" (rows per project and task, a cell per day;
  type a duration and it saves; "copy last week" brings back last
  week's rows, without hours; the timer sits above the grid; totals per
  day and row), "Entries" (filters, totals; approvers pick a person),
  "Approvals" (submitted weeks, for approvers), "Settings" (admins),
  plus "My month", "Working time" and "Reports" (below).
- **A cell** is the sum of the row's entries that day. Typing into a
  cell with no entry or one entry without start and end time creates
  or changes that entry (empty or 0 deletes it). A cell made of several
  entries, or one with start and end time, is read-only in the grid and
  links to those entries: the grid never rewrites timed records.
- **MCP:** `log_time`, `list_time`, `time_report`, as the caller.

### Pay data

- **Pay models** per employee, each valid from a date: `hourly` (rate)
  or `fixed` (monthly salary, contracted hours a week, overtime cap a
  month). Every model also has working days (ISO weekdays) and a German
  state for public holidays (decided 2026-12-20, question 6). The model
  valid on a day is the one with the latest start on or before it.
  Saving a model with the same start replaces it; models starting in or
  before a closed month can't be added or removed.
- **Public holidays** are computed in tiny-time (nationwide, each
  state's own, Easter-based ones). Holidays only some towns keep are
  left out.
- **Absences** are whole or half days: vacation, sick, overtime off,
  other. A period records every working day in it, skipping weekends
  and holidays. Vacation, sick and other days lower the target; overtime
  off keeps it, so the day comes out of the balance (question 5).
- **Statements:** hours count once their week is approved (with
  approval off, submitting approves). For a fixed salary the month
  shows target (contracted hours on working days, less holidays and
  absences), worked hours, the difference, the difference after the
  cap, overtime **paid out** (bookings per month), and the balance
  before and after. The balance carries from the latest closed month.
  For hourly pay it shows the amount (hours × the rate valid each day).
  An open month counts the target up to today. The cost per hour (rate,
  or salary ÷ target hours) is shown only to `time.pay.read`.
- **Closing a month** (admins) locks its entries, absences and payouts
  and stores the statement as it is. Months close in order (after
  the first one, none can be left out: its hours would be missing from
  the balance), after they end, and not with hours that don't count yet unless forced. Only the
  latest closed month can be opened again (audit `time.month_reopened`).
- **Who sees pay data:** each person sees their own ("My month").
  Others' need the capability **`time.pay.read`** (admins have it);
  every such read is an audit event `pay.viewed`. Pay data never goes
  out over MCP or to other apps. Changing it is for admins.
- **Export:** CSV (German files with `;` and decimal commas) and a print
  view; "Print or PDF" uses the browser's print-to-PDF.

### Working time

- **Working-time sheet** per person and month ("Working time"): per
  day start, end, breaks, hours and the rest since the day before. It
  counts every recorded entry, whatever its status: working time is
  what was worked, not what was approved. Start, end and breaks come
  from entries with times; a gap counts as a break from 15 minutes
  (§ 4 ArbZG). An end before the start runs past midnight.
- **ArbZG checks, as warnings only:** over 10 h a day; a break under
  30 min above 6 h, under 45 min above 9 h; over 6 h in a row; under
  11 h rest; work on Sundays and on public holidays of the person's
  state; overlapping entries. With untimed entries above 6 h the breaks
  can't be checked, which is its own warning.
- **Who sees it:** the person, approvers (who see the hours anyway) and
  `time.pay.read`. Not other apps, not MCP. No audit event: it shows
  nothing approvers can't already read in the entries.
- `GET /api/v1/worktime/{user}/{month}` and `…/csv`; the page prints
  like the statements. Records are kept as long as the entries; the two
  years the law asks for are a backup and retention matter, not a
  feature here.

### Reports and hours in other apps

- **Customer of an hour** (decided 2026-12-20): a project in
  tiny-projects has a customer, a tiny-crm company (`crm_company_id`,
  loose). Hours on the project count for it, resolved when read, so
  changing a project's customer moves its hours. Hours without a project
  pick a company on the entry itself. If both are set, the project's
  customer wins.
- **Budget** (decided 2026-12-20): an hour budget per project, kept in
  tiny-projects (`budget_minutes`). Warnings at 80 % and 100 % of all
  hours ever booked on the project (`budget_level`).
- **Reports** page and `GET /api/v1/report`: hours by project, task,
  customer, person or day over a period, filtered by person, project and
  customer, with the billable share and, by project, the budget used.
  Presets for this week, this and last month, this year; CSV at
  `/api/v1/report/csv`. Members see their own hours, approvers
  everyone's. Overtime balances stay on the team page (pay data).
- **Hours in other apps:** `GET /api/v1/hours?project_id=` or
  `?crm_company_id=` gives all-time totals of everyone (total, billable,
  this month, by task or by project), for projects the reader may see
  in tiny-projects (asked as the reader, ADR 37); an unseen project is
  404. tiny-ui renders it as a shared "Hours" panel
  (`/web/time-hours?project=` / `?company=`), loaded lazily like "In
  the wiki": tiny-projects shows it on the project page, tiny-crm on a
  contact's page for the contact's company (the CRM has no company page
  yet). Totals of everyone are a deliberate choice: a project's hours
  matter to everyone on it, and no pay data is in them.
- tiny-time asks tiny-crm for company names (`TINY_CRM_URL`).

### The billing API

Hours for customer billing in tiny-orders (plan customer-billing.md,
B8 and B9). tiny-time only hands out and marks hours; prices, invoices
and their lines stay in tiny-orders.

- **Entries** carry two loose ids (ADR 5):
  - `service_id`: a tiny-orders service type (B8), which picks the
    bill rate. It is set over the API, on the entry form and on the
    timer (picker from tiny-orders' `GET /api/v1/service-types`,
    `TINY_ORDERS_URL`; ADR 55). Without tiny-orders there is no picker,
    and saving the form keeps whatever is stored. The week grid keeps
    the type of the entries it changes.
  - `invoice_id`: the invoice that billed the entry.
- **`GET /api/v1/billable`** takes `crm_company_id` and/or
  `project_id`, plus an optional `from`/`to`. It returns approved,
  billable entries not billed yet, each with names and the customer it
  counts for (the project's customer, else the entry's own company).
  Projects the reader can't see in tiny-projects are left out.
- **`POST /api/v1/entries/mark-billed`** takes `{invoice_id,
  entry_ids}` and is all or nothing: every entry must be approved,
  billable and unbilled, or 409. Entries already billed on the same
  invoice count as done, so tiny-orders can retry safely. An hour is
  never on two invoices.
- **`POST /api/v1/entries/unbill`** takes `{invoice_id, entry_ids?}`.
  It gives a deleted draft's entries back, or only those of removed
  lines (billed → approved).
- **Who** (decided 2026-12-20, no new capability):
  - Reading: whoever holds `orders.invoices.issue` (customer billing
    lives in tiny-orders), approvers (they see all hours anyway), and
    other apps via the stack secret.
  - Marking and giving back: `orders.invoices.issue` holders and other
    apps only. An approver who doesn't issue invoices can't change
    billing status.
- **Billed entries** are locked like approved ones. Reopening a week
  or a month leaves them billed. They still count in reports, panels,
  statements and working time.
- **Audit events:** `time.entries_billed` and `time.entries_unbilled`,
  with the invoice, the count and the minutes.
- `tiny-time-client` has `hours`, `billable`, `mark_billed` and
  `unbill` for tiny-orders. There are no MCP tools for this: the
  billing preview over MCP belongs to tiny-orders (customer-billing
  plan).

## Considered

- **A separate `tiny-billing` app** (plan, 2026-12-19): it would have
  had to share invoice numbering and the GoBD rules with tiny-orders,
  or take invoicing over completely. Customer billing went into
  tiny-orders; splitting it out can be revisited if invoicing grows a
  lot (dunning, recurring invoices, DATEV export).
- **A PDF library in the server for statements**: the browser's
  print-to-PDF does it. Server-side PDFs came with customer billing,
  which needs them for invoices anyway.
- **Blocking entries that break ArbZG limits**: the law has exceptions
  the app can't see (§§ 7, 10, collective agreements), so the checks
  only warn.
- **A capability of its own for billing** (`billing.run` in the
  permissions plan): not added. Customer billing lives in tiny-orders,
  so `orders.invoices.issue` covers reading and marking hours.

## Consequences

- Start and end times are optional, so a timer or a timed entry
  records working time; untimed entries leave the break checks open.
- tiny-time is the first app with capabilities from its first version
  (plan permissions.md step 6): `time.entries.approve` and
  `time.pay.read`.
- Pay data is the most guarded data in the suite: no MCP, no other
  apps, every read of someone else's audited.
- The CRM shows hours per contact's company until it has a company
  page.

## History

- 2026-12-20, step 1: entries, timer, weekly submission and approval,
  "My week", MCP tools. Other apps didn't show hours yet.
- 2026-12-20, step 2: pay models, public holidays, absences,
  statements, month close, `time.pay.read` and the CSV and print export.
- 2026-12-20, step 3: the working-time sheet and the ArbZG warnings.
- 2026-12-20, step 4: customers and budgets on tiny-projects' projects,
  the reports page, and the shared "Hours" panel in tiny-projects and
  tiny-crm.
- 2026-12-20, step 5: the billing API (`billable`, `mark-billed`,
  `unbill`), with `service_id` and `invoice_id` on entries.
- 2026-12-21: the service-type picker on the entry form and the timer
  (ADR 55).
