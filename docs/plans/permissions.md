---
title: Permissions and roles across the suite (groups, capabilities, guests)
status: done
created: 2026-12-19
started: 2026-12-20
done: 2026-12-20
adrs: [37]
notes:
---

# Plan: permissions and roles

## Goal

One permission model for every app, settled before more apps and
per-app special cases pile up:

- **Groups** of users (Sales, Accounting, Freelancer Müller …), managed
  by admins in tiny-auth.
- **Capabilities**: named rights per app (issue invoices, see pay data,
  delete files) granted to groups, instead of "admins only" scattered
  through the code.
- **Restricted records**: a folder, wiki page, project or mailbox can be
  limited to groups. Everything stays open to all members by default,
  as today.
- **Guests**: external people (freelancers, the tax accountant) who see
  nothing except what is shared with their groups.

Decided on 2026-12-19: groups + capabilities (not fixed
roles only, not role lists per app); guests are part of the design from
the start; the first step delivers groups and private folders in
tiny-files.

## Where we are

- tiny-auth has `users.role` = `admin | member` (ADR 17, 24). The
  middleware puts a `Caller` into every request: `User(User)`, `Stack`
  (stack secret, all data, not admin), `AuthDisabled` (dev, admin),
  `Public` (open paths such as wiki share links).
- About 50 `require_admin` / `is_admin()` checks across crm, orders,
  wiki, files and auth: configuration (mailboxes, order sources),
  deleting (wiki pages, files), user management.
- One record-level rule exists: CRM mailboxes with
  `visibility = members` and a member list of user ids (ADR 32),
  enforced by `db::Viewer::ticket_visible`, one SQL condition on every
  ticket read; a hidden ticket is a 404.
- Apps call each other with the **user's own token** for anything shown
  to a user (suite links, search, backlinks; ADR 17, 34, 35), so a rule
  enforced in the owning app holds everywhere. Background jobs use the
  stack secret.
- Session validation is cached for 60 s in every app
  (`tiny-auth-client`).

## Model

### Account types (`users.role`)

| Role | Sees | Notes |
|------|------|-------|
| `admin` | everything, all capabilities | manages users, groups, grants |
| `member` | everything not restricted, plus restricted records of their groups | today's default |
| `guest` | **only** records restricted to one of their groups; apps without such a record are hidden | new |

Admins see restricted records too (as with mailboxes today): there is
always someone who can fix access. The stack secret keeps reading all
data (background jobs) and has no capabilities.

### Groups

- tiny-auth tables `groups (id, name)` and `group_members (group_id,
  user_id)`; admin page "Groups" and REST under `/api/v1/admin/groups`.
- A user can be in any number of groups; guests and members alike.
- A read-only directory `GET /api/v1/groups` (id, name; session or stack
  secret), cached by apps for pickers, like the user directory (ADR 32).

### Capabilities

- Keys `app.action`, English, stable: e.g. `files.delete`,
  `wiki.delete`, `crm.mailboxes.manage`, `orders.sources.manage`,
  `orders.invoices.issue`, later `time.pay.read`, `billing.run`.
- Declared once in a registry in `tiny-core` (key, app, label key),
  like `SUITE_APPS`, so tiny-auth can show them all and a test checks
  each app only asks for declared keys.
- Granted to groups (`group_capabilities (group_id, capability)`);
  admins have all. A capability nobody was granted behaves exactly
  like today's admin-only check, so migrating changes nothing until an
  admin grants something.
- Guests never get capabilities that imply seeing all data of an app.

### Restricted records

- Per app, a record's access is **everyone** (default) or **only these
  groups** (`<record>_groups` table: record id, group id).
- **Trees inherit** (folders, wiki pages): a record is visible only if
  the caller passes every restricted record on its path. A subfolder
  can narrow access, never widen it. Moving a record into a restricted
  folder restricts it.
- Hidden means **404**, in lists, search, backlinks, suite links, MCP,
  downloads and counts. One rule per app, in SQL, that every read
  takes (the `Viewer` pattern of ADR 32), so the compiler finds every
  read path.
