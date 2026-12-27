-- Invitations (ADR 93). Who is invited to an event: a colleague, or
-- someone outside by their address.
CREATE TABLE event_guests (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id    INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    person_id   INTEGER,
    email       TEXT COLLATE NOCASE,
    name        TEXT NOT NULL DEFAULT '',
    -- 'open', 'accepted', 'maybe' or 'declined'
    answer      TEXT NOT NULL DEFAULT 'open',
    answered_at TEXT,
    -- `events.invite_seq` when they were last asked: an answer by mail to
    -- something older is about another time.
    asked_seq   INTEGER NOT NULL DEFAULT 0,
    invited_by  INTEGER NOT NULL,
    created_at  TEXT NOT NULL,
    -- The event in the colleague's own calendar, once they said yes or
    -- maybe. It follows this one.
    copy_id     INTEGER UNIQUE REFERENCES events(id) ON DELETE SET NULL,
    -- For someone outside: ends the address of the page to answer on. It
    -- is in every mail to them, so it is kept as it is.
    token       TEXT UNIQUE,
    -- The mail that is to go out: 'invite', 'update' or 'cancel'.
    pending     TEXT,
    next_at     TEXT,
    tries       INTEGER NOT NULL DEFAULT 0,
    -- When the last mail went out, and whether the last try failed for good.
    mailed_at   TEXT,
    failed      INTEGER NOT NULL DEFAULT 0,
    -- Whoever invited them is to hear of the answer.
    tell        INTEGER NOT NULL DEFAULT 0,
    -- No longer invited; the row waits for the mail that says so.
    removed     INTEGER NOT NULL DEFAULT 0,
    CHECK ((person_id IS NULL) <> (email IS NULL)),
    UNIQUE (event_id, person_id),
    UNIQUE (event_id, email)
);
CREATE INDEX event_guests_person ON event_guests (person_id) WHERE person_id IS NOT NULL;
CREATE INDEX event_guests_due ON event_guests (next_at) WHERE pending IS NOT NULL OR tell = 1;

-- Counts the changes guests were told of, for `SEQUENCE` in their mails.
ALTER TABLE events ADD COLUMN invite_seq INTEGER NOT NULL DEFAULT 0;

-- The one row of settings.
CREATE TABLE settings (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    -- The tiny-crm mailbox invitations go out from; none: people get a
    -- file to send themselves.
    send_mailbox_id INTEGER
);
INSERT INTO settings (id) VALUES (1);
