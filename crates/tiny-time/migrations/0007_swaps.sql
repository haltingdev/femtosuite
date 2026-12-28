-- Taking open shifts and swapping (ADR 101).

-- A mail about a request goes to whoever published the week last.
ALTER TABLE roster_weeks ADD COLUMN publisher_id INTEGER;

-- Published shifts their people would like to give away. `terms` is the
-- shift as it was then: an offer ends when the shift changes.
CREATE TABLE roster_offers (
    shift_id INTEGER PRIMARY KEY,
    terms    TEXT NOT NULL                              -- JSON: [Shift]
);

CREATE TABLE roster_requests (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Who wants the shift.
    user_id  INTEGER NOT NULL,
    shift_id INTEGER NOT NULL,
    -- The shift, and the one given for it, if any, as they were then.
    terms    TEXT NOT NULL,                             -- JSON: [Shift] or [Shift, Shift]
    -- Whoever has the shift agrees; from then on it is up to a planner.
    agreed   INTEGER NOT NULL,
    UNIQUE (shift_id, user_id)
);

-- Mails about them that still have to go out.
CREATE TABLE roster_messages (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    -- The request it asks about, as long as there is something to decide.
    request_id INTEGER,
    kind       TEXT NOT NULL CHECK (kind IN ('asked', 'swap', 'declined', 'lapsed')),
    user_id    INTEGER NOT NULL,                        -- who gets it
    about_id   INTEGER NOT NULL,                        -- who wants the shift
    terms      TEXT NOT NULL,
    tries      INTEGER NOT NULL DEFAULT 0,
    next_at    TEXT NOT NULL                            -- RFC 3339 UTC, not before this
);
