-- Calendar programs over CalDAV (ADR 84). An event's address ends in its
-- uid; this has the names of those that a program called something else.
-- Rows stay after a deletion, like those of `event_changes`, so that the
-- other programs can be told which address is gone.
CREATE TABLE dav_names (
    calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
    uid         TEXT NOT NULL,
    name        TEXT NOT NULL,
    PRIMARY KEY (calendar_id, uid)
);
CREATE INDEX dav_names_name ON dav_names (calendar_id, name);
