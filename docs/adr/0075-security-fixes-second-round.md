# 75. Security review, second round: tokens kept as hashes, reads as the person, deleted mail gone, MCP behind a proxy

- Status: accepted
- Date: 2026-12-25
- Extends: [ADR 74](0074-security-review-before-opening.md)
- Amends: [ADR 18](0018-order-sources.md), [ADR 27](0027-production-on-a-vps.md), [ADR 34](0034-tiny-wiki.md), [ADR 38](0038-tiny-time.md), [ADR 56](0056-billing-runs.md), [ADR 65](0065-raw-mail-in-the-database.md)

## Context

The review of ADR 74 left smaller findings on the backlog. This round
fixes those that need no decision about the product. What is still
open is in the [backlog](../BACKLOG.md).

## Decision

### 1. Order sources (tiny-orders)

- **The ingest token is stored as a hash** (`sha256:<hex>` in the same
  column; the token is 256 random bits, so a plain hash is enough). It
  is shown once: in the answer to "Add source" and to "New token", on
  the page and in the API. Afterwards the page shows the curl example
  with a placeholder. Tokens of an earlier release are hashed at
  startup (`db::hash_plain_ingest_tokens`; SQLite has no SHA-256 for a
  migration) and keep working.
- **The ingest route answers 401 for an unknown source and for a wrong
  token alike,** after the same work, so it doesn't tell which ids exist.
- **Reading sources needs `orders.sources.manage`** in the REST API and
  in MCP, as on the page.
- **Fetch tokens are still stored as they are.** Sealing them needs a
  key for tiny-orders (see "Considered").

### 2. Billing reads hours as the person (tiny-orders)

A preview and a run read the billable hours from tiny-time with the
session of the person who asks (`billing::Reader`), no longer with the
stack secret. tiny-time leaves out projects that person can't see, so
a run bills only what they may see. Marking entries billed and giving
them back stays the stack's call: tiny-time takes that from no person.

### 3. Deleted mail is gone, and a mailbox has a daily limit (tiny-crm)

- **Deleting a ticket or a message deletes its original mail** from
  `raw_mails` in the same transaction, and strips the triage inbox's
  copy as retention does. Deleting a mailbox deletes the originals only
  its inbox named.
- **A hash of the Message-ID stays** (`deleted_mails`), so a mailbox
  read from the start again (a changed UIDVALIDITY) doesn't bring the
  mail back as a new ticket.
- **IMAP has timeouts:** 60 s for a command, 300 s for one message. A
  poll that times out fails like any other and is tried again.
- **A daily limit per mailbox:** `TINY_MAIL_DAILY_MAX_MAILS` (default
  5000) and `TINY_MAIL_DAILY_MAX_BYTES` (default 1 GiB); 0 turns one
  off. At the limit the fetch pauses until the next day (UTC). Nothing
  is lost: the rest stays on the server, and `last_uid` doesn't move.
  The mailboxes page says so, and `mailbox.daily_limit_reached` is
  logged once a day.

### 4. The wiki (tiny-wiki)

- **`class` in a page's HTML is limited to the wiki's own classes:**
  the link classes (`wiki-link`, `is-suite`, `is-wiki`, `is-missing`,
  `is-unresolved`, `is-internal`) on `a` and `span`, and `language-*`
  on `code`. A page can no longer draw the suite's buttons and notices.
- **An edit through MCP is recorded with the person** who made it, as
  in the REST API (`stack` for the stack secret, `dev` without sign-in).

### 5. MCP

- **The endpoint answers under the app's own names.** The MCP library
  refuses a `Host` it doesn't know and knows only the loopback names,
  so behind a proxy every request got 403. `tiny_core::mcp::allowed_hosts`
  allows the loopback names, the hosts of `TINY_<ID>_URL` and
  `TINY_<ID>_PUBLIC_URL`, and what `TINY_MCP_ALLOWED_HOSTS` adds.
- **An error that is not the client's fault says "internal error".**
  The cause (a database message, a path) goes to the log.

### 6. Smaller ones

- **tiny-time's CSV exports** put a `'` before a text cell that starts
  with `=`, `+`, `-`, `@`, a tab or a carriage return, so a spreadsheet
  doesn't run it as a formula. Numbers the export formats are left
  alone.
- **tiny-auth serves the shared search and panel routes to signed-in
  people only** (`tiny_ui::suite_signed_in_routes`). What the sign-in
  page needs stays open (`suite_public_routes`).
- **tiny-ui's command cache holds 256 entries** and drops the oldest.

### 7. Deployment

- **`deploy/backup.sh`:** `umask 077` and snapshots `0600`; it reads
  the keys it needs from `deploy/.env` and no longer runs that file as
  shell; the bucket's key reaches rclone through the environment, not
  the command line; the rclone image is pinned by tag and digest. Copies
  that leave the machine must be encrypted (`docs/deployment.md`).
- **App containers drop all capabilities** and set `no-new-privileges`.
  Caddy keeps `NET_BIND_SERVICE`. The repair commands in
  `docs/deployment.md` that run as root add back the capabilities they
  need.
- **The validator downloads** in `scripts/kosit.sh` and
  `scripts/pdfa-check.sh` are checked against a SHA-256, and their Java
  image is pinned by digest. Dependabot watches the editor's npm
  packages.

## What people notice

- An ingest token can be read only right after it is made. Who lost it
  makes a new one and gives it to the shop.
- A script that lists order sources needs a person with
  `orders.sources.manage`.
- Someone who issues invoices no longer sees hours of projects that are
  restricted for them, and a run leaves those unbilled.
- A project, task or person whose name starts with `-`, `+`, `=` or `@`
  has a `'` in front in a CSV export.
- Wiki pages with hand-written HTML lose classes other than the wiki's
  own; the text and links stay.
- Old wiki revisions made through MCP still say "mcp".
- Backups are readable by the user who runs the script only.

## Considered

- **Sealing fetch tokens now.** tiny-crm seals mailbox secrets with
  `TINY_CRM_SECRET_KEY`. tiny-orders would need that key or one of its
  own, which is a new setting for every operator, or a key derived from
  the stack secret, which changes when that secret is rotated (ADR 68).
  Left open until that is decided.
- **`read_only` containers and images pinned by digest in compose.**
  Not without a Docker host to try them on: an app that can't write a
  temporary file fails at run time, not at start.
- **No record of deleted mail.** Then a mailbox whose UIDVALIDITY
  changes brings deleted tickets back. The hash says nothing about the
  mail.
- **Adding the wiki's link classes after sanitising,** so hand-written
  HTML can't imitate a suite link either. The imitation is a dotted
  underline; left as it is.

## Consequences

- After a rollback to a release before this one, pushes to an order
  source get 401 until the new release runs again or a new token is
  made: the old release compares the stored hash with the token.
- The cause of an MCP error is in the app's log, no longer in the
  client's.
- Tried on a Docker host on 2026-12-25: the images build, the seven
  apps run healthy without capabilities (uploads to the bucket
  included), Caddy serves https with `NET_BIND_SERVICE` only, the
  restore and `chown` commands work with the capabilities they add and
  fail without, and `deploy/backup.sh` writes its snapshots and the
  bucket copy. The script needs `shuf` (coreutils), so it runs on Linux,
  not on macOS.
