-- Passwords for programs that can't sign in with a link (ADR 92), such as
-- the calendar on a phone. Made by the person, one per device, and good
-- for one thing only.
CREATE TABLE app_passwords (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- What the person calls the device.
    name        TEXT NOT NULL,
    scope       TEXT NOT NULL CHECK (scope IN ('calendar')),
    -- SHA-256; the password is shown once and is random, not chosen.
    secret_hash TEXT NOT NULL UNIQUE,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    -- When a program last used it, to about an hour.
    used_at     TEXT
);
CREATE INDEX idx_app_passwords_user ON app_passwords(user_id);
