-- Credit notes and payments (plan customer-billing.md step 4, B11,
-- B12, B18–B21).
--
-- A credit note is a row of `invoices` with kind 'credit_note' and the
-- invoice it corrects. It has lines, totals, a snapshot, a PDF and an
-- XML like an invoice, and its own number range (GS-<year>-<seq>).
-- Its amounts are positive, as EN 16931 has them for type 381.
ALTER TABLE invoices ADD COLUMN kind TEXT NOT NULL DEFAULT 'invoice' CHECK (kind IN ('invoice', 'credit_note'));
ALTER TABLE invoices ADD COLUMN corrects_id INTEGER REFERENCES invoices(id);
CREATE INDEX idx_invoices_corrects ON invoices(corrects_id);

-- Credit notes count on their own, like invoices (ADR 15): per year,
-- never reused.
CREATE TABLE credit_note_counters (
    year        INTEGER PRIMARY KEY,
    last_number INTEGER NOT NULL DEFAULT 0
);

-- Payments received, and (negative) refunds paid out. An invoice with
-- payments is issued, so it is never deleted; the foreign key keeps it
-- that way.
CREATE TABLE invoice_payments (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id   INTEGER NOT NULL REFERENCES invoices(id),
    paid_on      TEXT NOT NULL, -- YYYY-MM-DD
    amount_cents INTEGER NOT NULL CHECK (amount_cents <> 0),
    note         TEXT NOT NULL DEFAULT '',
    created_by   TEXT NOT NULL DEFAULT '',
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX idx_invoice_payments_invoice ON invoice_payments(invoice_id);

-- Invoices marked paid before payments were recorded get one payment
-- of their amount, on their issue date, so their balance is 0.
INSERT INTO invoice_payments (invoice_id, paid_on, amount_cents)
SELECT id, COALESCE(issued_at, substr(created_at, 1, 10)), amount_cents
FROM invoices WHERE status = 'paid' AND amount_cents <> 0;

-- What is credited and paid of each invoice; the open amount is
-- amount_cents less both.
CREATE VIEW invoice_balances AS
SELECT i.id AS invoice_id,
       COALESCE((SELECT SUM(c.amount_cents) FROM invoices c
                 WHERE c.corrects_id = i.id AND c.kind = 'credit_note' AND c.status <> 'draft'), 0) AS credited_cents,
       COALESCE((SELECT SUM(p.amount_cents) FROM invoice_payments p WHERE p.invoice_id = i.id), 0) AS paid_cents
FROM invoices i
WHERE i.kind = 'invoice';
