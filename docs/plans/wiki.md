---
title: tiny-wiki — team wiki with links into the suite
status: done
created: 2026-12-19
started: 2026-12-19
done: 2026-12-19
adrs: [34, 35]
notes:
---

# Plan: tiny-wiki

## Goal

A place for the team's lasting knowledge: how-tos, customer
background, processes, meeting notes. Pages link to records in the
other apps, and those records show which pages mention them.

## The app

| | |
|---|---|
| Crates | `tiny-wiki`, `tiny-wiki-api`, `tiny-wiki-client` (ADR 1) |
| Port / icon | 3005, Feather `book-open` |
| Database | `wiki.db` |

### Pages

- **Markdown** (CommonMark plus tables and task lists), rendered on the
  server and sanitized (`pulldown-cmark` + `ammonia`).
- **Tree:** each page has an optional parent. The URL is
  `/p/{id}-{slug}`, so a rename doesn't break links; old slugs redirect.
- **Revisions:** each save is a revision with author, time and an
  optional note. Revisions can be listed and diffed (`similar`), and an
  old one can be restored.
- **Concurrent edits:** the form carries the revision it started from.
  If the page changed in the meantime, the save is refused, and the
  editor shows both versions to merge by hand. No live co-editing.
- **Editor:** a textarea with a preview tab (HTMX, no JS build,
  ADR 2), plus a toolbar for links and headings.

### Links into the suite

- The syntax is `[[crm:contact:12]]`, `[[projects:task:7]]` and
  `[[orders:invoice:3]]`. Plain URLs of suite pages are recognised too.
- Names are resolved at read time through the typed clients (ADR 5,
  16), one batched call per app and page. If an app is down, the link
  stays and shows its id (ADR 6).
- **Backlinks:** when a page is saved, its links are stored in a
  table. Other apps ask `GET /api/v1/backlinks?target=crm:contact:12`
  and show "Mentioned in N pages" on the record.
- Wiki links: `[[Page title]]` and `[[wiki:page:5]]`. Links to missing
  pages are listed so they can be created.

### Search

SQLite FTS5 over title and text, with highlighted snippets. A
suite-wide search across all apps is its own topic (see the backlog);
the wiki's search API is built so it can join that later.

### Permissions

- First version: every signed-in user can read and edit.
- Deleting a page needs admin, and deleted pages go to a trash for 30
  days.
- Later: **spaces** with their own readers and editors. That only works
  once ADR 24 has groups or per-app roles.

### Interfaces

- **REST:** pages, revisions, search, backlinks.
- **MCP:**
  - `search_wiki`;
  - `read_page`;
  - `create_page` and `append_to_page` (for notes written by agents).

  Updating existing text stays behind ADR 10's rule: read and create
  first.

## Depends on

- **tiny-files** for images and attachments on pages (plan
  [files.md](files.md)). Until then, pages are text only.

## Steps

1. Crates, migrations, pages with tree, revisions and Markdown, i18n
   (ADR 30).
2. Search (FTS5) and suite links with name resolution.
3. Backlinks, shown in crm and projects.
4. Diffs, restore and the conflict screen.
5. Images and attachments through tiny-files.
6. Later: spaces and permissions.

## Decisions (2026-12-19)

1. **Markdown with preview**, no WYSIWYG editor.
2. **Page templates are in the first version.** Two built-in
   templates per language ("Meeting notes", "Customer onboarding")
   ship with the app; any page can be marked as a template and then
   appears in the "New page" picker too.
3. **Public share links are in the first version:** read-only,
   no sign-in, one random token per link, revocable, optionally with
   an expiry date. A shared page shows its latest text only. Suite
   links are **not resolved** on a shared page (that would show CRM
   names to outsiders): they show their own label if the author wrote
   one (`[[crm:contact:12|Jane]]`), otherwise "internal link"; links
   to other wiki pages are not clickable. The auth middleware gets a
   per-app list of open path prefixes for this (`/s/`).
4. **Search** is built for the suite-wide search from the start (plan
   [search.md](search.md)): the wiki's `/api/v1/search` is the same
   API the other apps get.

Steps 1–4 and the decisions above are the first version; step 5 waits
for tiny-files and step 6 for groups in tiny-auth.
