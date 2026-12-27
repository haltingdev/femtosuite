-- E-invoices (ADR 87) and the monthly handover (ADR 88).

CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);

-- Whether the original is, or holds, an e-invoice: '' no, 'read', or
-- 'unreadable' when it claims to be one.
ALTER TABLE receipts ADD COLUMN einvoice TEXT NOT NULL DEFAULT '' CHECK (einvoice IN ('', 'read', 'unreadable'));

-- What the e-invoice says (JSON), as a readable view of the original and
-- to compare the typed details with.
CREATE TABLE receipt_einvoices (
    receipt_id INTEGER PRIMARY KEY REFERENCES receipts(id) ON DELETE CASCADE,
    data       TEXT NOT NULL
);

CREATE TABLE handovers (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    -- `YYYY-MM`.
    month      TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    by         TEXT NOT NULL,
    -- What was still in the inbox (JSON).
    open       TEXT NOT NULL DEFAULT '[]'
);

-- What was handed over, as it was then: the same ZIP can be downloaded
-- again, and a later change is noticed.
CREATE TABLE handover_receipts (
    handover_id INTEGER NOT NULL REFERENCES handovers(id) ON DELETE RESTRICT,
    receipt_id  INTEGER NOT NULL REFERENCES receipts(id) ON DELETE RESTRICT,
    -- The receipt's revision then.
    revision    INTEGER NOT NULL,
    reason      TEXT NOT NULL CHECK (reason IN ('new', 'unchanged', 'changed', 'late', 'withdrawn')),
    -- Of another month than the handover's, or withdrawn.
    supplement  INTEGER NOT NULL,
    snapshot    TEXT NOT NULL,
    PRIMARY KEY (handover_id, receipt_id)
);

CREATE INDEX idx_handover_receipts_receipt ON handover_receipts(receipt_id, handover_id);

CREATE TRIGGER handovers_no_update BEFORE UPDATE ON handovers
BEGIN SELECT RAISE(ABORT, 'a handover stays as it was'); END;
CREATE TRIGGER handovers_no_delete BEFORE DELETE ON handovers
BEGIN SELECT RAISE(ABORT, 'a handover stays as it was'); END;
CREATE TRIGGER handover_receipts_no_update BEFORE UPDATE ON handover_receipts
BEGIN SELECT RAISE(ABORT, 'a handover stays as it was'); END;
CREATE TRIGGER handover_receipts_no_delete BEFORE DELETE ON handover_receipts
BEGIN SELECT RAISE(ABORT, 'a handover stays as it was'); END;
