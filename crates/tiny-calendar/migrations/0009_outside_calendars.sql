-- Calendars people keep elsewhere, as taken time in their own (ADR 95).

CREATE TABLE outside_calendars (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    person_id  INTEGER NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('address', 'google', 'microsoft')),
    -- What its owner calls it; the account for Google and Microsoft.
    name       TEXT NOT NULL,
    -- The address or the refresh token, sealed.
    secret     TEXT NOT NULL,
    created_at TEXT NOT NULL,
    -- When it was last read, and when that is to happen again.
    fetched_at TEXT,
    next_at    TEXT NOT NULL,
    tries      INTEGER NOT NULL DEFAULT 0,
    -- Why the last attempt failed, as the code of a message.
    problem    TEXT NOT NULL DEFAULT '',
    -- Events in it that couldn't be understood.
    skipped    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX outside_calendars_person ON outside_calendars (person_id);
CREATE INDEX outside_calendars_due ON outside_calendars (next_at);

-- Nothing but hours: no title ever gets here.
CREATE TABLE outside_times (
    outside_id INTEGER NOT NULL REFERENCES outside_calendars(id) ON DELETE CASCADE,
    -- Instants, or plain dates for whole days, which begin when the
    -- reader's day does. The end is exclusive.
    starts_at  TEXT NOT NULL,
    ends_at    TEXT NOT NULL,
    all_day    INTEGER NOT NULL
);
CREATE INDEX outside_times_window ON outside_times (outside_id, starts_at);

-- The organisation's own app at Google and at Microsoft.
CREATE TABLE outside_clients (
    kind          TEXT PRIMARY KEY CHECK (kind IN ('google', 'microsoft')),
    client_id     TEXT NOT NULL,
    -- Sealed.
    client_secret TEXT NOT NULL,
    tenant        TEXT NOT NULL DEFAULT ''
);
