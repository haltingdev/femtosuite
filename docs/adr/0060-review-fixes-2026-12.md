# 60. Review fixes, December 2026: guests and the CRM, invoice guards, reminders, mail that can't block or double

- Status: accepted
- Date: 2026-12-21
- Amends: [ADR 15](0015-invoice-integrity.md), [ADR 26](0026-invoice-lifecycle.md), [ADR 32](0032-email-tickets.md), [ADR 37](0037-groups-capabilities-guests.md), [ADR 38](0038-tiny-time.md), [ADR 45](0045-files-attachments-versions-trash.md), [ADR 56](0056-billing-runs.md), [ADR 57](0057-payment-reminders-and-recurring-invoices.md)

## Context

A review of the whole suite found places where a rule from an earlier
ADR held in the usual case but not at its edges:

- **Guests saw CRM data through tiny-projects.** The CRM is closed to
  guests (ADR 37), but tiny-projects reads it with the stack secret,
  which sees everything. A guest got the contact and deal pickers on the
  task form, could link a task to any contact or deal id, and got the
  names back.
- **A draft could be deleted after it was issued.** Deleting checked
  "is a draft" on a copy read earlier and then deleted by id. Issued in
  between, the invoice was gone (ADR 15 says never).
- **A reminder request sent twice escalated.** "Send the next level"
  has no memory of which level the person meant; a double click or two
  requests at once sent the payment reminder and the first dunning
  notice together.
- **A cancelled draft kept what it held.** Its hours stayed billed in
  tiny-time and its order could never be invoiced again.
- **Anyone who may issue invoices could mark hours billed** in
  tiny-time directly, for any invoice id, or give back the hours of an
  issued invoice.
- **One mail could stop a mailbox.** A mail whose import failed ended
  the fetch round, every round, at the same mail. A panic in one
  mailbox's fetch ended the poller for all.
- **The outbox could send a reply twice** when two processes ran it at
  once (a release swap), and the triage inbox could store a mail twice.
- **Files uploaded to a record were open to every member** through the
  suite search, whoever may see the record.

## Decision

**Guests and the CRM (tiny-projects)**

- The reader decides, in one place each: `CrmLink::enrich` returns
  tasks without names for a guest; the pickers and CRM columns are not
  rendered for a guest; a project's customer name is not shown to a
  guest.
- A guest neither sets nor clears a task's CRM link
  (`Reader::crm_links`): a new task of theirs has none, an edited one
  keeps what it has. Sending another id is a 400 on REST, MCP and the
  web form. Sending the same ids back, or none, is fine, so the edit
  form's hidden fields and a plain `PUT` keep working.
- The link ids themselves stay in the task JSON: they are tiny-projects'
  own data and say nothing without the CRM.
- tiny-projects keeps calling the CRM with the stack secret.

**Invoice guards (tiny-orders)**

- `db::delete_invoice` deletes `WHERE status = 'draft'` and answers
  whether it deleted. `billing::delete_draft` reports a refusal; the
  rollbacks after a failed step (`invoices::discard`) log it and leave
  the invoice.
- The database refuses too (migration 0016): a trigger aborts the
  DELETE of an invoice that isn't a draft, and one aborts an UPDATE that
  changes number, kind, corrected invoice, currency, tax case, totals,
  issue date or snapshot once the invoice has left `draft`. Status,
  order link and series may still change.
- If a draft is issued between "give the hours back" and the delete,
  the invoice stays and its hours are marked billed on it again. If
  tiny-time refuses, the audit log has `invoice.hours_not_rebilled`.

**Cancelling a draft**

