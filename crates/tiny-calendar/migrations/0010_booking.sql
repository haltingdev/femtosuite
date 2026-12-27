-- Booking pages (ADR 96): one per person, where people outside choose a
-- free time in that person's own calendar.
CREATE TABLE booking_pages (
    person_id      INTEGER PRIMARY KEY,
    -- Ends the address of the page.
    slug           TEXT NOT NULL UNIQUE,
    enabled        INTEGER NOT NULL DEFAULT 0,
    title          TEXT NOT NULL,
    intro          TEXT NOT NULL DEFAULT '',
    location       TEXT NOT NULL DEFAULT '',
    minutes        INTEGER NOT NULL,
    buffer_minutes INTEGER NOT NULL,
    notice_hours   INTEGER NOT NULL,
    days_ahead     INTEGER NOT NULL,
    make_contact   INTEGER NOT NULL DEFAULT 1
);

-- When appointments can be, on the clock of whose page it is.
CREATE TABLE booking_hours (
    person_id INTEGER NOT NULL REFERENCES booking_pages(person_id) ON DELETE CASCADE,
    -- 1 is Monday
    weekday   INTEGER NOT NULL,
    -- 'HH:MM'
    starts    TEXT NOT NULL,
    ends      TEXT NOT NULL,
    PRIMARY KEY (person_id, weekday)
) WITHOUT ROWID;

-- What someone outside wrote when they booked an event. It goes with it.
CREATE TABLE bookings (
    event_id   INTEGER PRIMARY KEY REFERENCES events(id) ON DELETE CASCADE,
    person_id  INTEGER NOT NULL,
    name       TEXT NOT NULL,
    email      TEXT NOT NULL COLLATE NOCASE,
    message    TEXT NOT NULL DEFAULT '',
    starts_at  TEXT NOT NULL,
    created_at TEXT NOT NULL,
    -- Still to do: whose page it is hears of it, and the CRM knows them.
    tell       INTEGER NOT NULL DEFAULT 1,
    contact    INTEGER NOT NULL DEFAULT 0,
    next_at    TEXT NOT NULL,
    tries      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX bookings_email ON bookings (email, starts_at);
CREATE INDEX bookings_person ON bookings (person_id, created_at);
CREATE INDEX bookings_due ON bookings (next_at) WHERE tell = 1 OR contact = 1;

-- They booked it themselves: they have said yes, and once they cancel, the
-- time is free for others.
ALTER TABLE event_guests ADD COLUMN booked INTEGER NOT NULL DEFAULT 0;

-- Linked where people outside leave their name and address.
ALTER TABLE settings ADD COLUMN privacy_url TEXT NOT NULL DEFAULT '';
