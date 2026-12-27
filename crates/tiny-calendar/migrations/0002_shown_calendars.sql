-- Which calendars a person has switched on or off in the week and the
-- month. Without a row, their own and team calendars show and those of
-- colleagues don't.
CREATE TABLE shown_calendars (
    person_id   INTEGER NOT NULL,
    calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    shown       INTEGER NOT NULL,
    PRIMARY KEY (person_id, calendar_id)
);
