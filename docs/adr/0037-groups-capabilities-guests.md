# 37. Permissions: groups, capabilities, guests

- Status: accepted
- Date: 2026-12-20
- Plan: [permissions.md](../plans/permissions.md)
- Amends: [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md), [ADR 32](0032-email-tickets.md), [ADR 34](0034-tiny-wiki.md), [ADR 36](0036-tiny-files.md)

## Context

Up to now the suite knew two roles, `admin` and `member` (ADR 24), and
one record-level rule: CRM mailboxes visible to a member list (ADR 32).
Everything special was "admins only", spread over about 50 checks.
Coming apps need more: who may issue invoices, who sees pay data,
private folders and pages, and outside people (freelancers, the tax
accountant) who should see only what is shared with them. The model had
to be settled before more special cases appear.

## Decision

**Roles, groups, capabilities (tiny-auth)**
- **Three roles** in tiny-auth: `admin` (everything, all
  capabilities), `member` (everything not restricted, plus restricted
  records of their groups), `guest` (only records restricted to one of
  their groups). Admins keep seeing restricted records, so someone can
  always repair access. The stack secret keeps reading all data and
  has no capabilities.
- **Groups** are managed by admins in tiny-auth (`groups`,
  `group_members`; `/admin/groups`, REST under
  `/api/v1/admin/groups`). A read-only directory `GET /api/v1/groups`
  (session or stack secret) serves pickers; guests get only their own
  groups. Apps read it through `AuthClient::list_groups()` (stack
  secret, cached a minute). Creating a group through the client clears
  the session cache, so new memberships apply on the next request.
- **Capabilities** are named rights `app.action`, declared once in
  `tiny_core::access::CAPABILITIES` and granted to groups
  (`group_capabilities`). Admins have all. A capability nobody was
  granted behaves exactly like the admin-only check it replaced. A test
  checks that apps ask only for declared keys and that every declared
  key is checked somewhere. The keys from this ADR:
  - `crm.mailboxes.manage`, `orders.sources.manage`,
    `wiki.pages.delete`, `files.delete`: the four admin checks that
    mapped cleanly onto a capability, switched at once so grants do
    something from day one;
  - `orders.invoices.issue`: creating, changing and deleting invoices
    (web, REST, MCP); the web UI hides those buttons without it.
    Reading orders and invoices stays open to every member.
- **Guests hold no capabilities.** A guest shares a group with staff
  to see that group's records (the tax adviser in "Buchhaltung"), not
  to gain the group's powers: tiny-auth leaves their capability list
  empty and `User::can` answers no for them.
- **The session answer carries access.** `GET /api/v1/session` adds
  the user's `groups` and `capabilities`; apps cache it for 60 s, so a
  change applies everywhere within a minute (removing a user or
  "sign out everywhere" stays immediate).
- **`Caller`** gains `can(capability)`, `groups()`, `is_guest()` and
  `viewer()`; `tiny_auth_client::require_capability` replaces
  `require_admin` outside user management.

**Restricted records**
- **One rule**, `tiny_core::access::Viewer` (All | Member | Guest),
  with an SQL helper for a `<record>_groups` link table: no rows means
  open to members; rows mean only those groups. Each app applies it to
  every read path (the ADR 32 pattern); hidden records are 404s.
- **Trees** use `tiny_core::access::Tree`, built from `(id, parent)`
  rows and `(record, group)` grants and loaded per request. A caller
  sees a record when they pass every restricted record on its path (the
  record and its ancestors).
- Changing access is audited as `record.access_changed` (`app`,
  `kind`, `id`, `groups`).

**Per app**
- **tiny-files** restricts folders with `folder_groups`; files follow
  their folder. `tiny_files::access::Tree` covers listings, single
  reads, downloads, search, uploads, new folders and MCP. A guest's top
  level lists the nearest folders shared with them; loose top-level
  files are for members only.
- **tiny-wiki** restricts pages with `page_groups`; a page's
  restriction covers the pages below it. All page reads in the web UI,
  REST, MCP and the link drawer go through `tiny_wiki::access::Reader`,
  and a unit test fails if a handler calls one of `db`'s page reads
  directly.
  - Hidden pages are 404. Lists, the tree, search, backlinks (also
    those other apps ask for), "missing pages" and rendered links leave
    them out.
  - A `[[Title]]` link to a hidden page renders as plain text, without
    "create this page", so nobody makes a duplicate.
  - A save that sends no parent for a page whose parent the reader
    can't see keeps the parent; moving a page under one the reader
    can't see is 404.
  - Share links are unchanged: whoever holds one sees that page.
