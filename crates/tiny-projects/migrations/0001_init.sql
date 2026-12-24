-- Tiny Projects: initial schema
--
-- crm_contact_id / crm_deal_id are *loose* references to records in
-- tiny-crm, which lives in a separate app with its own database.
-- tiny-projects resolves their display names at read time by calling
-- tiny-crm's REST API (see src/crm.rs); there are no cross-database
-- foreign keys.

CREATE TABLE projects (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    status      TEXT NOT NULL DEFAULT 'active'
                CHECK (status IN ('active', 'archived')),
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE tasks (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id     INTEGER REFERENCES projects(id) ON DELETE SET NULL,
    title          TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'todo'
                   CHECK (status IN ('todo', 'doing', 'done')),
    priority       TEXT NOT NULL DEFAULT 'normal'
                   CHECK (priority IN ('low', 'normal', 'high')),
    due_date       TEXT, -- YYYY-MM-DD, optional
    notes          TEXT NOT NULL DEFAULT '',
    crm_contact_id INTEGER,
    crm_deal_id    INTEGER,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_tasks_project ON tasks(project_id);
CREATE INDEX idx_tasks_status ON tasks(status);
CREATE INDEX idx_tasks_due ON tasks(due_date);
