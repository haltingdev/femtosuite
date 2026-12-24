-- tiny-time (ADR 38): time entries, running timers, settings.
--
-- user_id is a tiny-auth user id; project_id/task_id (tiny-projects)
-- and crm_company_id/crm_contact_id (tiny-crm) are loose references
-- resolved at read time (ADR 5). No cross-database foreign keys.

CREATE TABLE entries (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id        INTEGER NOT NULL,
    date           TEXT NOT NULL,                       -- YYYY-MM-DD, local
    minutes        INTEGER NOT NULL CHECK (minutes BETWEEN 1 AND 1440),
    start_time     TEXT,                                -- HH:MM, local
    end_time       TEXT,
    description    TEXT NOT NULL DEFAULT '',
    project_id     INTEGER,
    task_id        INTEGER,
    crm_company_id INTEGER,
    crm_contact_id INTEGER,
    billable       INTEGER NOT NULL DEFAULT 1,
    status         TEXT NOT NULL DEFAULT 'open'
                   CHECK (status IN ('open', 'submitted', 'approved', 'billed')),
    return_note    TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_entries_user_date ON entries(user_id, date);
CREATE INDEX idx_entries_project ON entries(project_id);
CREATE INDEX idx_entries_status ON entries(status);

-- At most one running timer per user.
CREATE TABLE timers (
    user_id     INTEGER PRIMARY KEY,
    started_at  TEXT NOT NULL,                          -- RFC 3339 UTC
    description TEXT NOT NULL DEFAULT '',
    project_id  INTEGER,
    task_id     INTEGER,
    billable    INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
