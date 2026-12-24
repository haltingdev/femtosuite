# 71. Tags on tickets and deals

- Status: accepted
- Date: 2026-12-24
- Amends: [ADR 49](0049-crm-tags-ticket-category-priority-history.md)
- Extends: [ADR 35](0035-suite-search.md), [ADR 37](0037-groups-capabilities-guests.md)

## Context

Companies and contacts have tags (ADR 49). A ticket has one category and
a priority, a deal has a stage. Neither could be marked with anything
else, such as "on site" or "framework contract", and listed by it.

## Decision

- **Tickets and deals get tags that work like the others.** Anyone
  creates one while tagging, names are matched ignoring case, admins
  rename, merge and delete them on the settings page, and the suite
  search finds a record by its tags. A ticket keeps its one category:
  reports count by that.
- **Each kind of record has its own set** (scopes `ticket` and `deal`),
  as companies and contacts do.
- **The new scopes are in a second table, `work_tags`.** `tags.scope` has
  a CHECK for the two old scopes. SQLite can't widen it without
  rebuilding the table, and migrations only add. Ids in `work_tags`
  start above a billion, enforced by a CHECK, so `/tags/{id}` still
  names one tag. The app picks the table by scope or by id; nobody
  outside `db.rs` sees two.
- **A ticket tag shows only to people who see a ticket with it.** Counts
  cover the visible tickets, and a tag that is only on hidden tickets is
  left out of lists, pickers and hints, and is "not found" by id. Its
  name can say what the ticket is about. An unused tag shows to
  everyone. Deals have no such limit.
- **Tag changes are not in the ticket's history.** The history records
  status, category and priority, which reports and later suggestions
  build on. Company and contact tags have no history either.
- **Interfaces:**
  - Web: a tag field in the ticket and deal forms, tags under the
    subject or title in lists, a tag picker in the ticket list's filter,
    `/deals?tag=`, two groups on the settings page.
  - REST: `PUT /tickets/{id}/tags`, `PUT /deals/{id}/tags`; `tag` in
    `GET /tickets` and `GET /deals`; `tags` in both records;
    `GET /tags?scope=ticket|deal`.
  - MCP: `set_ticket_tags`, `set_deal_tags`; `tag` in `list_tickets` and
    `list_deals`; the new scopes in `list_tags`.

## Considered

- **Rebuilding `tags` without the CHECK**: one table, but the rebuild
  drops a table that others reference, which the migration rule forbids.
- **One set of tags for all records**: company types would show up in
  the ticket picker (ADR 49 decided against it for contacts).

## Consequences

- Renaming, merging or deleting a tag also changes it on tickets the
  admin of the settings can't see. The count they confirm covers only
  the visible ones.
- Someone who types a name that exists only on hidden tickets gets that
  tag, in its existing spelling.
- A future kind of record adds its scope to `work_tags` without another
  table for the names.
