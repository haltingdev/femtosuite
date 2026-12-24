# 15. Invoice integrity: per-year counters, draft-only deletion, currency-grouped totals

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 26](0026-invoice-lifecycle.md) (numbering on issue, status rules), [ADR 39](0039-invoices-with-lines-and-tax.md)

## Context

Review of tiny-orders found three bookkeeping correctness issues:

1. Invoice numbers came from `MAX(id)+1` — deleting the newest
   invoice let the next one reuse its number, and the sequence never
   restarted at the turn of the year despite the `INV-<year>-` prefix.
   German GoBD requires invoice numbers to be unique, sequential per
   year, and never reused.
2. Invoices could be hard-deleted in any state, including `sent` and
   `paid` — issued invoices must remain traceable.
3. Dashboard totals summed `total_cents` across all currencies and
   labeled the result "USD" — EUR and USD orders were added together
   and called dollars.

## Decision

- **Per-year counter table** (`invoice_counters`, migration 0002):
  `create_invoice` increments the counter for the current year
  atomically in the same transaction as the insert
  (`INSERT ... ON CONFLICT DO UPDATE ... RETURNING`) and formats
  `INV-<year>-<seq:04>` in Rust. The counter only ever increments:
  deletes never touch it (no reuse), and each year starts a fresh
  sequence at 0001.
- **Draft-only deletion**: `Invoice::validate_delete()` in the
  contract crate (ADR 4 pattern) rejects deletion of anything not
  `draft` with a message pointing at `cancelled`; both the REST and
  web delete handlers enforce it, and the web UI only renders the
  delete button on draft rows. Issued invoices are cancelled instead,
  today with a credit note (ADR 54). *Amended by ADR 26*: drafts get their number
  only when issued, so deleting one leaves no gap, and an issued
  invoice can't go back to draft.
- **Currency-grouped totals**: `Stats` carries
  `revenue: Vec<CurrencyAmount>` and `outstanding: Vec<CurrencyAmount>`
  (currency + cents), computed with `GROUP BY currency` — invoice
  amounts join through their order for the currency. The dashboard
  renders one line per currency; nothing is ever summed across
  currencies.

## Consequences

- Invoice numbers are gap-free per year and never reused, satisfying
  GoBD; the counter survives deletes and restarts cleanly each year.
- Issued invoices can no longer be destroyed by accident; cancellation
  is the only way to reverse them.
- **Upgrade fix (migration 0004)**: 0002 created the counters empty.
  On a database that already held invoices for the current year, the
  first new invoice reused `INV-<year>-0001`, failed the UNIQUE
  constraint, and rolled the counter back with it, so invoice
  creation stayed broken. Migration 0004 raises each year's counter
  to the highest number already issued (keeping counters that are
  higher); `tests/invoice_counter_upgrade.rs` covers the upgrade path.
- Multi-currency order books report correct per-currency totals; the
  JSON stats shape changed (`revenue_cents` → `revenue[]`), which
  clients pick up via the shared contract crate.
