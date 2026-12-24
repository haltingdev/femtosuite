# 13. External orders sync: generic contract, read-only orders

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 18](0018-order-sources.md) (`TINY_EXTERNAL_ORDERS_URL` removed; sources set in the UI, push ingest), [ADR 25](0025-order-provenance-and-link-keeping.md) (link keeping and provenance)

## Context

Customers need a buying history and invoicing, with orders coming
from an external system (shop, ERP, …) rather than entered by hand.
The external vendor was deliberately left generic, and the suite's
pattern is small connected apps interoperating via REST.

## Decision

- **New app `tiny-orders`** (port 3002, own api/client/app crates)
  owns orders + invoices; tiny-crm shows buying history on contact
  pages via reverse links — the same interop pattern as
  tiny-projects ↔ tiny-crm (ADR 5).
- **Generic external contract**: the sync client GETs
  `{TINY_EXTERNAL_ORDERS_URL}/orders` and expects a JSON array of
  `ExternalOrder` (`external_id`, `customer_email`, `status`,
  `total_cents`, `currency`, `ordered_at`, `lines[]` — defined in
  `tiny-orders-api`). The URL is configuration, not code; any vendor
  can be adapted with a small shim. Unset URL = sync disabled, and
  the UI hides the sync button (availability pattern, ADR 6/11).
- **Orders are read-only locally**: the external system is the source
  of truth. Sync upserts by `external_id` (insert new, update
  existing, replace line items); local edits would be overwritten
  anyway. Invalid external orders are skipped and reported per-order
  in `SyncReport.errors` rather than aborting the run.
- **Customer matching by email**: each order's `customer_email` is
  matched case-insensitively against tiny-crm contacts at sync time
  and stored as a loose `crm_contact_id`. When the CRM is
  unreachable, orders still sync — unlinked (ADR 5/6). *Amended by
  ADR 25*: an unreachable CRM keeps an order's existing link, and each
  order belongs to the source that delivered it.
- **Sync is on-demand** (web button, `POST /api/v1/sync`, MCP tool);
  a periodic scheduler is a follow-up.
- **Invoices are local**, one per order: created from an order with
  defaults (amount = order total, due = +30 days, number
  `INV-<year>-<seq>`), then managed with the standard CRUD patterns
  (ADR 7): an edit modal and delete. The status changes on the
  invoice page (ADR 26, 54).

## Consequences

- Vendor-neutral: switching external systems means adapting to the
  JSON contract, not changing suite code; the contract is testable
  with a mock server (see `tiny-orders/tests/interop.rs`).
- No order data entry in the suite; buying history appears in the
  CRM automatically once emails match contacts.
- Email matching is heuristic: contacts without matching emails show
  orders under their email address instead of a linked name; a
  manual link-override UI is a possible follow-up.
- Sync failures surface as a banner on the orders page (PRG pattern)
  and as a 400 with a clear message on the REST endpoint.
