-- Receipts of tiny-books billed on to customers (ADR 102): a line can come
-- from a receipt. SQLite can't change a CHECK, so the table is rebuilt,
-- with the triggers of migration 0008.

CREATE TABLE invoice_lines_new (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id       INTEGER NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    position         INTEGER NOT NULL,
    text             TEXT NOT NULL,
    quantity_milli   INTEGER NOT NULL CHECK (quantity_milli > 0),
    unit             TEXT NOT NULL CHECK (unit IN ('h', 'pcs', 'day', 'flat')),
    unit_price_cents INTEGER NOT NULL,
    tax_category     TEXT NOT NULL CHECK (tax_category IN ('S', 'Z', 'E', 'AE', 'K', 'G', 'O')),
    tax_rate_bp      INTEGER NOT NULL DEFAULT 0 CHECK (tax_rate_bp >= 0),
    exemption_reason TEXT NOT NULL DEFAULT '',
    source_kind      TEXT NOT NULL DEFAULT '' CHECK (source_kind IN ('', 'order_line', 'time_entries', 'receipt')),
    source_ids       TEXT NOT NULL DEFAULT '', -- comma-separated ids; exactly one for a receipt
    net_cents        INTEGER NOT NULL,
    service_type_id  INTEGER REFERENCES service_types(id),
    rate_id          INTEGER REFERENCES bill_rates(id)
);

INSERT INTO invoice_lines_new (id, invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category, tax_rate_bp,
                               exemption_reason, source_kind, source_ids, net_cents, service_type_id, rate_id)
SELECT id, invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category, tax_rate_bp,
       exemption_reason, source_kind, source_ids, net_cents, service_type_id, rate_id
FROM invoice_lines;

-- only-add: exempt, the table comes back at once with every column it had
DROP TABLE invoice_lines;
ALTER TABLE invoice_lines_new RENAME TO invoice_lines;

CREATE INDEX idx_invoice_lines_invoice ON invoice_lines(invoice_id, position);
CREATE INDEX idx_invoice_lines_receipt ON invoice_lines(source_ids) WHERE source_kind = 'receipt';

CREATE TRIGGER invoice_lines_locked_insert BEFORE INSERT ON invoice_lines
WHEN (SELECT status FROM invoices WHERE id = NEW.invoice_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'invoice is issued: its lines are locked'); END;
CREATE TRIGGER invoice_lines_locked_update BEFORE UPDATE ON invoice_lines
WHEN (SELECT status FROM invoices WHERE id = OLD.invoice_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'invoice is issued: its lines are locked'); END;
CREATE TRIGGER invoice_lines_locked_delete BEFORE DELETE ON invoice_lines
WHEN (SELECT status FROM invoices WHERE id = OLD.invoice_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'invoice is issued: its lines are locked'); END;

-- A receipt is billed once: behind the check in the code, so a race or a
-- bug can't bill it twice. Credit notes copy the lines of their invoice.
CREATE TRIGGER invoice_lines_receipt_once BEFORE INSERT ON invoice_lines
WHEN NEW.source_kind = 'receipt'
    AND (SELECT kind FROM invoices WHERE id = NEW.invoice_id) = 'invoice'
    AND EXISTS (SELECT 1 FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id
                WHERE l.source_kind = 'receipt' AND l.source_ids = NEW.source_ids AND i.kind = 'invoice' AND i.status <> 'cancelled')
BEGIN SELECT RAISE(ABORT, 'this receipt is billed already'); END;
