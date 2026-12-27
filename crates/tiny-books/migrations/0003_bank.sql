-- Outgoing bank transactions (ADR 98). tiny-orders reads the statements
-- and passes on what fits none of its refunds.
--
-- The same transaction in a second file has the same fingerprint; `seq`
-- counts real ones that look alike. Setting one aside clears name, IBAN
-- and text and keeps the fingerprint, so it doesn't come back.
CREATE TABLE bank_transactions (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    -- IBAN or the bank's account number.
    account      TEXT NOT NULL DEFAULT '',
    booked_on    TEXT NOT NULL,
    -- Always negative: money went out.
    amount_cents INTEGER NOT NULL CHECK (amount_cents < 0),
    currency     TEXT NOT NULL,
    payee_name   TEXT NOT NULL DEFAULT '',
    payee_iban   TEXT NOT NULL DEFAULT '',
    purpose      TEXT NOT NULL DEFAULT '',
    fingerprint  TEXT NOT NULL,
    seq          INTEGER NOT NULL,
    imported_by  TEXT NOT NULL DEFAULT '',
    imported_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    set_aside_at TEXT,
    set_aside_by TEXT NOT NULL DEFAULT '',
    UNIQUE (fingerprint, seq)
);

CREATE INDEX idx_bank_transactions_day ON bank_transactions(booked_on);

-- The transaction a payment came from. Deleting the payment, or its
-- receipt, frees the transaction.
ALTER TABLE receipt_payments ADD COLUMN transaction_id INTEGER REFERENCES bank_transactions(id) ON DELETE RESTRICT;
-- What of the transaction it uses, as a positive amount in the account's
-- currency; the payment itself is in the receipt's.
ALTER TABLE receipt_payments ADD COLUMN bank_cents INTEGER;
-- Whether matching recorded the payment (1) or linked one that someone
-- had entered by hand (0), which stays when the match is undone.
ALTER TABLE receipt_payments ADD COLUMN recorded INTEGER NOT NULL DEFAULT 0;

CREATE INDEX idx_receipt_payments_transaction ON receipt_payments(transaction_id);
