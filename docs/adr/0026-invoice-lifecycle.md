# 26. Invoice lifecycle: numbers on issue, one-way status, locked issued fields, business calendar, exact money

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 15](0015-invoice-integrity.md)
- Amended by: [ADR 39](0039-invoices-with-lines-and-tax.md), [ADR 54](0054-credit-notes-and-payments.md)

## Context

ADR 15 made invoice numbers sequential per year and allowed deleting
drafts only. Review found ways around it:

- Drafts took a number at creation, so deleting a draft left a gap in
  the sequence, which is what ADR 15 was meant to prevent.
- Any status could change to any other. A sent or paid invoice could go
  back to `draft` and then be deleted, and its amount and due date
  could be edited after it was sent.
- The year for the number and the issue date came from UTC, so an
  invoice written on 1 January shortly after midnight in Germany got
  last year's number.
- Money in forms was parsed and printed through `f64`, which can't
  represent most decimal amounts exactly.

## Decision

- **Numbers on issue.** A draft has no number and no issue date
  (`number` and `issued_at` are nullable, migration 0006). Both are
  assigned when the invoice is issued (created as `sent`, or moved
  from `draft` to `sent`), in the same transaction as the status change.
  Drafts show as `Draft #<id>`. Drafts that already had a number keep
  it.
- **One-way status.** Allowed changes (`invoice_transition_allowed` in
  the contract crate): `draft → sent | cancelled`,
  `sent → paid | cancelled`. `paid` and `cancelled` are final. A new
  invoice starts as `draft` or `sent`. Reversing a paid invoice needs a
  credit note (backlog).
- **Issued fields are locked.** Once an invoice has left `draft`, its
  amount and due date can't change (`Invoice::validate_update`). The
  rule is checked in `db::update_invoice` against the stored row, in
  the transaction that writes, so the REST API and the web UI both
  get it.
- **Business calendar.** Dates and the per-year sequence use
  `TINY_INVOICE_TZ` (IANA name, default `Europe/Berlin`), via `jiff` and
  the system zone database (`tzdata` in the image). An unknown zone
  logs an error and falls back to UTC.
- **Exact money.** `tiny_core::money` parses decimal amounts into
  integer cents (`12`, `12.5`, `12,50`; no more than two decimals, no
  symbols or separators) and formats cents without floating point. All
  apps use it.
- **Email checks in the contracts.** The contract crates check emails
  for plausibility (one `@`, a domain with a dot, no spaces or list
  separators, sane lengths) instead of "contains `@`". Each contract
  crate has its own copy of the 20-line function so the contracts stay
  free of shared dependencies (ADR 4).

## Consequences

- The invoice JSON now has `number: null` and `issued_at: null` for
  drafts. Clients that assumed a string must handle `null` (the typed
  client and the CRM's history view do).
- A mistake on a sent invoice is fixed by cancelling it and issuing a
  new one, which is what bookkeeping rules expect anyway.
