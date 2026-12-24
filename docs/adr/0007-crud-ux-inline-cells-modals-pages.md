# 7. CRUD UX: inline cells → modals → full page

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 29](0029-shared-ui-accessibility-and-panels.md)
- Note: Step 1 (inline cell edits) was withdrawn on 2026-12-18 for good; creating records moved to an "Add …" button on 2026-12-19. See History.

## Context

Every entity needs full create/read/update/delete. Editing should feel
fast for small changes and still work without JavaScript.

## Decision

Records are created and edited in a form, in one of two ways:

1. **Modals** — multi-field edits open a Bulma modal loaded via HTMX
   into `#modal-container`. One route serves both representations:
   `GET /{entity}s/{id}/edit` branches on the `HX-Request` header
   (HTMX → modal partial, plain → full page). The form partial is
   shared via `{% include %}` with an `in_modal` flag toggling
   hx-attributes.
2. **Full page** — the no-JS fallback: real anchors, plain form POSTs,
   303 redirects.

There are no inline cell edits: table cells are plain values. In a
list, the only edits are one-click quick controls: a status select,
and buttons such as task status todo/doing/done and ticket "mark
open/pending/closed".

Mutations from modals/deletes respond with **`HX-Redirect`** (HTMX) or
**303** (plain) via a `redirect_response(headers, url)` helper — no
out-of-band swaps. Deletes use `hx-confirm`.

**Lists and the "Add …" button**

- **Lists are panels.** The table sits in a `.suite-panel` whose head
  carries the list name, the item count, any filters (task status tabs)
  and, on the right, a small **"Add …"** button (`.suite-panel-actions`).
  Detail pages use the same head for related lists ("Add task" on a
  project, "Open ticket" on a contact, with the parent preselected).
  ADR 29 describes the panel component.
- **Add reuses the edit form.** `GET /{entity}/new` renders the entity's
  edit form (labelled fields) as a modal for HTMX, or as a full page
  without JS; `POST /{entity}/new` creates the record and redirects to
  `?next=` (`HX-Redirect` for HTMX), or re-renders the form with the
  error at HTTP 200, keeping what was typed. The form templates take
  `action`, `heading` and `submit_label`, so one template serves
  "New deal" and "Edit deal #3".
- Companies have an edit form (`/companies/{id}/edit`).
- Orders' "Sync all fetch sources" sits in the orders table head.
- tiny-auth has no modal container: its "Invite teammate" button
  reveals the invite form under the table head via `#invite` /
  `:target` (`.suite-reveal`), which also works without JS.

## Considered

- **Inline cell edits** (click a cell, edit it in place): built first,
  then removed for good; see History for why.
- **Quick-add bars** (a full-width create form above every list):
  replaced by the "Add …" button; see History.
- **Askama macros**: unverified syntax.
- **Out-of-band swaps**: more complexity than redirects.
- **Entity names in `hx-confirm`**: quote-escaping risk; confirm
  messages are generic instead.

## Consequences

- Big edits get room; no-JS users lose nothing.
- One route per entity edit, two representations — no duplicate
  templates for modal vs page (only thin wrappers). The same form also
  serves "Add".
- Each field has one place to change it: the edit modal or the record
  page.
- MCP update/delete tools were deliberately skipped in the first CRUD
  round (see ADR 10); REST + client crates got full PUT/DELETE.

## History

- 2026-12-18: accepted with three steps. Step 1 was **inline cell
  edits**: `GET/POST /web/{entity}/{id}/cell/{field}` returned `<td>`
  partials (DOM ids `{entity}-{field}-{id}`); validation errors
  re-rendered the edit cell at HTTP 200 so HTMX swapped it in. Row
  partials looped over `_cell.html`.
- 2026-12-18: inline cell edits removed. They existed only on a few
  columns (ticket subject, company name, deal stage, project
  name/status, task title/project/priority/due, invoice status). Users
  couldn't tell which values were editable, the behaviour differed
  from column to column, and the cells were not keyboard-accessible.
  It was removed rather than patched: the cell routes, their handlers,
  the `Cell` view model and the `_cell.html` / `_cell_edit.html`
  partials are gone. Companies got an edit form, because their only
  edit path had been the removed cell. At first inline editing was
  meant to come back once it had a suite-wide design.
- 2026-12-19: "Add …" button instead of quick-add bars. Every list had
  opened with a full-width create form, and tasks had a second one
  under the table. Most visits to a list page are for reading, yet
  these forms took the most prominent space, and their fields had only
  placeholders, no labels. The old
  `POST /web/{contacts,companies,deals,tickets,projects,tasks}` and
  `POST /sources` create routes and their row partials are gone; the
  REST API is unchanged. "Sync all fetch sources" moved into the
  orders table head.
- 2026-12-20: inline editing does **not** come back. It makes the
  screens and flows messy (two ways to edit the same field, hidden
  editability).
