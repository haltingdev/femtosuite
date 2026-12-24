-- Invoice numbers are assigned when an invoice is issued (ADR 26).
--
-- Drafts aren't invoices yet: giving them a number from the per-year
-- sequence meant deleting a draft left a gap. `number` and `issued_at`
-- become nullable (NULL for drafts; UNIQUE still holds for issued
-- numbers, SQLite allows several NULLs). Existing drafts keep the
-- number they already have.
--
-- SQLite can't drop NOT NULL in place, so the table is rebuilt. No
-- other table references invoices, so dropping the old one cascades
-- nowhere.
CREATE TABLE invoices_new (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    order_id     INTEGER NOT NULL UNIQUE REFERENCES orders(id) ON DELETE CASCADE,
    number       TEXT UNIQUE,
    status       TEXT NOT NULL DEFAULT 'draft'
                 CHECK (status IN ('draft', 'sent', 'paid', 'cancelled')),
    amount_cents INTEGER NOT NULL DEFAULT 0,
    issued_at    TEXT, -- YYYY-MM-DD, set on issue
    due_date     TEXT NOT NULL, -- YYYY-MM-DD
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT INTO invoices_new (id, order_id, number, status, amount_cents, issued_at, due_date, created_at)
SELECT id, order_id, number, status, amount_cents, issued_at, due_date, created_at FROM invoices;

DROP TABLE invoices;
ALTER TABLE invoices_new RENAME TO invoices;

CREATE INDEX idx_invoices_status ON invoices(status);
