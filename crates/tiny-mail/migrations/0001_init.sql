-- tiny-mail (ADR 77): the domains the org receives mail on, what their
-- provider needs in DNS, and what the last check found. DNS itself is
-- the source of truth; the check results here are only the last look.

CREATE TABLE domains (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Lowercase, umlauts as punycode, no trailing dot.
    name          TEXT NOT NULL UNIQUE,
    -- A preset's id or 'other'.
    provider      TEXT NOT NULL,
    -- What the org entered besides the preset (JSON, tiny-mail-api's Setup).
    setup         TEXT NOT NULL,
    -- Counts changes of the setup: a check that began before one is dropped.
    version       INTEGER NOT NULL DEFAULT 1,
    created_at    TEXT NOT NULL,
    created_by    TEXT NOT NULL,
    -- When the setup last changed.
    setup_at      TEXT NOT NULL,

    checked_at    TEXT,
    delivery      TEXT NOT NULL DEFAULT 'unknown',
    checks        TEXT NOT NULL DEFAULT '[]',

    -- First time receiving, SPF and DKIM were all right.
    connected_at  TEXT,
    -- Records that were right once with this setup (JSON list of keys).
    seen_ok       TEXT NOT NULL DEFAULT '[]',
    -- Those that aren't any more, since when, and which the admins know of.
    broken        TEXT NOT NULL DEFAULT '[]',
    broken_since  TEXT,
    told          TEXT NOT NULL DEFAULT '[]'
);

-- Background jobs, one process at a time (ADR 70).
CREATE TABLE job_leases (
    name       TEXT PRIMARY KEY,
    holder     TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
