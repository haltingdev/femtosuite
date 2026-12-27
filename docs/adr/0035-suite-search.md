# 35. Suite-wide search

- Status: accepted
- Date: 2026-12-19
- Plan: [search.md](../plans/search.md)
- Extends: [ADR 14](0014-docker-compose-deployment.md), [ADR 17](0017-stack-auth.md), [ADR 29](0029-shared-ui-accessibility-and-panels.md), [ADR 32](0032-email-tickets.md)

## Context

Finding "that customer who wrote about the refund" meant guessing the
app and opening its list. Each app has its own database (ADR 1), so
there is no single place to query.

## Decision

- **Each app indexes itself** in an SQLite FTS5 table `search_index`
  (`kind`, `record_id`, `source_id`, `title`, `body`; tokenizer
  `unicode61 remove_diacritics 2`, so "muller" finds "Müller"), kept
  current by triggers and filled from existing rows by the migration.
  Indexed: CRM contacts (name; email, phone, notes), companies, deals,
  tickets (subject, requester) and their messages; projects and tasks
  (with notes); orders (with their lines) and invoices; wiki pages
  (title, text without Markdown). Text of a child (a ticket message, an
  order line) is indexed with its parent's id and shown as the parent.
- **Each app answers** `GET /api/v1/search?q=&limit=&kinds=` with
  `tiny_core::search::SearchResponse`; the query building, ranking
  (title over body, bm25) and marked snippets are shared in
  `tiny_core::search`. Snippets travel as text parts with a `hit` flag,
  never as HTML.
- **Permissions stay with the app**: the search bar forwards the user's
  **own session token**, never the stack secret, so the CRM filters
  tickets by mailbox access (ADR 32) exactly as on its own pages.
- **One bar, every app**: tiny-ui renders the bar (`search_bar`), the
  live dropdown (`/web/search`, up to 4 hits per app) and the results
  page body (`results_html`, up to 25 per app; each app mounts `/search`
  in its own layout). Apps are asked in parallel with a 1.5 s timeout;
  one that is down or slow is named in a note instead of failing the
  search. tiny-auth has no records and is not asked; its bar shows only
  to signed-in users.
- **Keyboard**: `/` or Ctrl/⌘+K focuses the bar from anywhere, arrows
  move through the hits (ARIA combobox), Enter opens one or the results
  page, Escape closes. Without JS the bar is a plain GET form to
  `/search`. On phones it sits in the burger menu.

## Considered

- **One central index**: it would copy every app's data and its access
  rules into one place.
- **Asking the apps with the stack secret**: it would see everything;
  the user's own token sees only what the user may see.

## Consequences

- A new kind of record must add itself to its app's index (migration
  with triggers) and to the `search-kind-*` messages in `suite.ftl`.
- The index grows with the data (roughly the size of the indexed text).
- No search over MCP yet in CRM, projects and orders (the wiki has
  `search_wiki`).
