---
title: Quotes in tiny-orders (write, send, accept, turn into an invoice)
status: done
created: 2026-12-22
started: 2026-12-22
done: 2026-12-22
adrs: [64]
notes: >-
  Backlog item "Quotes". Q2, Q6 and Q7 were agreed on 2026-12-22 as
  proposed; the others follow from how invoices work today. All four
  steps are done.
---

# Plan: quotes

## Goal

A freelancer has a promising deal in tiny-crm. Today the quote is
written in Word, and once the customer says yes, everything is typed
again into an invoice. Instead: write the quote with the invoice's line
editor, send it as a PDF, record the answer, and get the invoice draft
and the project from it.

**Done means:** from an open deal, a quote with five lines goes out
without typing the customer's data; after the customer's yes, the
invoice draft has the same lines and total in one click; and what was
sent can still be shown exactly, after any number of changes.

## Where we are

- The line editor, tax cases, totals, seller details, the recipient from
  tiny-crm and the snapshot on issue exist for invoices (ADR 39, 41).
- The PDF comes from one Typst template, with prepared texts (ADR 42).
  Its renderer takes an invoice and always attaches the e-invoice XML.
- Sending goes through a tiny-crm mailbox, and each attempt is logged
  (ADR 43).
- Recurring invoices already make drafts from stored lines
  (`InvoiceDraft`), which is what an accepted quote needs too.
- Deals have a contact, a value and a stage (`lead`, `qualified`,
  `proposal`, `won`, `lost`), and no company of their own.
- tiny-projects can create a project with a customer and an hour budget.

## Decisions

| # | Decision | Why |
|---|---|---|
| Q1 | **Quotes get their own tables.** They share the line type, the checks, the totals and the editor with invoices, but are not a third `kind` in `invoices`. | Overdue list, open amounts, bank matching, statistics and later DATEV all read `invoices`. One forgotten filter there would dun a customer for a quote. |
| Q2 | **Number `AN-<year>-<seq>`**, given when the quote is finalised, from its own counter. A new version keeps the number and adds its version: `AN-2027-0004`, then `AN-2027-0004-2`. | The same form as `RE-` and `GS-`. Customer and seller keep talking about one number. |
| Q3 | **Stored status: `draft`, `open`, `accepted`, `declined`, `replaced`.** "Expired" is an open quote past its date; it is computed and not stored. | Nothing has to run at midnight, and the status can't be wrong after a restart. |
| Q4 | **A finalised quote is locked** (lines, totals, recipient, texts), by triggers as for invoices. **A change makes a new version:** a draft copied from the last one. Finalising it marks the old one `replaced`. Only drafts are deleted. | What the customer has in hand must be provable. While the new version is a draft, the old one still counts. |
| Q5 | **Valid until** a date, by default 30 days after finalising. Accepting an expired quote is possible after a warning. | Sellers often honour a late yes; that is their choice, not the app's. |
| Q6 | **A person records the answer**: accepted or declined, with the date and a note ("by phone"). Accepting online through a link comes later, see below. | Most customers answer by mail or phone. A public page is a project of its own: tokens, proof of who agreed, abuse. |
| Q7 | **An accepted quote becomes one invoice for all of it.** The draft can be changed as any other. Part and down-payment invoices are not in the first version. | German down-payment and final invoices have tax rules of their own, also in the e-invoice. Doing them half is worse than not doing them. |
| Q8 | **One live invoice per quote.** If its draft is deleted or cancelled, or the invoice is fully credited, the quote can be invoiced again. A unique index backs this. | Two clicks must not bill twice. |
| Q9 | **A project is created on request**, with the quote's name, the customer, and as budget the sum of its lines in hours. | Not every quote is a project. Hours then count against what was sold. |
| Q10 | **The deal follows, but only if ticked:** to `proposal` when the quote is sent, to `won` when it is accepted. The box is ticked already. A declined quote leaves the deal as it is. | A deal can live on after a declined quote, with a new version or another one. |
| Q11 | **Own capability `orders.quotes.manage`.** Groups that hold `orders.invoices.issue` get it with the update. Making the invoice still needs `orders.invoices.issue`. Reading is open to members, as for invoices. | Whoever sells need not be the one who bills. |
| Q12 | **The PDF has no e-invoice inside** and no payment details. It has the valid-until date and free text before and after the lines. | It isn't an invoice, and accounting software must not take it for one. |

## Flow

```
draft ──finalise──▶ open ──▶ accepted ──▶ invoice draft, project
                     │  └──▶ declined
                     └─new version finalised─▶ replaced
```

- **Finalising** checks the recipient, at least one line, the tax case's
  exemption reason and the date. It needs less than an invoice: no
  service period, and no buyer address or VAT ID that only the e-invoice
  asks for. It then takes the number and the snapshot (seller,
  recipient, totals, logo) in one transaction. If tiny-crm can't name
  the recipient, it stops, as with invoices.
- **Sending** finalises a draft first, then mails the PDF (on the page
  in two clicks, so the document is seen before it goes out). If the mail
  fails, the quote stays open and says why; "Send again" is there. A
  quote can also be downloaded and sent by hand.