- `draft → cancelled` does what deleting a draft does, except that the
  row stays: the hours go back to tiny-time first (refused with
  `billing-time-down` while tiny-time can't be reached), then one
  UPDATE sets `cancelled` and clears `order_id`, only if the invoice is
  still a draft. The order can be invoiced again.
- A cancelled draft stays as a record without a number; it can't be
  deleted or reopened.

**Reminders**

- `SendReminder.expected_level` (optional) is the level the caller
  means. If it is not the next level, nothing is sent
  (`reminder-level-changed`). The web form always sends it.
- The level after a reminder can be sent only after that reminder's
  deadline has passed: seven days (`REMINDER_DAYS`) from the day it was
  sent, in the invoice time zone (`reminder-too-early`). The reminders
  page shows the date instead of the button until then.
- A level is claimed in `invoice_reminder_claims` (primary key invoice
  and level) before the mail goes out; who doesn't get the claim sends
  nothing (`reminder-in-progress`). The claim stays when the mail was
  sent and is removed when it failed. A claim older than ten minutes
  with no sent mail behind it (the process died) can be taken over.

**Who marks hours billed (tiny-time, amends ADR 38)**

- `mark-billed` and `unbill` accept only other apps (the stack secret)
  and dev mode. tiny-orders is the only caller; it checks
  `orders.invoices.issue` itself (ADR 56). People get 403, admins
  included. Reading billable hours is unchanged.

**Mail (tiny-crm)**

- A failed import of one mail is counted in `mail_ingest_failures`
  (mailbox, UIDVALIDITY, UID). Below three attempts the round ends and
  the next poll tries again; at three the mail is skipped: `last_uid`
  moves past it, the row gets `skipped_at`, the log has
  `mail.ingest_skipped`, and the mail stays on the server unflagged and
  unmoved. A mail that goes through on a later try loses its row.
  Errors of the connection (login, IMAP) end the round as before.
- Threading looks up at most 100 Message-IDs of a mail (`In-Reply-To`,
  then `References` from the newest back).
- Each mailbox is polled in its own task; a panic is logged
  (`mailbox.fetch_panicked`) and ends only that mailbox's round.
- The outbox claims a mail (`messages.claimed_until`, 15 minutes) with
  a compare-and-set before sending and clears it with the outcome. A
  claim that ran out means the sending process died: the mail becomes
  `failed` with a text saying it may have gone out, and a person
  retries it. `outbox::send_from` is unchanged.
- The triage inbox stores a mail once per mailbox: the insert carries
  `WHERE NOT EXISTS` for the same mailbox and Message-ID, and the loser
  answers "already waiting".

**SQLite: WAL, and write transactions take the lock first (tiny-core)**

- `init_pool` opens every database in WAL mode with `synchronous =
  NORMAL` and a five-second busy timeout.
- A transaction that writes starts with `tiny_core::db::begin_write`
  (`BEGIN IMMEDIATE`). In WAL mode a plain `BEGIN` that reads first and
  writes after another connection has written fails at once with
  `SQLITE_BUSY_SNAPSHOT`; the busy timeout doesn't apply to it.
- What WAL asks of the place a database lives in:
  - Every process that opens the file runs on the same machine and
    sees the same local disk. WAL keeps its index in a shared-memory
    file beside the database (`-shm`), which doesn't work across
    machines or on a network file system. During an update two
    processes of one app open the file for a moment: both must be on
    that machine, with the same volume.
  - The `.db` file alone is no longer a copy of the database: recent
    writes are in `-wal`. A snapshot is taken with `VACUUM INTO` (as
    `deploy/backup.sh` does) or the SQLite backup API, never by copying
    the file while an app runs.
- On a hosting platform that replicates the database from its WAL the
  file is in WAL mode already, whatever the app asks for. There the
  only new part is `begin_write`, which that mode needed all along. The
  two requirements above hold there (confirmed 2026-12-22): the data
  volume is a local disk of the one host an instance lives on, both
  processes of an update run on that host, and copies are made with
  `VACUUM INTO`. Two things to keep: the busy timeout is set on every
  connection (it is, in the pool's connect options), and no migration
  takes a database out of WAL mode, not even for a moment.

**Files uploaded to a record (tiny-files)**

- The suite search and the MCP search leave out `attachment_only`
  files. Nothing else changes: see the open question below.

## Considered

- **tiny-projects acting as the signed-in user towards the CRM**, as
  the CRM does for linked tasks: the CRM client has no user-token mode,
  and the CRM turns guests away with a 403, which the availability
  check would have to tell apart from "down". The gate in tiny-projects
  is one rule and doesn't depend on it. Still worth doing for members
  once the CRM restricts records per user.
- **Hiding the CRM link ids from guests**: the edit form needs them to
  keep a link, and an id is not CRM data.
- **Deleting a cancelled draft instead of keeping it**: `PUT /status`
  answers the invoice, and a cancelled draft is visible in the list
  today.
- **Keeping the order on a cancelled draft and letting the check
  ignore it**: `invoices.order_id` is unique in the table, and
  migrations only add.
- **A unique index on successful reminder sends**: it stops the second
  log row, not the second mail, and existing double sends would break
  the migration.
- **A unique index on `inbox_mails(mailbox_id, message_id)`**: rows
  stored before this may already be double.
- **A `sending` delivery status for the outbox**: `delivery_status` has
  a CHECK that an additive migration can't widen.
- **Sending an interrupted mail again when its claim runs out**: that
  is the double send this was meant to stop.
- **Skipping a mail on its first failed import**: a locked database or
  a full disk would cost real mail.

## Consequences

- A guest's task pages show no CRM columns at all, as when the CRM is
  down.
- An invoice issued at the very moment it is deleted or cancelled
  survives. The hours are given back and re-marked in two calls, so a
  crash between them leaves them unbilled; the audit event is the trace.
- Reminder levels are at least a week apart, also over the API. A
  reminder whose process died after the mail left can be sent again
  after ten minutes; a person does that knowingly.
- A reply whose send was interrupted shows as failed although it may
  have arrived. That is the safer of the two errors.
- A skipped mail is only visible in the log and in
  `mail_ingest_failures`; the mailbox page doesn't list them yet.
- Files uploaded to a record are no longer found by search. They are
  reached from the record.

## What didn't work

- Checking "is this a draft" in the handler and trusting it at the
  write: every race above had that shape. The check now sits in the
  statement that writes, and for invoices in the database as well.
- Giving the hours back and deleting the draft can't be one
  transaction across two apps. Claiming the draft first would need a
  state between `draft` and gone, which the status CHECK doesn't have;
  so the order stays "hours back, then delete if still a draft", with
  the re-marking as repair.

- WAL with plain `pool.begin()`: the first full test run failed with
  `database is locked` (code 517) in a mail import that ran beside
  another mailbox's poll. Hence `begin_write`.

## Open: who may see a record's attachments

*Settled in [ADR 62](0062-attachments-follow-the-record.md) with option 1.*

ADR 45 decided that tiny-files applies its own rule to attachments, not
the record's: a file uploaded to a record is "seen like a top-level
file (members, not guests)". So any member who knows or guesses a
target (`crm:ticket:12`) or a file id can list and download the files
of a record they can't see: a ticket in a mailbox restricted to a group
(ADR 32, 37), a task in a restricted project, a page in a restricted
part of the wiki. Search no longer leads there; `GET
/api/v1/attachments?target=…`, `/api/v1/files/{id}`, its content and
`/d/{id}` still do.

tiny-files can't close this alone, because it doesn't know who may see
a record in another app. The options:

1. **Ask the owning app.** tiny-files calls the record's app with the
   user's session ("may this user read `crm:ticket:12`?") before it
   lists or serves an attachment-only file, and caches the answer
   briefly. Needs a small read endpoint per app (most exist: reading
   the record is the check), a client per app in tiny-files, and a rule
   for an app that is down (refuse).
2. **A signed grant.** The app that renders the panel hands the browser
   a short-lived token for the target, signed with the stack secret;
   tiny-files serves attachment-only files only with it. No calls
   between apps, but every link to a file needs the token, and links
   stop working when it runs out.
3. **Copy the record's groups onto the link** when a file is attached,
   and apply the tree rule to them. Simple to check, but wrong as soon
   as the record's access changes, and mailbox access is not only
   groups.

For a file from a folder that is attached to a record, the folder's
rule should stay (ADR 45); the question is only about
`attachment_only` files. Until this is decided, treat a file uploaded
to a restricted record as visible to all members.
