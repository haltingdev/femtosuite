# 25. Order provenance, keeping CRM links when the CRM is down, batched lookups, paginated fetch

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 13](0013-external-orders-sync.md), [ADR 16](0016-targeted-interop-fetches.md), [ADR 18](0018-order-sources.md)

## Context

With several order sources (ADR 18), `external_id` was the only key:

- Any source could overwrite any order by sending the same
  `external_id`, so one leaked ingest token could rewrite orders
  delivered by other systems (and, with them, what invoices are based
  on).
- When the CRM was unreachable during a sync, every updated order lost
  its `crm_contact_id`, contrary to ADR 6 ("preserve links").
- Sync looked up each distinct email with its own CRM request.
- A fetch source returned one page only; anything beyond it was
  silently missing.

## Decision

- **Provenance.** Orders get a `source_id` (migration 0005, added with
  `ALTER TABLE` so existing rows and their invoices stay untouched).
  - A source may create orders and update its own orders. An update to
    an order of another source is rejected and listed in the sync
    report's errors.
  - Orders synced before this change have no source; the first source
    that delivers the same `external_id` claims them.
  - No foreign key: when a source is deleted its orders keep the old
    id, and since ids are never reused no other source can claim them.
  - `external_id` stays unique across all sources.
- **Three-state contact matching.** Sync records `Matched(id)`,
  `NoMatch` (the CRM answered, no contact has the email) or `Unknown`
  (the CRM couldn't be asked). `Unknown` keeps the order's current
  link; only `NoMatch` clears it.
- **Batched email lookups.** tiny-crm accepts
  `GET /api/v1/contacts?emails=a@x,b@y` (case-insensitive, at most 100
  per call, validated in the contract). The client splits longer lists
  into chunks, so a sync costs one request per 100 distinct emails.
- **Paginated fetch.** A fetch source may answer with
  `Link: <…>; rel="next"` (RFC 8288). tiny-orders follows it, but only
  to the source's own origin (otherwise the source's bearer token would
  go to whatever host the header names), and at most 100 pages; either
  limit fails the sync with a clear error instead of importing part of
  the data silently.

## Consequences

- Moving orders between sources (for example when replacing a shop
  system) needs a deliberate data change, not just a new source with
  the same ids.
- A source that ends its pagination with a link to another host fails
  to sync. That's intended; tell its vendor or put the pages behind
  one origin.
