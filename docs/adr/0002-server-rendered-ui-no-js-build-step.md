# 2. Server-rendered UI, no JS build step

- Status: accepted
- Date: 2026-12-18

## Context

Small team apps must be simple to run and modify: one binary per app,
no node/npm pipeline, no external services. Interactions should still
feel modern (inline edits, modals) and work on phones.

## Decision

Server-rendered HTML via **Axum 0.8 + Askama 0.12**, enhanced with
**HTMX 2.0.4** (from a CDN at first; vendored in tiny-ui since
[ADR 74](0074-security-review-before-opening.md)) for partial swaps. No client-side framework, no
JavaScript build step, no bundler. SQLite via sqlx for storage; rmcp
for the MCP endpoint mounted on the same router.

## Considered

- **A client-side framework with a JS build step and bundler**: needs a
  node/npm pipeline; the apps must stay simple to run and modify.

## Consequences

- Deployment is a single static binary + a SQLite file.
- All UI state lives server-side; templates are compile-time checked
  (Askama validates field names at build time).
- Interactivity requires HTMX; every enhancement has a no-JS fallback
  (real anchors, plain form POSTs + 303 redirects) — see ADR 7.
- HTMX from a CDN meant the UI's enhancements needed network access on
  first load (no longer, ADR 74); the app itself stays fully functional
  without them.
