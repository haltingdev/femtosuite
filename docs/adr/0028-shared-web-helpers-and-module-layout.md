# 28. Shared web helpers in `tiny-core` / `tiny-ui`, web UI split into modules

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 1](0001-workspace-and-crate-structure.md), [ADR 3](0003-shared-design-language-in-tiny-ui.md)

## Context

Every app had grown its own copies of small helpers: URL encoding,
HTML escaping, bearer and cookie parsing, random tokens, money
formatting, and the five routes that serve the suite's shared assets.
Copies drift apart over time, and a fix made in one isn't made in the
others. Each app's web UI was a single `web.rs` of 1,100 to 1,450 lines.

## Decision

- **`tiny_core::web`**: `urlencode`, `html_escape`, `bearer_token`,
  `cookie_value`, `random_token`. **`tiny_core::money`**: integer-cent
  parsing and formatting (ADR 26). **`tiny_core::security`**: secret
  comparison, origin checks and startup guards (ADRs 22, 24).
- **`tiny_ui::suite_routes()`** serves the stylesheet, icons, nav
  script and app picker; each app merges it into its router instead of
  listing the routes itself.
- **`web/` module per app**, cut along the sections the files already
  had: `mod.rs` (router, rendering and shared helpers), `views`,
  `cells`, `templates`, `forms`, `pages`, `actions`, `inline_edit`,
  `modals`, plus entity modules where an app had one (`invoices`,
  `sources` in tiny-orders). Items are `pub(super)`; each module does
  `use super::*`. The cut was mechanical: no handler changed.

## Consequences

- No file in the web layers is over ~370 lines. Finding a handler
  means picking the layer (page, action, inline edit, modal) first.
  Splitting further by entity (contacts, deals, …) is still possible
  later and now cheaper.
- Contract crates keep their own tiny helpers (the email check) so
  they don't depend on `tiny-core` (ADR 4).
