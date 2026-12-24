-- The original mails (`.eml`) move from files under TINY_MAIL_DIR into
-- the database (ADR 65), so that a copy of the database is complete.
-- `path` is the raw_path of the row in messages or inbox_mails; an
-- accepted inbox mail shares it with its message. Existing files are
-- imported by the app (src/mail/raw.rs).
CREATE TABLE raw_mails (
    path      TEXT PRIMARY KEY,
    content   BLOB NOT NULL,
    stored_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
