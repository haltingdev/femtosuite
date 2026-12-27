-- Passwords for the programs on a person's own devices (ADR 83), such as
-- a sync client. Each is made for one device and one purpose, is stored
-- as a hash like every other secret, and opens nothing else.

CREATE TABLE device_passwords (
    -- AUTOINCREMENT: the number names the device in audit lines, so it
    -- is never given to another one.
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id       INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- What the password is good for: `files`.
    purpose       TEXT NOT NULL,
    name          TEXT NOT NULL,
    password_hash TEXT NOT NULL UNIQUE,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    last_used_at  TEXT
);
CREATE INDEX device_passwords_user ON device_passwords(user_id);

-- A program that asks to be let in. It holds the poll token; the person
-- opens a page with the page token and approves. The password is only
-- made when the program fetches it, so it is never stored here.
CREATE TABLE device_requests (
    page_token_hash TEXT PRIMARY KEY,
    poll_token_hash TEXT NOT NULL UNIQUE,
    purpose         TEXT NOT NULL,
    name            TEXT NOT NULL,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    expires_at      TEXT NOT NULL,
    approved_by     INTEGER REFERENCES users(id) ON DELETE CASCADE
);
