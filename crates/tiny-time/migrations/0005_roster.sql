-- Shift rosters (ADR 99). `shifts` is what planners work on;
-- `published_shifts` is what everyone else reads, replaced a week at a
-- time.

CREATE TABLE roster_positions (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    name     TEXT NOT NULL COLLATE NOCASE UNIQUE,
    -- Not offered any more, but still named on shifts that have it.
    archived INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE shifts (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id       INTEGER,                              -- NULL: nobody yet
    date          TEXT NOT NULL,                        -- YYYY-MM-DD, the day it starts
    start_time    TEXT NOT NULL,                        -- HH:MM, local
    end_time      TEXT NOT NULL,                        -- before the start: the next day
    break_minutes INTEGER NOT NULL DEFAULT 0,
    position_id   INTEGER REFERENCES roster_positions(id),
    note          TEXT NOT NULL DEFAULT ''
);
CREATE INDEX idx_shifts_date ON shifts(date);

-- The id is the shift's; a shift that moved to another week can stand in
-- both until the first one is published again.
CREATE TABLE published_shifts (
    id            INTEGER NOT NULL,
    user_id       INTEGER,
    date          TEXT NOT NULL,
    start_time    TEXT NOT NULL,
    end_time      TEXT NOT NULL,
    break_minutes INTEGER NOT NULL,
    position_id   INTEGER REFERENCES roster_positions(id),
    note          TEXT NOT NULL
);
CREATE INDEX idx_published_shifts_date ON published_shifts(date);

CREATE TABLE roster_weeks (
    week         TEXT PRIMARY KEY,                      -- 2026-W51
    -- Counts every change, so nobody publishes what they haven't seen.
    revision     INTEGER NOT NULL DEFAULT 0,
    published_at TEXT,                                  -- RFC 3339 UTC
    published_by TEXT NOT NULL DEFAULT ''
);

-- Mails that still have to go out after publishing.
CREATE TABLE roster_notices (
    week       TEXT NOT NULL,
    user_id    INTEGER NOT NULL,
    -- The week had been published before.
    again      INTEGER NOT NULL,
    -- When it was published; a newer one replaces the mail.
    created_at TEXT NOT NULL,
    tries      INTEGER NOT NULL DEFAULT 0,
    -- RFC 3339 UTC, not before this.
    next_at    TEXT NOT NULL,
    PRIMARY KEY (week, user_id)
);

-- Of several processes on this database one sends them (ADR 70).
CREATE TABLE job_leases (
    name       TEXT PRIMARY KEY,
    holder     TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
