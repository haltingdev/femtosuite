# 5. Interop: loose ids, read-time resolution via typed clients

- Status: accepted
- Date: 2026-12-18

## Context

Apps must reference each other's records (tasks ↔ CRM contacts/deals)
without distributed transactions, shared databases, or hard coupling —
and each app must keep working when the other is down.

## Decision

- Apps store **loose id references** only (`crm_contact_id`,
  `crm_deal_id`, …) — no foreign keys across apps, no copied display
  data.
- Display names are **resolved at read time** by calling the other
  app's REST API through its **typed client crate** (batching: at most
  one call per entity type per request).
- Calls use **short timeouts (2s)**; failures degrade to empty/None +
  a logged warning. Link ids are always preserved, so links survive
  outages and re-resolve when the peer returns.
- Each app locates peers via `TINY_<APP>_URL` env vars
  (`tiny_core::config::service_url`), with localhost defaults.

## Consequences

- No coupling at write time: creating a task never fails because the
  CRM is down.
- Display data is always fresh; no sync jobs or cache invalidation.
- Deleting a record on one side leaves dangling ids on the other —
  accepted; they render as empty/unresolved, never as errors.
- Reverse links (CRM showing tasks from projects) use the identical
  pattern in the opposite direction.
