-- Tiny Auth: initial schema (ADR 17).
--
-- One auth database per stack. All apps in the stack validate session
-- cookies against tiny-auth's REST API; this database is only ever
-- touched by tiny-auth itself.
--
-- Tokens (session + magic link) are stored as SHA-256 hashes; the raw
-- token only ever exists in the cookie / email link.

CREATE TABLE users (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    email      TEXT NOT NULL UNIQUE,
    name       TEXT NOT NULL DEFAULT '',
    role       TEXT NOT NULL DEFAULT 'member'
               CHECK (role IN ('admin', 'member')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    expires_at TEXT NOT NULL
);

CREATE INDEX idx_sessions_user ON sessions(user_id);

CREATE TABLE magic_tokens (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    token_hash TEXT NOT NULL UNIQUE,
    code_hash  TEXT NOT NULL,
    email      TEXT NOT NULL,
    purpose    TEXT NOT NULL DEFAULT 'login'
               CHECK (purpose IN ('login', 'invite')),
    name       TEXT NOT NULL DEFAULT '',
    next_url   TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    expires_at TEXT NOT NULL,
    used_at    TEXT
);

CREATE INDEX idx_magic_email ON magic_tokens(email);
