# 64. Quotes are documents of their own, locked and versioned

- Status: accepted
- Date: 2026-12-22
- Plan: [quotes.md](../plans/quotes.md); decisions Q1–Q12
- Builds on: [ADR 39](0039-invoices-with-lines-and-tax.md),
  [ADR 40](0040-seller-settings-and-billing-details.md),
  [ADR 42](0042-invoice-pdf-zugferd.md)

## Context

Quotes were written outside the suite and typed again as invoices. They
look like invoices: recipient, lines, tax, totals, a PDF. But they are
not money owed, a customer often gets a second version, and what was
offered must be provable later. This ADR covers steps 1 to 3 of the
plan: writing, sending, the answer, the invoice, and the links to the
other apps.

## Decision

- **Own tables**, not a third `kind` in `invoices`. Overdue invoices,
  open amounts, bank matching and statistics can't meet a quote by
  accident. What is the same is shared as code: line type, checks,
  totals, line editor, recipient snapshot and the PDF's layout.
- **Number `AN-<year>-<seq>`** on finalising, from its own counter.
  All versions share it; later ones add theirs: `AN-2027-0004-2`.
- **Status `draft`, `open`, `accepted`, `declined`, `replaced`.**
  "Expired" is an open quote past its date and is computed, so nothing
  has to run at midnight.
- **A finalised quote is locked**, by the code and by triggers: lines,
  texts, recipient, date, totals, snapshot. The triggers also allow only
  the status changes above. Only drafts can be deleted.
- **A change is a new version:** a draft with the same content. The old
  version counts until the new one is finalised; the same transaction
  then marks it `replaced`. If it was accepted meanwhile, finalising
  stops. Each version has one successor.
- **Finalising asks for less than issuing:** a recipient tiny-crm can
  name, a line, reasons for exempt lines, a date that isn't past. The
  seller needs a name, and the tax case must fit the small business
  setting, or the invoice could not have the quote's total. An empty
  date becomes today plus the days in the settings (30 if not set).
- **The PDF** uses the invoice's template, without e-invoice, payment
  terms and bank details: neither people nor accounting software should
  take it for an invoice. It is PDF/A-2b.
- **Sending works as for invoices** (ADR 43): the PDF through the
  seller's tiny-crm mailbox, every attempt logged. It goes to the
  contact, who asked for it, before the address for invoices. The API
  finalises a draft on the way, after checking all it can; on the page
  these are two clicks, so a person sees the document first. An expired
  quote isn't sent, a new version is.
- **A person records the answer** with its day and a note, and can take
  it back while no invoice was made. What counts is the day of the
  answer: a yes given in time and recorded later needs nothing more, a
  yes after the date needs a tick (`accept_expired`).
- **An accepted quote becomes one invoice draft** at the quote's prices,
  with the quote named in its note and without a service period. A
  unique index allows one invoice per quote that isn't cancelled, so
  after deleting the draft or crediting the invoice in full it can be
  made again. Triggers refuse an invoice from a quote that isn't
  accepted, and taking the answer back while there is one.
- **Making the invoice needs `orders.invoices.issue`:** whoever sells
  need not be the one who bills.
- **The deal follows if ticked:** to `proposal` when an open quote is
  sent, unless it is further along, and to `won` on a yes. tiny-crm has
  a call that sets only the stage, on a condition, so nobody's edit is
  written over. If it fails, sending or the answer still counts and the
  page says that the deal wasn't changed. Taking an answer back leaves
  the deal alone.
- **A project is made from an accepted quote on request**, one per
  number, so all versions share it. Its budget is the sum of the lines
  in hours. Deal and project are changed as the signed-in user, whose
  rights there apply (ADR 37).
- **Hours on that project are pointed out before the invoice**, with
  every billable hour counted, billed or not. It is a warning, not a
  lock: only a person knows which of the two the customer agreed to.
  When tiny-time can't answer, the page says that instead.
- **Assistants read quotes and prepare drafts** (MCP, ADR 10).
  Finalising, sending and recording an answer stay with people.
- **Own capability `orders.quotes.manage`.** Groups with
  `orders.invoices.issue` got it with the update. Reading is open to
  members, drafts included, as for invoices. Holders also see bill
  rates (ADR 55), because the line editor fills in prices from them.

## Consequences

- A rate used on a quote can no longer be changed or deleted, as with
  invoices.
- Two tables have the same line columns. A new column on invoice lines
  has to be considered for quote lines too.
- Files are attached to one version of a quote (`orders:quote:<id>`),
  not to its number; a new version starts without them.
- The invoice PDF and its XML stayed the same byte for byte when their
  code was split.
