# 65. Original mails are kept in tiny-crm's database

- Status: accepted
- Date: 2026-12-22
- Amends: [ADR 27](0027-production-on-a-vps.md), [ADR 32](0032-email-tickets.md), [ADR 50](0050-triage-inbox-for-shared-mailboxes.md)

## Context

tiny-crm kept every imported mail as an `.eml` file under
`TINY_MAIL_DIR`, the only state outside the SQLite files and the
tiny-files bucket. When the hosting platform moves an organisation to
another server, it takes along the databases and the bucket, nothing
else on the volume. The tickets would arrive, their original mails
would not, and "download original" would answer 404. On a single VPS
the files needed an archive of their own, restored together with the
matching database snapshot.

## Decision

- **The raw mail is a row in `raw_mails`** (`path`, `content`) in
  `tiny-crm.db`. `path` is the `raw_path` that `messages` and
  `inbox_mails` already store, with the same format. It is written in
  the transaction that stores the message, so there is never one
  without the other.
- **Existing files are imported.** At start and then hourly, tiny-crm
  copies every file a row names and the database doesn't have yet. The
  hourly run also picks up mail written by an older version that runs
  alongside during a release. Until a file is imported, it is read from
  where it is.
- **The import doesn't delete the files.** An older version still needs
  them after a rollback. Whoever runs the instance removes the folder
  later (`docs/deployment.md`).
- **Retention covers both**: 90 days after a mail was dismissed (ADR 50)
  its row goes, and its old file if there still is one.
- `TINY_MAIL_DIR` only says where the old files are. Nothing is written
  there any more, and `deploy/backup.sh` no longer archives it.

## Considered

- **An S3 bucket**, as tiny-files uses (ADR 36): tiny-crm would need its
  own bucket and keys on every installation, tiny-files or not, and a
  mail could be stored without its message or the other way round.
  ADR 36 rejected file contents in SQLite because of gigabytes of
  uploads up to 5 GB each. A mail is at most 25 MB and mostly text.
- **Sending the mails to tiny-files**: tiny-crm works without it
  (ADR 6), and mail import must not depend on another app being up.
- **A second database for mail**: keeps the main one small, but
  whoever hosts the app has to know about it, which is the mistake this
  ADR fixes, and it can't share a transaction safely in WAL mode.

## Consequences

- One copy of the database is complete; restoring tiny-crm is restoring
  one file.
- The database, its snapshots and its replicas grow with the mail,
  attachments included. If an installation reaches many gigabytes,
  moving `content` to a bucket is a change behind
  `tiny-crm/src/mail/raw.rs`.
- After a rollback, an older version answers 404 for the originals of
  mails imported since the update. They are back with the next update.
- *Amended by ADR 75*: deleting a ticket or a message deletes its
  original mail too.
