-- Email addresses created in the suite (ADR 82). Which ones exist is
-- known to the service that creates them; here is only who has them.

-- What the service said last about a domain of provider 'included' (JSON).
ALTER TABLE domains ADD COLUMN service TEXT;

CREATE TABLE holders (
    -- name@domain, the domain as in DNS.
    address        TEXT PRIMARY KEY,
    kind           TEXT NOT NULL CHECK (kind IN ('person', 'team')),
    -- tiny-auth's id; only for a person.
    user_id        INTEGER CHECK ((kind = 'person') = (user_id IS NOT NULL)),
    -- The person has yet to set a password: there is none, or one that
    -- nobody knows.
    needs_password INTEGER NOT NULL DEFAULT 1,
    -- The shared mailbox in tiny-crm: 'none', 'waiting' (there, but off
    -- until the password is in force) or 'connected'.
    mailbox        TEXT NOT NULL DEFAULT 'none' CHECK (mailbox IN ('none', 'waiting', 'connected')),
    given_at       TEXT NOT NULL,
    given_by       TEXT NOT NULL
);

CREATE INDEX idx_holders_user ON holders (user_id);

-- Who was mailed about what already ('ends <time> user 3').
CREATE TABLE told (
    key TEXT PRIMARY KEY,
    at  TEXT NOT NULL
);