- **tiny-projects** restricts projects with `project_groups`; tasks
  follow their project. Projects use `tiny_core::access::Tree` with
  every project at the top level. A task without a project is open to
  members and hidden from guests. All reads in the web UI, REST and MCP
  go through `tiny_projects::access::Reader` (a unit test refuses
  direct reads from `db`); hidden projects and tasks are 404 and left
  out of lists, counts, search and the project pickers.
  - **Deleting a restricted project deletes its tasks.** Otherwise they
    would lose their project and become visible to every member.
- **CRM** mailboxes restricted to `members` are seen by the members of
  the groups in `mailbox_groups` (plus admins). The older per-user
  `mailbox_members` list still counts until an admin presses "Convert
  to groups" (also `POST /api/v1/mailboxes/convert-members`). Each list
  then becomes a tiny-auth group of the same people, named after the
  mailbox and created with the admin's own session. The mailbox
  switches in one transaction (`mailbox.members_converted`).
- **Apps ask as the user.** The CRM's "Linked tasks" (web, REST, MCP)
  call tiny-projects with the request's session token instead of the
  stack secret, so they show only tasks the user may see. Requests
  without a user token (auth off, other apps) keep the stack secret.
  The projects client calls this `with_user_token`.
- **Other apps don't issue invoices.** The stack secret holds no
  capabilities, so an app calling tiny-orders can read but not write
  invoices. No app does today; one that needs to would act as the
  signed-in user, as the CRM does for linked tasks.

**Guests, per app**
- The auth middleware turns guests away (403 for API/MCP, a redirect
  to their tiny-auth account page for browsers, which says why) unless
  the app opts in with `AuthClient::with_guests()`. An app opts in only
  once every read filters by `Caller::viewer`, so a guest can never see
  more than intended while the apps catch up. The suite search treats
  such a 403 as "nothing here", not as an app that failed.
- **tiny-files** admits guests: they see the folders shared with them.
- **tiny-wiki** admits guests. They read and edit pages shared with
  their groups and create pages below them, but not at the top level;
  they don't create or revoke share links and don't change access.
- **tiny-projects** admits guests. They see projects shared with their
  groups and work on their tasks: create, edit, change status. They
  don't create, change or delete projects, delete tasks or change
  access, and they can't move a task out of a shared project.
- **The CRM and tiny-orders** stay closed to guests.

**Migration**: the `users` table is rebuilt to allow `guest` (its
CHECK constraint). sqlx runs SQLite migrations in a transaction, where
foreign keys can't be switched off, so the sessions are kept in a
temporary table across the rebuild: nobody is signed out.

**Audit**: `group.created`, `group.renamed`, `group.deleted`,
`group.member_added`, `group.member_removed`, `capability.granted`,
`capability.revoked`, `record.access_changed`,
`mailbox.members_converted`.

**New apps** use capabilities and the restricted-record rule from their
first version (plan step 6).

## Considered

- **Fixed roles only**, and **role lists per app**: weighed on
  2026-12-19 and not chosen; groups with capabilities replace the
  scattered "admins only" checks.
- **Per-user shares** (a folder shared with one person): a group of one
  does the same and keeps one mechanism.
- **Converting CRM mailbox lists in a migration**: tiny-auth's admin
  API doesn't accept the stack secret (ADR 24), so the CRM can't create
  groups on its own. The conversion is a button that uses the admin's
  session.

## Consequences

- Granting a capability or changing a group needs no app restart and
  no deploy; it is data in tiny-auth.
- Every new restricted record type needs a link table and the shared
  rule on all its reads; tests should cover list, detail, search and
  MCP for each.
- Deleting a group drops it from every record's list; a record left
  with no group is visible to admins only (fail closed).
- CRM mailbox member lists keep working until an admin converts them
  to groups.
- Usage (bytes stored in tiny-files) is not filtered: it is the
  instance's quota. Guests don't see the meter.

## History

- 2026-12-20, step 1: roles, groups, capabilities, the session answer,
  `Caller` helpers and `tiny_core::access::Viewer`. Tree inheritance
  and record pickers were left for the first app that needed them.
- 2026-12-20, step 2: tiny-files restricted folders and admitted
  guests; the CRM moved mailbox access to groups and stayed closed to
  guests; guests lost all capabilities; apps got the group directory.
- 2026-12-20, step 3: the tree rule moved from tiny-files into
  `tiny_core::access::Tree`, shared with tiny-wiki; the wiki restricted
  pages and admitted guests.
- 2026-12-20, step 4: tiny-projects restricted projects and admitted
  guests; the CRM's linked tasks switched from the stack secret to the
  user's token.
- 2026-12-20, step 5: `orders.invoices.issue` added; tiny-orders stayed
  closed to guests. Steps 1–5 of the plan are done; step 6 is a rule for
  new apps rather than work on existing ones.
