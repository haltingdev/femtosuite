-- Receipts by mail (ADR 104).

-- The one mailbox that is read. No row: not set up.
CREATE TABLE mailbox (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    enabled         INTEGER NOT NULL DEFAULT 1,
    -- What people write to; shown, never used to sign in.
    address         TEXT NOT NULL,
    host            TEXT NOT NULL,
    port            INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    tls             TEXT NOT NULL CHECK (tls IN ('tls', 'starttls', 'none')),
    username        TEXT NOT NULL,
    -- Sealed with TINY_BOOKS_SECRET_KEY, slot `mailbox:password`.
    password_sealed TEXT NOT NULL,
    folder          TEXT NOT NULL,
    -- How far it was read. Mail that was there before the setup isn't.
    uidvalidity     INTEGER NOT NULL,
    last_uid        INTEGER NOT NULL,
    -- After the server numbered its mails anew: up to here they may be
    -- from before the setup, and their date decides.
    renumbered_to   INTEGER NOT NULL DEFAULT 0,
    -- A code for the settings page; empty: all is well.
    problem         TEXT NOT NULL DEFAULT '',
    polled_at       TEXT,
    saved_by        TEXT NOT NULL,
    since           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- Every mail that was looked at, so that none is taken in twice.
CREATE TABLE mails (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The SHA-256 of all of it.
    key      TEXT NOT NULL UNIQUE,
    at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    -- As the mail says; nobody has checked it.
    sender   TEXT NOT NULL,
    subject  TEXT NOT NULL,
    -- `open` until all of its files are receipts.
    outcome  TEXT NOT NULL DEFAULT 'open' CHECK (outcome IN ('open', 'taken', 'empty', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_mails_at ON mails(at);

ALTER TABLE receipts ADD COLUMN mail_id INTEGER REFERENCES mails(id) ON DELETE SET NULL;
CREATE INDEX idx_receipts_mail ON receipts(mail_id) WHERE mail_id IS NOT NULL;

-- Background jobs, one process at a time (ADR 70).
CREATE TABLE job_leases (
    name       TEXT PRIMARY KEY,
    holder     TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
