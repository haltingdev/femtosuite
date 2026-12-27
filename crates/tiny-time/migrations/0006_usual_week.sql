-- The usual week (ADR 99): shifts by weekday that new weeks are filled
-- from.

CREATE TABLE usual_shifts (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id       INTEGER,                              -- NULL: nobody yet
    weekday       INTEGER NOT NULL,                     -- 1 is Monday
    start_time    TEXT NOT NULL,                        -- HH:MM, local
    end_time      TEXT NOT NULL,                        -- before the start: the next day
    break_minutes INTEGER NOT NULL DEFAULT 0,
    position_id   INTEGER REFERENCES roster_positions(id),
    note          TEXT NOT NULL DEFAULT ''
);
