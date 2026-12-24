-- Deleted mail stays deleted, and a mailbox can't fill the database in
-- a day. Additive: two tables.

-- A mail whose message was deleted, with its ticket or alone. The
-- original mail goes with it (raw_mails), so this row is all that is
-- left: a SHA-256 of the key the import de-duplicates on (the
-- Message-ID), enough to recognise the mail if the mailbox is read from
-- the start again (a changed UIDVALIDITY) and nothing about it.
CREATE TABLE deleted_mails (
    mailbox_id INTEGER NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    key_hash   TEXT NOT NULL,
    deleted_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (mailbox_id, key_hash)
) WITHOUT ROWID;

-- What a mailbox stored on one day (UTC), counted in the transaction
-- that stores the mail. At the daily limit the fetch pauses until the
-- next day; `capped_at` is when that was first noticed (logged once).
CREATE TABLE mailbox_daily_usage (
    mailbox_id INTEGER NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    day        TEXT NOT NULL,
    mails      INTEGER NOT NULL DEFAULT 0,
    bytes      INTEGER NOT NULL DEFAULT 0,
    capped_at  TEXT,
    PRIMARY KEY (mailbox_id, day)
) WITHOUT ROWID;
