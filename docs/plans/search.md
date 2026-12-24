---
title: Suite-wide search (one search bar across all apps)
status: done
created: 2026-12-19
started: 2026-12-19
done: 2026-12-19
adrs: [35]
notes:
---

# Plan: suite-wide search

## Goal

One search bar in every app's navbar that finds records in **all**
apps: contacts, companies, deals, tickets and their messages,
projects and tasks, orders and invoices, wiki pages. Typing shows
the best hits per app in a dropdown; Enter opens a full results page.

Decided on 2026-12-19:

- **Live dropdown plus a results page.** `/` or ⌘K / Ctrl+K focuses
  the field from anywhere.
- **Records and their text:** names, numbers and titles, and also
  ticket messages, notes, task descriptions and wiki page bodies.

## Where we are

Each app has its own SQLite database and its own permissions (CRM
tickets are filtered per mailbox, ADR 32). There is no shared index,
and none is wanted: a central index would copy every app's data and
its access rules into one place.

## Design

### Each app searches itself

- `GET /api/v1/search?q=…&limit=…` in every app with data (crm,
  projects, orders, wiki; not auth). It answers with the **caller's**
  permissions, so per-mailbox ticket visibility keeps working.
- The shapes live in `tiny-core` (`tiny_core::search`), since every
  app already depends on it:
  `SearchResponse { app, hits: [SearchHit { kind, id, title,
  snippet: [SnippetPart { text, hit }], path }] }`. The snippet is
  structured text, not HTML, so the aggregator never inserts another
  app's markup; `path` is relative to the app.
- **SQLite FTS5**, one index table per app (`search_index`) with
  `kind`, `record_id`, `title`, `body`, kept current by triggers on
  the source tables, so no write path has to remember it. Tokenizer
  `unicode61 remove_diacritics 2`; each word of the query becomes a
  prefix term (`"ang"*`), so results appear while typing. Ranking is
  FTS5's bm25 with the title weighted over the body.
- A query is sanitised to words before it reaches FTS5 (no operators
  from users), at most 8 words.

### The aggregator is shared (tiny-ui)

- `tiny_ui::search` fans the query out in parallel to every
  **available** app (the cached health checks of ADR 6/11), including
  the one serving the request, with a short timeout (1.5 s). An app
  that is down or slow is left out and named in a quiet note; it
  never blocks the others.
- It forwards the **user's own session token** (cookie or bearer) as
  a bearer token, never the stack secret: the stack secret would see
  everything, the user's token sees what the user may see.
- `GET /web/search?q=` renders the dropdown (HTMX partial, top hits
  per app). Each app mounts `/search?q=` with its own base template
  and the shared results markup (all hits, grouped by app).
- Links use the apps' public URLs (ADR 14).

### The bar

- In every base template, between the navigation and the pickers.
  On phones it is in the burger menu.
- Combobox pattern: `role="combobox"`, `aria-expanded`,
  `aria-activedescendant`; arrow keys move through the hits, Enter
  opens the selected hit (or the results page), Esc closes.
- Without JavaScript it is a plain GET form to `/search`.

### MCP

- `search` in each app's MCP server comes later; the wiki's
  `search_wiki` is first (wiki plan).

## Steps

1. `tiny_core::search` types, query sanitiser, snippet parser.
2. FTS5 migration and `/api/v1/search` in crm, projects, orders
   (and wiki, built with search from the start).
3. Aggregator, dropdown, results page and keyboard script in tiny-ui.
4. The bar in every base template; i18n keys.
5. Tests: per-app search incl. ticket visibility, aggregator with one
   app down.
6. ADR, README, backlog.

## Open questions

None at the start; see the ADR for what the work settled.