- **Undoing an answer** is possible while there is no live invoice. A
  wrong click should not need a new version.
- **To an invoice:** recipient, currency, tax case and lines are copied,
  with the rate each line used. The note names the quote. The service
  period stays empty, so nobody issues with a guessed one. Prices are
  the quote's, even if rates have changed since.
- **Work billed by the hour:** a quote can be an estimate whose hours go
  through a billing run (ADR 56). Then no invoice is made from it. If
  the quote has a project, the button warns when that project has
  billable or billed hours, so the work isn't billed twice. If tiny-time
  can't answer, it says so instead of staying silent.

## Other apps

| App | What | If it can't be reached |
|---|---|---|
| tiny-crm | recipient, sending, deal stage; "New quote" on a deal, with its contact and the contact's company | Drafts still work. The answer is recorded and the page says that the deal wasn't changed. |
| tiny-projects | create the project | Nothing is created; try again later. |
| tiny-time | the double billing warning | See above. |
| tiny-files | attachments on a quote (`orders:quote`) | The panel is hidden, as elsewhere. |

- Changing a deal and creating a project happen as the signed-in user,
  so their rights there apply (ADR 37).
- Changing a deal's stage: tiny-crm only has an update of the whole
  deal, and reading and writing it back could undo someone else's edit
  in between. It gets a small call that sets only the stage.

## Data

New tables in tiny-orders. Each step adds what it uses, with a migration
that only adds: step 1 the quotes, lines, counter and locks; step 2 the
answer, the sends and `invoices.quote_id`; step 3 deal, project and
search entries.

- `quotes`: number, version, the version it replaces, status, title,
  recipient, deal, project, currency, tax case, valid until, text before
  and after, totals, snapshot, finalised on, answered on, answer note,
  created by. Unique on number and version.
- `quote_lines`: as `invoice_lines`, without the source.
- `quote_counters`, `quote_sends`: as for invoices.
- `invoices.quote_id`: the quote it came from. The unique index covers
  invoices that aren't cancelled; a fully credited invoice is
  `cancelled` (B18).
- Triggers: locked once finalised, only drafts deleted, search entries.

The seller settings get the default validity in days and default texts.

## Code to share first

- **PDF:** the template's data is built from an invoice today. Split
  that into what every document has (parties, lines, totals, notes) and
  what an invoice adds (XML, payment, ZUGFeRD metadata). The invoice PDF
  must come out unchanged; its existing tests guard that.
- **Line editor:** the form in `invoice.html` and the parsing in
  `web/invoices.rs` move to a shared partial and module.
- **Snapshot and sending:** both take an `Invoice`; they get the few
  fields they really use.

## Pages and API

- **"Quotes" in tiny-orders** (`/quotes`): a list with a filter by
  status, expired ones marked, and the open sum per currency.
- **The quote page:** editor while a draft, then the document with its
  versions, sends, answer, invoice and project.
- **On the invoice:** the quote it came from. **On the deal** in
  tiny-crm: its quotes with status and amount.
- REST: `/api/v1/quotes` (list, create, read, change, delete a draft)
  and `finalise`, `send`, `answer`, `new-version`, `invoice`, `project`
  below a quote.
- MCP (ADR 10): list, read and create a draft. Sending and answering
  stay with a person.
- Suite search and command bar ("New quote") know quotes.
- Audit: `quote.finalised`, `quote.sent`, `quote.accepted`,
  `quote.declined`, `quote.answer_undone`, `quote.invoiced`,
  `quote.deal_updated`, `quote.project_created`.

## Steps

1. **Write and finalise** (done 2026-12-22)**:** the shared code, tables, capability, list,
   editor, locking, versions and the PDF to download.
2. **Send and answer** (done 2026-12-22)**:** mail, log, accepted and declined, expired ones,
   and the invoice draft from an accepted quote.
3. **Links** (done 2026-12-22)**:** the deal (button, stage, its quotes), the project, the
   double billing warning, attachments, search, command bar, MCP.
4. **UI review** of the new pages (done 2026-12-22,
   [ui-review.md](../ui-review.md)).

Usable for customers after step 2.

## Tests

- Totals: quote and the invoice made from it are equal to the cent, for
  every tax case.
- Locking: no change to a finalised quote through any way in, including
  the database triggers.
- Two people at once: finalising the same draft, answering the same
  quote, making its invoice.
- An old version can't be accepted once it is replaced.
- Invoiced again after the draft was deleted; not while one is live.
- A quote never shows up in overdue invoices, open amounts, bank
  matching or statistics.
- The invoice PDF and its e-invoice are the same as before step 1.
- tiny-crm, tiny-projects and tiny-time down, each on its own.

## Not planned

- **Accepting online**, for later. A public page per quote with an
  unguessable link that ends with the validity, the name of the person
  who accepts, and time and version kept as proof. The status model
  above already fits.
- **Part, down-payment and final invoices**: their own plan, with the
  tax adviser.
- Optional or alternative lines and discounts, until someone asks.
- Order confirmations, and signatures beyond a recorded yes.

## Open

- For the tax adviser, with the other questions: how long sent quotes
  must be kept, also when they were declined.
- The PDF and mail are in German first, as for invoices (ADR 41).
