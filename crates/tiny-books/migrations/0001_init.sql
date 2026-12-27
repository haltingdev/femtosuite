-- tiny-books: receipts and suppliers' invoices (ADR 85).

-- What a receipt was for. Built-in ones have a key and an empty name:
-- the page names them in the reader's language until someone renames one.
CREATE TABLE categories (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    key         TEXT UNIQUE,
    name        TEXT NOT NULL DEFAULT '',
    archived_at TEXT
);

INSERT INTO categories (key) VALUES
    ('goods'), ('services'), ('software'), ('office'), ('equipment'), ('telecom'), ('rent'), ('travel'),
    ('vehicle'), ('meals'), ('advertising'), ('insurance'), ('fees'), ('training'), ('other');

-- Amounts are integer cents. A supplier's credit note has negative ones.
CREATE TABLE receipts (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    state           TEXT NOT NULL DEFAULT 'inbox' CHECK (state IN ('inbox', 'checked', 'set_aside')),
    -- Counts the changes: nobody saves over, or checks, what they haven't seen.
    revision        INTEGER NOT NULL DEFAULT 1,
    supplier        TEXT NOT NULL DEFAULT '',
    supplier_vat_id TEXT NOT NULL DEFAULT '',
    number          TEXT NOT NULL DEFAULT '',
    -- Letters and digits only, in lower case, to find duplicates.
    supplier_key    TEXT NOT NULL DEFAULT '',
    number_key      TEXT NOT NULL DEFAULT '',
    receipt_date    TEXT,
    service_from    TEXT,
    service_to      TEXT,
    currency        TEXT NOT NULL,
    total_cents     INTEGER,
    -- In the organisation's currency, when the receipt is in another one.
    booked_cents    INTEGER,
    tax_case        TEXT NOT NULL DEFAULT 'standard',
    category_id     INTEGER REFERENCES categories(id) ON DELETE RESTRICT,
    -- A tiny-projects id: no foreign key across apps (ADR 5).
    project_id      INTEGER,
    note            TEXT NOT NULL DEFAULT '',
    source          TEXT NOT NULL DEFAULT 'upload',
    -- The original in tiny-files, attached there to this receipt. NULL
    -- only while it is being stored.
    file_id         INTEGER,
    file_name       TEXT NOT NULL DEFAULT '',
    content_type    TEXT NOT NULL DEFAULT '',
    file_size       INTEGER NOT NULL DEFAULT 0,
    sha256          TEXT NOT NULL DEFAULT '',
    -- Set once, by the first check, and never cleared (ADR 86).
    file_locked_at  TEXT,
    -- A tiny-auth id; NULL in dev mode without sign-in.
    uploaded_by_id  INTEGER,
    uploaded_by     TEXT NOT NULL DEFAULT '',
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    checked_by      TEXT NOT NULL DEFAULT '',
    checked_at      TEXT
);

CREATE INDEX idx_receipts_state ON receipts(state, receipt_date);
CREATE INDEX idx_receipts_uploader ON receipts(uploaded_by_id);
CREATE INDEX idx_receipts_sha256 ON receipts(sha256);
CREATE INDEX idx_receipts_details ON receipts(supplier_key, number_key);

CREATE TABLE receipt_taxes (
    receipt_id  INTEGER NOT NULL REFERENCES receipts(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    -- Basis points: 1900 is 19 %.
    rate_bp     INTEGER NOT NULL,
    net_cents   INTEGER NOT NULL,
    tax_cents   INTEGER NOT NULL,
    gross_cents INTEGER NOT NULL,
    PRIMARY KEY (receipt_id, position),
    CHECK (net_cents + tax_cents = gross_cents)
);

CREATE TABLE receipt_payments (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    receipt_id   INTEGER NOT NULL REFERENCES receipts(id) ON DELETE CASCADE,
    paid_on      TEXT NOT NULL,
    amount_cents INTEGER NOT NULL
);

CREATE INDEX idx_receipt_payments_receipt ON receipt_payments(receipt_id);

-- The history: who did what, with the values before and after (JSON).
CREATE TABLE receipt_events (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    receipt_id INTEGER NOT NULL REFERENCES receipts(id) ON DELETE CASCADE,
    at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    by         TEXT NOT NULL,
    kind       TEXT NOT NULL,
    changes    TEXT NOT NULL DEFAULT '[]'
);

CREATE INDEX idx_receipt_events_receipt ON receipt_events(receipt_id);

-- A receipt that was ever checked stays, and so does its history. One
-- that was not can go, with everything about it: it may be a private
-- photo uploaded by mistake.
CREATE TRIGGER receipts_keep_checked BEFORE DELETE ON receipts
WHEN OLD.file_locked_at IS NOT NULL OR OLD.state = 'checked'
BEGIN SELECT RAISE(ABORT, 'a checked receipt stays'); END;

CREATE TRIGGER receipts_keep_lock BEFORE UPDATE OF file_locked_at, file_id, sha256 ON receipts
WHEN OLD.file_locked_at IS NOT NULL
    AND (NEW.file_locked_at IS NOT OLD.file_locked_at OR NEW.file_id IS NOT OLD.file_id OR NEW.sha256 IS NOT OLD.sha256)
BEGIN SELECT RAISE(ABORT, 'the original of a checked receipt stays'); END;

CREATE TRIGGER receipt_events_no_update BEFORE UPDATE ON receipt_events
BEGIN SELECT RAISE(ABORT, 'the history only grows'); END;

CREATE TRIGGER receipt_events_no_delete BEFORE DELETE ON receipt_events
WHEN EXISTS (SELECT 1 FROM receipts WHERE id = OLD.receipt_id)
BEGIN SELECT RAISE(ABORT, 'the history only grows'); END;

-- Suite-wide search (plan search.md, tiny_core::search).
CREATE VIRTUAL TABLE search_index USING fts5(
    kind UNINDEXED,
    record_id UNINDEXED,
    source_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER receipts_search_insert AFTER INSERT ON receipts BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('receipt', NEW.id, NEW.id, CASE WHEN NEW.supplier <> '' THEN NEW.supplier ELSE NEW.file_name END,
            trim(NEW.number || ' ' || NEW.file_name || ' ' || NEW.note));
END;

CREATE TRIGGER receipts_search_update AFTER UPDATE OF supplier, number, note, file_name ON receipts BEGIN
    DELETE FROM search_index WHERE kind = 'receipt' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('receipt', NEW.id, NEW.id, CASE WHEN NEW.supplier <> '' THEN NEW.supplier ELSE NEW.file_name END,
            trim(NEW.number || ' ' || NEW.file_name || ' ' || NEW.note));
END;

CREATE TRIGGER receipts_search_delete AFTER DELETE ON receipts BEGIN
    DELETE FROM search_index WHERE kind = 'receipt' AND source_id = OLD.id;
END;
