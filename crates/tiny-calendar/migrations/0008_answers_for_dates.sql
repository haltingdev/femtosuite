-- Answers to single dates of a series (ADR 93), beside the one for all of
-- it in `event_guests`. An answer for the whole series replaces them.
CREATE TABLE guest_dates (
    guest_id    INTEGER NOT NULL REFERENCES event_guests(id) ON DELETE CASCADE,
    -- Which date, as in `OccurrenceId`: when it was meant to be.
    occurrence  TEXT NOT NULL,
    -- 'accepted', 'maybe' or 'declined'
    answer      TEXT NOT NULL,
    answered_at TEXT NOT NULL,
    -- Whoever invited them is to hear of it, from `next_at` on.
    tell        INTEGER NOT NULL DEFAULT 0,
    next_at     TEXT NOT NULL,
    tries       INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (guest_id, occurrence)
) WITHOUT ROWID;
CREATE INDEX guest_dates_due ON guest_dates (next_at) WHERE tell = 1;

-- What belongs in the colleague's calendar: 1, the event without the dates
-- they declined; 0, only the dates they accepted. It outlasts a new time,
-- which sets `answer` back to 'open'.
ALTER TABLE event_guests ADD COLUMN whole INTEGER NOT NULL DEFAULT 0;
UPDATE event_guests SET whole = 1 WHERE copy_id IS NOT NULL OR answer IN ('accepted', 'maybe');
