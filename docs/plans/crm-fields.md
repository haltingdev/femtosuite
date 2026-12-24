---
title: CRM fields for sorting and deciding (tags, ticket category and priority, primary contact)
status: done
created: 2026-12-20
started: 2026-12-20
done: 2026-12-21
adrs: [49]
notes:
---

# Plan: CRM fields for sorting and deciding

Records in tiny-crm can't be sorted into kinds yet: a company has only a
name, a ticket only subject, status and mailbox. The backlog asks for
company types (*Schule*, *öffentliche Stelle*, *Firma* …), contact tags
and primary contacts. The decision-model plan
([decision-models.md](decision-models.md)) needs the same thing for
tickets: fields that people set by hand today, so that every value they
set becomes training data, and that a model may later *suggest*.

## Where we are

- Schema (`crates/tiny-crm/migrations/`): `companies (id, name)`,
  `contacts (company_id, name, email, phone, notes, source …)`,
  `tickets (contact_id, subject, status, mailbox_id, requester_* …)`.
  No tags, no categories, no priority, no change history anywhere in the
  suite.
- Editing follows ADR 7: list → modal/page; no inline cell edits
  (amendment 2026-12-18). Status on a ticket has its own small form
  (`POST /web/tickets/{id}/status`), mirrored in REST and MCP
  (`set_ticket_status`).
- Validation lives in the contract crate (`tiny-crm-api`, ADR 4); every
  user-facing string goes through Fluent (ADR 30); search indexes
  records via triggers (ADR 35).

## What we add

| Record | Field | Shape | Why |
|---|---|---|---|
| Company | **tags** | many per company, from a shared list | company types (backlog); filter lists |
| Contact | **tags** | many per contact, from a shared list | backlog; e.g. *Entscheider*, *Buchhaltung* |
| Company | **primary contact** | one contact of that company, optional | backlog; default addressee |
| Ticket | **category** | one per ticket, optional, from a managed list | the `topic` decision; reports |
| Ticket | **priority** | fixed: `low`, `normal` (default), `high`, `urgent` | the `urgency` decision; list sort |
| Ticket | **history** | who changed status, category, priority, when, from → to | visible on the ticket; the training data |

Ticket *category* is single-choice on purpose: a topic decision picks
one option, and reports count one category per ticket. Tags stay free
and many-valued.

## Options

### Tags: one table per kind, or one shared table

| Option | How | For | Against |
|---|---|---|---|
| **A. Shared `tags` with a `scope`** (`company`, `contact`, later `ticket`, `deal`) and one link table per kind | One settings page, one tag picker component, one search rule | Scopes keep company types out of the contact picker; same code for every kind | One more column to filter on everywhere |
| B. `company_tags`, `contact_tags` as separate tables | Simplest SQL | Duplicated UI and API for each kind |

Recommendation: **A**.

### Who creates tags and categories

| Option | For | Against |
|---|---|---|
| **Tags: anyone creates one while tagging** (type a new name in the picker); admins rename, merge, delete in settings | No detour through settings; tags grow with use | Duplicates (*Schule* / *Schulen*) need the merge action |
| **Categories: admins only**, in settings | A short, stable list is what reports and a model need | Users must ask an admin for a new one |

Recommendation: as in the table — free tags, managed categories.

### Change history

| Option | For | Against |
|---|---|---|
| **A. `ticket_events`** (ticket, field, old, new, user, at) written by every change of status, category, priority, from web, REST and MCP | Shown as a timeline on the ticket; exactly the "who set what" a decision model learns from; a later `source = suggestion` column records accepted suggestions | Every write path must log (one helper in `db.rs`) |
| B. No history now | Less code | The training data the plan wants is lost until it is added |

Recommendation: **A**, tickets only for now.

## Decisions (2026-12-20)

- Company types are **tags** (option A, shared `tags` table with a scope),
  not a separate type field.
- Tickets get **one category** from an admin-managed list and a fixed
  **priority**; no ticket tags for now.
- **Anyone creates tags** while tagging; admins rename, merge, delete.
  Categories are admin-only.
- **Ticket history now** (`ticket_events`).

## Steps

1. **Migration `0010_tags_and_ticket_fields.sql`**: `tags (id, scope,
   name, name_key, UNIQUE(scope, name_key))` (the key is lowercased in
   Rust: `NOCASE` folds only ASCII), `company_tags`,
   `contact_tags`; `companies.primary_contact_id`; `ticket_categories
   (id, name, position, archived)`; `tickets.category_id`,
   `tickets.priority` with a CHECK; `ticket_events`. Search triggers
   index tag names with the record.
2. **Contract (`tiny-crm-api`)**: types and validation (tag name length,
   priority values, primary contact belongs to the company).
3. **Settings**: tag list per scope (rename, merge, delete) and ticket
   categories (add, rename, reorder, archive), admin only.
4. **Companies and contacts**: tag picker in the create/edit forms, tags
   as chips in lists and on the detail page, filter by tag; primary
   contact select on the company form, marked in its contact list.
5. **Tickets**: category and priority next to status on the ticket page
   (same small form as status), shown and sortable in the list, set
   when creating by hand; mail ingest leaves them empty / `normal`.
   History timeline on the ticket page.
6. **REST and MCP**: fields in the read types; set category/priority
   (like `set_ticket_status`), tag and untag; list filters.
7. **Fluent strings** (de + en), tests, UI review of the new surfaces,
   ADR.

Out of scope: tags on tickets and deals, custom fields, automatic
suggestions (that is decision-models.md).

## Outcome (2026-12-21)

Shipped as [ADR 49](../adr/0049-crm-tags-ticket-category-priority-history.md).
Differences from the steps above:
- Category and priority are set in the ticket's edit dialog, not in a
  separate small form next to the status buttons. The ticket page shows
  them in its header line.
- The ticket list filters by category and priority, but does not sort
  by them yet.
- There is no company detail page, so the primary contact is chosen in
  the company's edit dialog and not marked anywhere else yet.
- The settings page is visible to everyone; only changes need
  `crm.settings.manage`.
- Tests: `crates/tiny-crm/tests/crm_fields.rs`, plus the reopen-by-mail
  entry in `tests/mail_ingest.rs`. The UI review of the new surfaces is
  still open (backlog).

Follow-ups shipped on 2026-12-21 (see ADR 49, "Follow-ups"): sorting
the ticket list by priority, the company page that marks the primary
contact, and the history refreshing after a status click. Tests in
`crm_fields.rs`. Tags on tickets and deals stay open.
