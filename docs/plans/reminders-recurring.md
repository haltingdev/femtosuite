---
title: Payment reminders and recurring invoices in tiny-orders
status: done
created: 2026-12-21
started: 2026-12-21
done: 2026-12-21
adrs: [57]
notes: >-
  Brought forward from customer-billing.md step 7 (backlog, "before
  launch"). Decisions R1–R5 made on 2026-12-21.
---

# Plan: payment reminders and recurring invoices

## Goal

Two things a freelancer or small team does every month by hand in a
spreadsheet today:

- chase invoices that are overdue, politely and then firmly;
- send the same invoice every month, quarter or year (retainers,
  maintenance, hosting, rent).

## Where we are

- Invoices have a due date (ADR 39/40) and an open balance from
  payments and credit notes (ADR 54, view `invoice_balances`).
- Issued invoices go out by email through a tiny-crm mailbox (ADR 43).
  Every attempt is logged in `invoice_sends`; subject and text come
  from the German locale file.
- A draft is edited on the invoice page; `invoices::draft_of` turns an
  invoice into the `InvoiceDraft` the editor saves.

## Decisions

Made on 2026-12-21.

| # | Decision | Why |
|---|---|---|
| R1 | **Three levels:** payment reminder, 1st dunning notice, 2nd dunning notice, each with its own text. A person sends each level by hand from a list of overdue invoices; the next level is the one after the last level sent successfully. Every attempt is logged on the invoice like a send. | The usual German escalation, without anything going out on its own. |
| R2 | **No fees and no default interest** for now. The mail names the open amount and a new deadline (7 days from sending). Whoever wants to mention fees writes them in by hand. | Fees and § 288 BGB interest need a base rate, B2B/B2C and their own booking. |
| R3 | **Recurring invoices are drafted automatically**, every day, by a job in the app. Each series and period gives at most one draft (a unique key), so two processes during a release swap can't draft twice. A person checks and issues each draft. | Nothing is forgotten, and nothing is issued without a look. |
| R4 | **Billing in advance or in arrears, per series.** In advance (the default): on the first day of the period, for the period that starts. In arrears: on the day after the period ends, for the period that ended. Intervals: month, quarter, year. | Retainers are billed in advance, usage after the fact. |
| R5 | **A series is made from an invoice** ("Repeat as a series" on any invoice page). It keeps a copy of that invoice's recipient, currency, tax case, note and lines (without time-entry sources). To change the lines, edit an invoice and press "Use this invoice for the series". | No second line editor. The invoice editor already checks everything. |

Mail texts stay in the locale files, as for invoices (ADR 43);
editable texts are a later step.

## Steps

1. **Reminders:** the list `/reminders` (overdue: issued, open balance
   above 0, due date passed), "Send reminder" per invoice, the log on
   the invoice page, API `GET /api/v1/invoices/overdue` and
   `POST /api/v1/invoices/{id}/remind`, capability
   `orders.invoices.issue`, audit `invoice.reminder_sent` /
   `invoice.reminder_failed`.
2. **Recurring invoices:** the table of series, "Repeat as a series"
   and the series page (interval, advance or arrears, next period,
   paused), the daily job, drafts linked to their series and period,
   API to list series and run the job; audit `recurring.drafted`.
3. ADR, backlog, the customer-billing plan's step 7.

All three done on 2026-12-21 (ADR 57). Not done: editable mail texts,
fees and interest, reminders in the MCP tools.
