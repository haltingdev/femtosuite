-- Bank matching (plan bank-matching.md).
--
-- One row per import and account: how far the bank data reaches and
-- what the file held. The file itself is not kept (M9).
CREATE TABLE bank_imports (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    account    TEXT NOT NULL DEFAULT '', -- IBAN or the bank's account number
    format     TEXT NOT NULL,
    through_on TEXT NOT NULL,            -- YYYY-MM-DD, the last day the file covers
    added      INTEGER NOT NULL,
    known      INTEGER NOT NULL,
    outgoing   INTEGER NOT NULL,         -- counted and dropped (M1)
    pending    INTEGER NOT NULL,         -- not booked yet, dropped
    created_by TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- Incoming payments. The same transaction in a second file has the
-- same fingerprint; `seq` counts real payments that look alike (M6).
-- Setting one aside clears payer and purpose (M7).
CREATE TABLE bank_transactions (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    import_id    INTEGER NOT NULL REFERENCES bank_imports(id),
    account      TEXT NOT NULL DEFAULT '',
    booked_on    TEXT NOT NULL, -- YYYY-MM-DD
    amount_cents INTEGER NOT NULL CHECK (amount_cents <> 0),
    currency     TEXT NOT NULL,
    payer_name   TEXT NOT NULL DEFAULT '',
    payer_iban   TEXT NOT NULL DEFAULT '',
    purpose      TEXT NOT NULL DEFAULT '',
    fingerprint  TEXT NOT NULL,
    seq          INTEGER NOT NULL,
    set_aside_at TEXT,
    set_aside_by TEXT NOT NULL DEFAULT '',
    UNIQUE (fingerprint, seq)
);
CREATE INDEX idx_bank_transactions_import ON bank_transactions(import_id);

-- Which payments a transaction paid (M4). A payment comes from one
-- transaction at most; deleting it frees the transaction (M8).
CREATE TABLE bank_matches (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    transaction_id INTEGER NOT NULL REFERENCES bank_transactions(id),
    payment_id     INTEGER NOT NULL UNIQUE REFERENCES invoice_payments(id) ON DELETE CASCADE,
    created_by     TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX idx_bank_matches_transaction ON bank_matches(transaction_id);
