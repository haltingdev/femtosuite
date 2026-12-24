# 16. Targeted interop fetches instead of full-collection scans

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 25](0025-order-provenance-and-link-keeping.md) (batched `?emails=` lookup)

## Context

Review found that enrichment fetched *every* contact and deal on each
request (tiny-projects resolved task link names via `list_contacts()` +
`list_deals()`; tiny-orders did the same for customer names), and
order sync fetched all CRM contacts to match emails. On a real
customer base this is wasteful and leaks data scope: a task list
request shouldn't download the whole CRM.

## Decision

- **Filtered list endpoints on tiny-crm** (contract params in
  `tiny-crm-api`, ADR 4): `GET /api/v1/contacts?ids=1,2,3` and
  `?email=<addr>` (exact, case-insensitive), `GET /api/v1/deals?ids=...`.
  Invalid id lists are a 400. Full lists remain available with no
  params (form pickers legitimately need all options).
- **Client methods**: `list_contacts_by_ids`, `list_deals_by_ids`,
  `find_contact_by_email` on `TinyCrmClient`.
- **Consumers switched to targeted fetches**:
  - tiny-projects `CrmLink::enrich` collects the unique referenced
    contact/deal ids and fetches exactly those (one batched `?ids=`
    call per entity type).
  - tiny-orders `contact_names` fetches only the referenced ids.
  - tiny-orders sync matches customers with one `?email=` lookup per
    *unique* order email; on the first CRM error it stops looking up
    (bounded stall) and remaining orders stay unlinked (ADR 5/6
    degradation preserved).

## Consequences

- Request cost scales with the data actually referenced, not the
  size of the CRM.
- Sync no longer downloads the entire contact list; a CRM outage
  during sync costs at most one failed lookup before degrading.
- The new params are validated in the contract crate, so REST, web
  and MCP interfaces share the rules; invalid input is a 400.
