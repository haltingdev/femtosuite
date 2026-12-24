-- Permissions step 1 (plan permissions.md): the guest role, groups,
-- group members and capability grants.
--
-- `users.role` has a CHECK constraint, so allowing 'guest' means
-- rebuilding the table. sqlx runs every SQLite migration inside a
-- transaction, where `PRAGMA foreign_keys = OFF` has no effect, so
-- dropping the old table cascades into `sessions`. The sessions are
-- therefore kept in a temporary table and written back afterwards:
-- nobody is signed out by the upgrade.

CREATE TEMP TABLE sessions_backup AS SELECT * FROM sessions;

CREATE TABLE users_new (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    email      TEXT NOT NULL UNIQUE,
    name       TEXT NOT NULL DEFAULT '',
    role       TEXT NOT NULL DEFAULT 'member'
               CHECK (role IN ('admin', 'member', 'guest')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    locale     TEXT,
    time_zone  TEXT
);

INSERT INTO users_new (id, email, name, role, created_at, locale, time_zone)
    SELECT id, email, name, role, created_at, locale, time_zone FROM users;

DROP TABLE users;
ALTER TABLE users_new RENAME TO users;

INSERT INTO sessions SELECT * FROM temp.sessions_backup;
DROP TABLE temp.sessions_backup;

CREATE TABLE groups (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE group_members (
    group_id INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, user_id)
);

CREATE INDEX idx_group_members_user ON group_members(user_id);

-- Capability keys are declared in tiny_core::access::CAPABILITIES; the
-- app refuses unknown keys, the database doesn't know the list.
CREATE TABLE group_capabilities (
    group_id   INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    capability TEXT NOT NULL,
    PRIMARY KEY (group_id, capability)
);
