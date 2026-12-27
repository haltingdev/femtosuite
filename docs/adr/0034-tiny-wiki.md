# 34. tiny-wiki: team wiki with links into the suite

- Status: accepted
- Date: 2026-12-19
- Plan: [wiki.md](../plans/wiki.md)
- Extends: [ADR 5](0005-interop-loose-ids-read-time-resolution.md), [ADR 14](0014-docker-compose-deployment.md), [ADR 17](0017-stack-auth.md)
- Amended by: [ADR 37](0037-groups-capabilities-guests.md) (page permissions), [ADR 68](0068-secrets-tokens-and-who-may-use-them.md)

## Context

Notes about customers and projects were spread over contact notes, task
notes and outside tools. The suite needed one place for longer text
that can point at CRM, projects and orders records and that those
records point back to.

## Decision

A fifth app, **tiny-wiki** (port 3005, icon `book-open`, signal violet),
with the usual layout: `tiny-wiki-api` (contract), `tiny-wiki-client`,
`tiny-wiki` (web UI, REST at `/api/v1`, MCP at `/mcp`, own SQLite).

- **Pages** are Markdown (pulldown-cmark, then ammonia), nested under a
  parent, with a slug in the URL (`/p/{id}-{slug}`; the id is what
  counts, a stale slug redirects with 307,
  because browsers remember a permanent one and a page renamed back
  would then loop).
- **Every save is a revision.** Saves carry the revision they were based
  on; if someone saved in between, the save is refused (409) and the
  edit page shows both texts, so nothing is overwritten silently.
  "Append" (API, MCP) merges instead and retries once.
- **Suite links**: `[[crm:contact:12]]`, `[[projects:task:4|label]]`,
  `[[wiki:page:5]]`, `[[Page title]]`; a pasted suite URL becomes a
  link too. Names are looked up **when the page is read**, with the
  reader's own token (ADR 17), so a reader sees only what they may see
  and an unreachable app leaves the id in place. Links are stored per
  page (`links` table) for backlinks.
- **Backlinks into the other apps**: `GET /api/v1/backlinks?target=…`;
  tiny-ui's `/web/wiki-mentions` renders an "In the wiki" panel that
  CRM contact and ticket pages and project pages load lazily. It shows
  nothing when the wiki is not deployed or down.
- **Templates**: two built-in starters per language, and any page can be
  offered as a template.
- **Public share links**: `/s/{token}`, revocable, optional expiry,
  always the latest text. They resolve **no** suite links (labels or
  "internal link" only), set `noindex`, `no-referrer` and `no-store`.
  For this, `tiny-auth-client` gained **open prefixes**
  (`AuthLayer::with_open_prefix("/s/")`): requests under them run as the
  new `Caller::Public`, which every API handler rejects.
- **Trash**: deleting (admins) moves a page to the trash for 30 days;
  children move up a level and keep the page's restriction
  ([ADR 74](0074-security-review-before-opening.md)), share links are
  revoked.

- **Editing in place, and a page tree.** Every wiki screen has the page
  tree beside it (wide screens; `GET /web/sidebar`, the path to the
  current page open, other branches remembered per browser). On a page,
  a click into the text or Edit turns it into the editor where it is,
  title included; the editor bundle loads only then. Changes autosave
  (`POST /p/{id}/autosave`, JSON, about a second after typing stops) with
  the usual revision check: a stale base is a 409, and the text is handed
  to the edit form, which shows the diff. So that autosave does not fill
  the history, one person's saves within 10 minutes fold into one
  revision (the latest is replaced, under a new id, unless it has a note
  or is the page's first). Where a page sits and whether it is a template
  is changed in the tree: drag a page onto another (or onto the heading
  for the top level), or use its "…" menu (`POST /p/{id}/move`,
  `/p/{id}/template`; not revisions). The edit form stays for a change
  note and for use without JS (`/p/{id}/edit`), but has no button.
- **Rich editor** (Milkdown Crepe, MIT): editing looks like the page,
  with a slash menu, a toolbar for selected text, task lists and tables.
  Markdown stays the stored format: the `<textarea name="body">` remains
  the form field (and the editor without JS); the editor writes Markdown
  back on every change, so the conflict check, Ctrl+S and the
  unsaved-changes guard are unchanged. `preserveSource` keeps the exact
  text of blocks nobody touched, so revisions and diffs stay small.
  - `[[…]]` links are an inline node, written back verbatim; in the
    editor they show as chips with the reader's names (`POST
    /web/link-labels`, same rules as the rendered page).
  - "Link to a record or page" in the slash menu, or typing `[[`, opens
    a picker over the suite search (`GET /web/link-search`), which also
    offers a page by the typed title.
  - "Edit as Markdown" switches to the plain textarea with Write/Preview
    and back.
  - Labels come from `wiki.ftl` (`rich-*`), so the editor is English or
    German like the rest.
  - The bundle is built from `crates/tiny-wiki/editor` with esbuild and
    vendored to `assets/editor.{js,css}` (about 785 KB, about a quarter
    of that compressed, loaded on edit pages only, cached by content
    hash). Only the features used are bundled: no image upload (waits
    for tiny-files), code highlighting, math, AI or MDX. The app itself
    needs no Node; CI checks the link round trip and that the bundle
    matches its source (`scripts/ci.sh editor`).

## Considered

- **Resolving suite links on public share links**: that would show CRM
  names to outsiders.

## Consequences

- One more service, volume, DNS name and Caddy site (`wiki.<domain>`),
  and one more database in `deploy/backup.sh`.
- Records without a detail page (companies, deals, tasks, invoices)
  link to their edit form or list; a proper page for each is open work.
- Attachments wait for tiny-files; page permissions wait for groups.
  ADR 45 and ADR 37 added them.
- Changing the editor means `npm ci && npm run build` in
  `crates/tiny-wiki/editor` and committing the rebuilt bundle. An
  edited block is written in Milkdown's normalized Markdown (for
  example, an edited table comes back column-aligned); untouched
  blocks keep their text.
