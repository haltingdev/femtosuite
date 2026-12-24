# 49. Tags, ticket category and priority, ticket history

- Status: accepted
- Date: 2026-12-21
- Amended by: [ADR 71](0071-tags-on-tickets-and-deals.md) (tags on tickets and deals)
- Plan: [crm-fields.md](../plans/crm-fields.md)
- Extends: [ADR 4](0004-validation-in-contract-crates.md), [ADR 7](0007-crud-ux-inline-cells-modals-pages.md), [ADR 35](0035-suite-search.md), [ADR 37](0037-groups-capabilities-guests.md)

## Context

Records in tiny-crm could not be sorted into kinds. A company had only a
name; a ticket had a subject, a status and a mailbox. The backlog asked
for company types (*Schule*, *öffentliche Stelle*, *Firma* …), contact
tags and a primary contact per company. The decision-model plan
([decision-models.md](../plans/decision-models.md)) found that no model
can be chosen before there is labelled data. Its first step is plain
fields that people set by hand, so that every value they set becomes
training data. Settled on 2026-12-20:
- company types are tags;
- a ticket has one category and a fixed priority;
- anyone creates tags while tagging, and admins tidy them up;
- the change history starts now.

## Decision

- **One `tags` table with a `scope`** (`company`, `contact`) and one
  link table per kind (`company_tags`, `contact_tags`). Company types
  are tags, not a separate field.
  - Tags are matched by `name_key`, the name lowercased in Rust.
    SQLite's `NOCASE` folds only ASCII, so it would treat
    *Öffentliche Stelle* and *öffentliche Stelle* as two tags.
  - The first spelling someone types is kept.
  - Lists sort tags with *ä* next to *a* and *ß* as *ss*.
- **Tags are created while tagging.** A form takes a comma-separated
  list, and the field's hint shows the tags already in use.
  - REST takes `PUT /companies/{id}/tags {tags: [...]}` (same for
    contacts); MCP has `set_company_tags` and `set_contact_tags`.
  - Limits: at most 20 tags per record and 40 characters per tag;
    commas are not allowed.
- **A primary contact per company** (`companies.primary_contact_id`).
  It must be one of that company's contacts
  (`primary-contact-invalid`). It is cleared when that contact moves to
  another company or is deleted.
- **Companies have a page** (`/companies/{id}`), linked from the
  company list, a contact's page, search hits, wiki links and
  attachments. It lists the company's contacts with the primary one
  marked and first, the tickets and deals of those contacts, its hours
  from tiny-time, attachments and wiki mentions.
- **Tickets get one optional category and a priority.**
  - Categories (`ticket_categories`) are an admin-managed list. Admins
    can add, rename, reorder and archive them. An archived category
    stays on its tickets but can't be picked any more.
  - Priority is fixed: `low`, `normal` (the default, and what mail
    ingest sets), `high`, `urgent`.
  - Both can be set when creating a ticket, in the ticket's edit
    dialog, over REST (`POST /tickets/{id}/priority` and
    `/category`) and over MCP (`set_ticket_priority`,
    `set_ticket_category`, `list_ticket_categories`).
  - The ticket list filters by both. It sorts by priority on request:
    urgent first, then high, normal and low, newest first within each.
    The list page has an "Order" picker next to the filters. REST and
    MCP's `list_tickets` take `sort=newest|priority`; anything else is
    `sort-invalid`.
- **Every change to status, category or priority goes into
  `ticket_events`.** Each entry records the field, the old and new
  value, the actor (user id and label), the time and a `source`.
  - Sources: `manual` covers web, REST and MCP. `mail` is a customer
    reply that reopens a ticket. `suggestion` is reserved for accepted
    model suggestions.
  - Setting a field to the value it already has writes nothing. Values
    set at creation, other than the defaults, are recorded.
  - The ticket page shows the history, titled *Änderungen* in German.
    REST serves it at `GET /tickets/{id}/events`, and MCP's
    `read_ticket` includes it.
  - A status click on the ticket page swaps the history in place, out
    of band with the new badge. The page always has the history slot,
    even before the first change.
- **A settings page** (`/settings`) lists the categories and both tag
  scopes, with how often each is used.
  - Everyone may look at it.
  - Changing anything there needs the new capability
    `crm.settings.manage`. That covers adding, renaming, reordering
    and archiving categories, and renaming, merging and deleting tags.
  - Edits open in a modal, following ADR 7.
  - Renaming a tag to a name that is already taken is refused with a
    hint to merge instead.
- **Search finds records by their tags.** Triggers append the tag
  names to the company's and the contact's search body, and keep it
  current when a tag is added, removed, renamed or merged (ADR 35).

## Considered

- **A tag table per kind** instead of one table with a scope:
  duplicated UI and API for each kind.
- **Categories that anyone creates, like tags**: reports and a model
  need a short, stable list.
- **Several categories per ticket**: a topic decision picks one option,
  and reports count one category per ticket.
- **No change history yet**: the training data would be lost until it
  is added.

## Consequences

- A record's tags are set as a whole list. Two people editing the
  same record at the same time can overwrite each other's tags, as
  with every other field.
- Merging tags and archiving categories keep the history readable.
  Deleting a category leaves its id in old history entries, and the
  page shows them as `#id`.
- The fields a decision model would suggest now exist, and so does
  the record of who set them. Plan
  [decision-models.md](../plans/decision-models.md) can be revisited
  once about 300 real tickets have them set.
- Not done here: tags on tickets and deals, custom fields, and orders
  and invoices on the company page (tiny-orders has no lookup by
  company for the CRM; see the backlog).

## History

- 2026-12-21: accepted. The ticket list filtered by category and
  priority but did not sort by them; there was no company page, so the
  primary contact was marked nowhere; the history appeared after a
  status click only on the next page load.
- 2026-12-21: follow-ups closed those gaps: sorting by priority, the
  company page with the primary contact, and the history swapped in
  place. The German history panel became *Änderungen*, because it had
  the same title as the conversation panel (*Verlauf*).