- Who may restrict: admins, and members for records they can see, as
  long as one of their own groups stays in the list (nobody locks
  themselves out by accident).
- A deleted group drops out of every list; a record whose list becomes
  empty is visible to admins only (fail closed).

### Getting it to every app

- tiny-auth's session answer (`GET /api/v1/session`) adds `groups`
  (ids) and `capabilities` (resolved keys) to `User`. Apps already
  cache it for 60 s, so a change applies within a minute; removing a
  user or "sign out everywhere" stays immediate.
- `Caller` gains `can(cap)`, `groups()`, `is_guest()`; `require_admin`
  stays for user management only, everything else becomes
  `require(cap)`.
- A shared `tiny_core::access::Viewer` (All | Member{groups} |
  Guest{groups}) with helpers that build the SQL condition for a
  `<record>_groups` table and for tree paths, so each app writes the
  rule once.
- The app picker, navbar and search skip apps a guest has nothing in
  (each app answers a cheap "anything visible?" check).

### Audit

`group.created`, `group.renamed`, `group.deleted`,
`group.member_added`, `group.member_removed`, `capability.granted`,
`capability.revoked`, `record.access_changed` (app, kind, id, groups).

## Steps

1. **tiny-auth and the shared pieces** (done 2026-12-20, ADR 37).
   `guest` role; groups, members, capability grants (migration, admin
   UI, REST, audit); capability registry in tiny-core; `groups` and
   `capabilities` in the session answer; `Caller` helpers;
   `tiny_core::access::Viewer` with an SQL helper; group directory.
   Deviation: the four admin checks that map cleanly onto a capability
   were switched right away (`crm.mailboxes.manage`,
   `orders.sources.manage`, `wiki.pages.delete`, `files.delete`), so
   the grants do something from day one; behaviour is unchanged until
   an admin grants one. Added: apps turn guests away until they opt in
   with `AuthClient::with_guests()`.
2. **tiny-files: private folders** (done 2026-12-20, ADR 37 amendment).
   `folder_groups`, inherited along the
   path; listing, search, downloads, MCP and usage filtered; "Access"
   control in the folder header (Everyone / Only these groups) and a
   lock on restricted rows; `files.delete` replaces the admin check;
   guests see the folders shared with them and nothing else. CRM
   mailbox members migrate to groups (one group per `members`
   mailbox, same users), `crm.mailboxes.manage` replaces the admin
   check, and guests are kept out of the CRM.
   Deviations: usage (bytes stored) is not filtered, it is the
   instance's quota, but guests don't see the meter. The CRM conversion
   is a button for admins ("Convert to groups" on the mailbox list,
   also `POST /api/v1/mailboxes/convert-members`), not an automatic
   migration: tiny-auth's admin API doesn't accept the stack secret
   (ADR 24), so the CRM acts with the admin's own session. Until then
   the older lists still count.
3. **tiny-wiki** (done 2026-12-20, ADR 37 amendment): page access with
   inheritance, backlinks and suite links filtered, `wiki.delete`;
   public share links stay as they are (explicit, revocable).
   Added: guests are let into the wiki (shared pages only, no
   top-level pages, no share links); the tree rule moved to
   `tiny_core::access::Tree`, shared with tiny-files.
4. **tiny-projects** (done 2026-12-20, ADR 37 amendment): share a
   project with groups, the main way to give a freelancer (guest)
   access to their tasks.
5. **tiny-orders** (done 2026-12-20, ADR 37 amendment):
   `orders.sources.manage`, `orders.invoices.issue`; closed to guests.
6. New apps (time tracking, customer billing) use capabilities from
   their first version (`time.pay.read`, `billing.run`).

Each step ends with an ADR amendment where it settles something; the
model itself becomes a new ADR (amends 24, 32) with step 1.

## Open questions (with a default)

- **Can members create groups?** Default: no, admins only. Members
  pick from existing groups when restricting a record.
- **Per-user shares** (share a folder with one person, not a group)?
  Default: no; a group of one does it and keeps one mechanism.
- **Guests in the user directory** (assignee pickers, mentions)?
  Default: guests see only members of their own groups; members see
  everyone.
