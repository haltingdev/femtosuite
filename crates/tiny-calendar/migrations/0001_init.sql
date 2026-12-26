-- tiny-calendar (ADR 79). An event is one iCalendar text with all its
-- exceptions; the columns next to it are copies to query by.

CREATE TABLE calendars (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    kind       TEXT NOT NULL CHECK (kind IN ('personal', 'team')),
    -- Empty for a personal calendar.
    name       TEXT NOT NULL DEFAULT '',
    color      TEXT NOT NULL,
    -- A tiny-auth user; personal calendars only.
    owner_id   INTEGER,
    -- What colleagues get from a personal calendar.
    share      TEXT NOT NULL DEFAULT 'busy' CHECK (share IN ('busy', 'read', 'edit')),
    -- Rises with each change of an event in it.
    seq        INTEGER NOT NULL DEFAULT 0,
    created_by INTEGER,
    created_at TEXT NOT NULL,
    deleted_at TEXT,
    CHECK ((kind = 'personal') = (owner_id IS NOT NULL))
);
CREATE UNIQUE INDEX calendars_owner ON calendars (owner_id) WHERE owner_id IS NOT NULL;

-- A team calendar without rows is open to every member (ADR 37).
CREATE TABLE calendar_groups (
    calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    group_id    INTEGER NOT NULL,
    PRIMARY KEY (calendar_id, group_id)
);

CREATE TABLE events (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    uid         TEXT NOT NULL,
    source      TEXT NOT NULL,
    -- New with each change.
    etag        TEXT NOT NULL,
    title       TEXT NOT NULL,
    -- From when to when it can have occurrences, in UTC. Whole days and
    -- times without a zone are off by the reader's zone, up to a day.
    starts_at   TEXT NOT NULL,
    -- NULL: repeats for ever.
    ends_at     TEXT,
    -- Anything in it is private.
    private     INTEGER NOT NULL,
    created_by  INTEGER,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    deleted_at  TEXT
);
-- One in the trash doesn't stop the same event from coming back.
CREATE UNIQUE INDEX events_uid ON events (calendar_id, uid) WHERE deleted_at IS NULL;
CREATE INDEX events_window ON events (calendar_id, starts_at);
CREATE INDEX events_trash ON events (deleted_at) WHERE deleted_at IS NOT NULL;

-- The last change of each event, for calendar programs that ask what is
-- new since a counter. Rows of deleted events stay.
CREATE TABLE event_changes (
    calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    uid         TEXT NOT NULL,
    seq         INTEGER NOT NULL,
    deleted     INTEGER NOT NULL,
    PRIMARY KEY (calendar_id, uid)
);
CREATE INDEX event_changes_seq ON event_changes (calendar_id, seq);

-- Background jobs, one process at a time (ADR 70).
CREATE TABLE job_leases (
    name       TEXT PRIMARY KEY,
    holder     TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
