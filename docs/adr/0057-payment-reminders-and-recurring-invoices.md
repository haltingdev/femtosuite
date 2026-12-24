# 57. Payment reminders and recurring invoices

- Status: accepted
- Date: 2026-12-21
- Plan: [reminders-recurring.md](../plans/reminders-recurring.md); decisions R1–R5
- Extends: [ADR 43](0043-invoices-by-email-via-crm-mailbox.md), [ADR 54](0054-credit-notes-and-payments.md)

## Context

Two jobs freelancers and small teams do by hand each month: chasing
overdue invoices, and writing the same invoice again for retainers,
maintenance or hosting. Both were left for "later" in the
customer-billing plan (step 7) and brought forward before launch.
Invoices already have a due date, an open balance from payments and
credit notes (ADR 54), and go out by email through a tiny-crm mailbox
with every attempt logged (ADR 43).

## Decision

**Payment reminders**

- Overdue means: an issued invoice (not a credit note), status `sent`,
  due before today in the business calendar (ADR 26), with an open
  amount above zero.
- Three levels: payment reminder, 1st and 2nd dunning notice, each with
  its own German mail text from the locale file. A person sends each
  level from `/reminders` (capability `orders.invoices.issue`); the
  next level is the one after the last level sent successfully, and
  nothing follows the third.
- The mail names the open amount, the original due date and a new
  deadline seven days from sending; the invoice PDF is attached. No
  fees, no default interest.
- A reminder is a row of `invoice_sends` with `reminder_level` 1–3 (0
  is the invoice itself), so the invoice page shows it with the other
  sends. Audit `invoice.reminder_sent` / `invoice.reminder_failed`.
- API: `GET /api/v1/invoices/overdue`, `POST /api/v1/invoices/{id}/remind`.

**Recurring invoices**

- A series is made from an invoice ("Repeat as a series") and keeps a
  copy of its recipient, currency, tax case, note and lines as an
  `InvoiceDraft`, without dates, time-entry or order sources and rates.
  "Use this invoice for the series" on any invoice replaces that copy;
  there is no second line editor.
- Interval month, quarter or year from a start date. Period k runs from
  start + k intervals to the day before start + k + 1, counted from
  the start each time so the 31st doesn't drift. In advance, a period
  is drafted on its first day; in arrears, on the day after it ends.
  Interval and start are fixed after the first draft; name, timing and
  pause are not.
- A job in the process drafts every due period at start and then every
  hour, catching up on up to 36 missed periods per series. Each draft
  gets its service period and the due date from the buyer's payment
  terms; a person checks and issues it. Nothing is sent by itself.
- `invoices.recurring_id` and a unique index on
  `(recurring_id, service_from)` make each period one draft, even when
  two processes run the job during a release swap; the period counter
  moves on by compare-and-set. Deleting a series keeps its invoices.
- API under `/api/v1/recurring` (list, create, read, update, delete,
  `/{id}/template`, `/run`); writes need `orders.invoices.issue`.
  Audit `recurring.created`, `.updated`, `.template_taken`, `.deleted`,
  `.drafted`.

## Considered

- **Reminders sent automatically on a schedule**: a reminder to the
  wrong customer (a payment not yet recorded) costs more than the
  click it saves.
- **Fees and § 288 BGB default interest**: need a base rate kept up to
  date, B2B or B2C per buyer, and their own booking. Left out until
  someone asks.
- **A separate reminder document (PDF with its own number)**: the
  email with the invoice attached is what small businesses send.
- **A line editor for series**: would duplicate the invoice editor and
  its checks; taking an invoice as the template reuses both.
- **Drafting only on a button**: periods would be forgotten; the button
  ("Draft due invoices now") exists as well.

## Consequences

- Mail texts are fixed German texts for now; editable texts per
  language would serve both reminders and invoices later.
- The job runs in every tiny-orders process; the unique index, not a
  lock, keeps it safe.
- A draft deleted by hand is not drafted again; the period counts as
  done.
