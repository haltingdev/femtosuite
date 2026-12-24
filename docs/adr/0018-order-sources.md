# 18. Order sources: UI-configured fetch + push ingest

- Status: accepted
- Date: 2026-12-18
- Amends: [ADR 13](0013-external-orders-sync.md)
- Amended by: [ADR 22](0022-auth-and-ingest-hardening.md), [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md) (source management admin-only), [ADR 25](0025-order-provenance-and-link-keeping.md) (provenance, batched lookups, pagination), [ADR 68](0068-secrets-tokens-and-who-may-use-them.md)

## Context

Orders originally synced only by fetching one external API whose URL
came from the `TINY_EXTERNAL_ORDERS_URL` env var (ADR 13). Two
problems: (1) the demo's "Sync orders" button was opaque — nothing in
the UI showed what would be fetched from where; (2) external systems
that want to *send* orders (webshop checkouts, ERPs) had no way to
write into tiny-orders — they had to expose a fetch API instead.

## Decision

- **Order sources** are first-class, stored in the database
  (`order_sources` table, migration 0003) and managed via the web UI
  (`/sources` page) and REST API (`/api/v1/sources*`). **Env-var
  configuration is removed** — the UI is the single place to see and
  change what orders are ingested from.
- Each source has: name, `mode` (`fetch` | `push` | `both`), optional
  `base_url` + optional **fetch bearer token** (write-only, sent as
  `Authorization: Bearer` on fetch), an auto-generated **ingest
  token**, and an `enabled` flag.
- **Fetch (pull)**: `GET {base_url}/orders` per source, triggered per
  source ("Sync now") or for all enabled fetch sources at once
  (`POST /api/v1/sync`, the orders-page button, the MCP `sync_orders`
  tool). A failing source is reported by name and does not abort the
  others.
- **Push**: external systems `POST` a single order object or a JSON
  array to `/api/v1/sources/{id}/ingest` with
  `Authorization: Bearer <ingest_token>`. The endpoint is mounted
  **after** the stack session-auth middleware (axum only layers routes
  added before `layer()`), because the caller is an external system,
  not a stack user; the handler enforces the ingest token itself.
  Everything else stays session-protected (verified by
  `tests/ingest_auth.rs`).
- **Both paths run one shared pipeline** (`ingest_orders`): validate
  each order, match `customer_email` to tiny-crm contacts by email
  (targeted lookups, ADR 16; CRM down degrades to unlinked, ADR 5/6),
  upsert by `external_id`. Invalid orders are skipped and reported.
  *Amended by ADR 25*: one batched lookup per 100 emails; a source can
  only update its own orders; fetch follows `Link: rel="next"` on the
  same origin. *Amended by ADR 24*: managing sources needs an admin.
- The Sources page shows, per source, the fetch URL, whether a fetch
  token is set, and — for push-capable sources — a ready-to-copy
  `curl` example with the ingest URL and token, so it is unambiguous
  what "sync" does and how an external system pushes.

## Consequences

- Existing deployments must re-create their external API as a source
  in the UI (one-time; the compose demo documents adding
  `http://mock-external:9000`).
- Ingest tokens are per-source credentials shown to admins; treat the
  sources page as sensitive. *Amended by ADR 22*: the REST API returns
  the ingest token only in the create response, and MCP never does;
  sync errors no longer echo the fetched response body, and fetches
  don't follow redirects. Fetch tokens are write-only (never
  returned by the API; blank on edit keeps the stored token).
- *Amended by ADR 75*: the ingest token is stored as a hash and shown
  once, at creation and after "New token"; reading sources over the API
  and MCP needs `orders.sources.manage`; the ingest route answers 401
  for an unknown source too.
- Follow-ups: per-order source provenance (`source_id` on orders),
  periodic/scheduled fetch, ingest token rotation.
