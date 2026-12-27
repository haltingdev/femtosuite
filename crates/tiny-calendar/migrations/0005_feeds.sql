-- Secret addresses to subscribe to a calendar (ADR 83): one per person and
-- calendar, showing what that person may see at the time it is fetched.
CREATE TABLE feeds (
    calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    person_id   INTEGER NOT NULL,
    -- SHA-256 of the token in the address, which nobody can look up again.
    token_hash  TEXT NOT NULL UNIQUE,
    created_at  TEXT NOT NULL,
    -- When a program last fetched it, to about an hour.
    used_at     TEXT,
    PRIMARY KEY (calendar_id, person_id)
);
