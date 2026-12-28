-- Reading photos and PDFs of receipts with a provider's model (ADR 103).

-- The organisation's own access to one provider. No row: not set up.
CREATE TABLE reading_setup (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    provider    TEXT NOT NULL CHECK (provider IN ('mistral', 'chat')),
    -- Of a `chat` provider; empty for Mistral, whose address is known.
    url         TEXT NOT NULL,
    model       TEXT NOT NULL,
    -- Sealed with TINY_BOOKS_SECRET_KEY, slot `reading:api_key`.
    key_sealed  TEXT NOT NULL,
    month_limit INTEGER NOT NULL CHECK (month_limit BETWEEN 1 AND 10000),
    day_limit   INTEGER NOT NULL CHECK (day_limit BETWEEN 1 AND 1000),
    -- Of one PDF; the limits above count pages too.
    max_pages   INTEGER NOT NULL CHECK (max_pages BETWEEN 1 AND 20),
    -- `key`, `payment` or `address`: nothing is sent until it is saved again.
    problem     TEXT NOT NULL DEFAULT '',
    saved_by    TEXT NOT NULL,
    saved_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- Every request, written before it is sent: the limits count these rows.
-- They stay when a receipt goes, without what tells which file it was.
CREATE TABLE readings (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    -- A tiny-auth id; NULL in dev mode without sign-in.
    person_id INTEGER,
    sha256    TEXT NOT NULL,
    pages     INTEGER NOT NULL,
    host      TEXT NOT NULL,
    state     TEXT NOT NULL DEFAULT 'running' CHECK (state IN ('running', 'read', 'failed')),
    -- What was read (JSON), for the same file handed in again.
    data      TEXT NOT NULL DEFAULT ''
);

CREATE INDEX idx_readings_at ON readings(at);
CREATE INDEX idx_readings_sha256 ON readings(sha256);

-- What the form suggests until a person saves the receipt.
CREATE TABLE receipt_suggestions (
    receipt_id INTEGER PRIMARY KEY REFERENCES receipts(id) ON DELETE CASCADE,
    data       TEXT NOT NULL
);

-- Who agreed to send receipts to which host. Dev mode without sign-in is 0.
CREATE TABLE reading_consents (
    person_id INTEGER NOT NULL,
    host      TEXT NOT NULL,
    at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (person_id, host)
);

CREATE TRIGGER receipts_forget_reading AFTER DELETE ON receipts
WHEN NOT EXISTS (SELECT 1 FROM receipts WHERE sha256 = OLD.sha256)
BEGIN UPDATE readings SET sha256 = '', data = '' WHERE sha256 = OLD.sha256 AND OLD.sha256 <> ''; END;
