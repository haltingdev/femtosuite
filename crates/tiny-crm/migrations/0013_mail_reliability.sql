-- Mail reliability. Additive: one table, one column.

-- A mail whose import failed, by its place in the mailbox's IMAP
-- folder. The fetch tries it again on the next polls; after a few
-- failures it is skipped (`skipped_at`), so one mail can't hold up the
-- mailbox, and this row is the record of it. The mail itself stays on
-- the IMAP server, untouched.
CREATE TABLE mail_ingest_failures (
    mailbox_id      INTEGER NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    uidvalidity     INTEGER NOT NULL,
    uid             INTEGER NOT NULL,
    attempts        INTEGER NOT NULL DEFAULT 1,
    error           TEXT NOT NULL DEFAULT '',
    first_failed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_failed_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    skipped_at      TEXT,
    PRIMARY KEY (mailbox_id, uidvalidity, uid)
);

-- The outbox worker claims a queued mail before sending it: set while
-- one process is sending, cleared when the outcome is stored. Two
-- processes (a release swap) can't both send the same mail.
ALTER TABLE messages ADD COLUMN claimed_until TEXT;
