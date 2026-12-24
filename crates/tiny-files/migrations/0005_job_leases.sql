-- Which process runs a background job right now (ADR 70,
-- tiny_core::lease): during an update two processes share the database.
CREATE TABLE job_leases (
    name       TEXT PRIMARY KEY,
    holder     TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
