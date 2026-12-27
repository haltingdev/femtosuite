-- Who is mailed before an event (ADR 90): one reminder per person and
-- event, for all its occurrences.
CREATE TABLE reminders (
    event_id   INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    person_id  INTEGER NOT NULL,
    -- Before the start; whole days count from 9:00.
    minutes    INTEGER NOT NULL,
    -- What was due up to here is dealt with. Moved on before a mail is
    -- sent, so that a crash loses one and never sends it twice.
    done_until TEXT NOT NULL,
    -- When to look again, at most a day ahead. NULL: right away, because
    -- the event or the reminder changed.
    next_at    TEXT,
    -- Failed attempts at the mail that is due.
    tries      INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (event_id, person_id)
);
CREATE INDEX reminders_next ON reminders (next_at);
