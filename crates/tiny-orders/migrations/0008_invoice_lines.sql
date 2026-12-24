-- Invoices with line items, recipients and tax cases (ADR 39, plan
-- customer-billing.md step 1).
--
-- The invoices table is rebuilt: order_id becomes optional (still
-- unique), the recipient is a loose tiny-crm company and/or contact,
-- and the invoice gets its own currency, service period, tax case,
-- note, stored totals and a snapshot written on issue. Lines live in
-- invoice_lines; triggers refuse to change the lines of an issued
-- invoice.
--
-- Existing invoices (test data only) get one line "Order <id>" with
-- their amount: drafts as a standard 19 % line (net = old amount),
-- issued ones as `legacy` with no tax, as they were issued.

CREATE TABLE invoices_new (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    order_id       INTEGER UNIQUE REFERENCES orders(id) ON DELETE SET NULL,
    number         TEXT UNIQUE,
    status         TEXT NOT NULL DEFAULT 'draft'
                   CHECK (status IN ('draft', 'sent', 'paid', 'cancelled')),
    crm_company_id INTEGER, -- loose reference to tiny-crm, no FK
    crm_contact_id INTEGER, -- loose reference to tiny-crm, no FK
    currency       TEXT NOT NULL DEFAULT 'EUR',
    tax_case       TEXT NOT NULL DEFAULT 'standard'
                   CHECK (tax_case IN ('standard', 'zero_rated', 'exempt', 'small_business', 'reverse_charge',
                                       'intra_community', 'export', 'not_taxable', 'legacy')),
    service_from   TEXT,           -- YYYY-MM-DD
    service_to     TEXT,           -- YYYY-MM-DD
    note           TEXT NOT NULL DEFAULT '',
    net_cents      INTEGER NOT NULL DEFAULT 0,
    tax_cents      INTEGER NOT NULL DEFAULT 0,
    amount_cents   INTEGER NOT NULL DEFAULT 0, -- gross total
    issued_at      TEXT,           -- YYYY-MM-DD, set on issue
    due_date       TEXT NOT NULL,  -- YYYY-MM-DD
    snapshot       TEXT,           -- JSON, written on issue
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT INTO invoices_new (id, order_id, number, status, crm_contact_id, currency, tax_case, net_cents,
                          tax_cents, amount_cents, issued_at, due_date, created_at)
SELECT i.id, i.order_id, i.number, i.status, o.crm_contact_id, COALESCE(o.currency, 'EUR'),
       CASE WHEN i.status = 'draft' THEN 'standard' ELSE 'legacy' END,
       i.amount_cents,
       CASE WHEN i.status = 'draft' THEN (i.amount_cents * 19 + 50) / 100 ELSE 0 END,
       CASE WHEN i.status = 'draft' THEN i.amount_cents + (i.amount_cents * 19 + 50) / 100 ELSE i.amount_cents END,
       i.issued_at, i.due_date, i.created_at
FROM invoices i LEFT JOIN orders o ON o.id = i.order_id;

DROP TABLE invoices;
ALTER TABLE invoices_new RENAME TO invoices;
CREATE INDEX idx_invoices_status ON invoices(status);
CREATE INDEX idx_invoices_company ON invoices(crm_company_id);
CREATE INDEX idx_invoices_contact ON invoices(crm_contact_id);

CREATE TABLE invoice_lines (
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
    source_kind      TEXT NOT NULL DEFAULT '' CHECK (source_kind IN ('', 'order_line', 'time_entries')),
    source_ids       TEXT NOT NULL DEFAULT '', -- comma-separated ids
    net_cents        INTEGER NOT NULL
);
CREATE INDEX idx_invoice_lines_invoice ON invoice_lines(invoice_id, position);

INSERT INTO invoice_lines (invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category,
                           tax_rate_bp, net_cents)
SELECT i.id, 1, 'Order ' || COALESCE(o.external_id, '#' || i.order_id), 1000, 'flat', i.net_cents,
       CASE WHEN i.tax_case = 'legacy' THEN 'O' ELSE 'S' END,
       CASE WHEN i.tax_case = 'legacy' THEN 0 ELSE 1900 END,
       i.net_cents
FROM invoices i LEFT JOIN orders o ON o.id = i.order_id;

-- GoBD: the lines of an issued invoice never change (ADR 39). Deleting
-- a draft cascades to its lines, which these allow.
CREATE TRIGGER invoice_lines_locked_insert BEFORE INSERT ON invoice_lines
WHEN (SELECT status FROM invoices WHERE id = NEW.invoice_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'invoice is issued: its lines are locked'); END;
CREATE TRIGGER invoice_lines_locked_update BEFORE UPDATE ON invoice_lines
WHEN (SELECT status FROM invoices WHERE id = OLD.invoice_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'invoice is issued: its lines are locked'); END;
CREATE TRIGGER invoice_lines_locked_delete BEFORE DELETE ON invoice_lines
WHEN (SELECT status FROM invoices WHERE id = OLD.invoice_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'invoice is issued: its lines are locked'); END;

-- Search (migration 0007): the invoice triggers went with the old table.
-- Invoices without an order are found by number; with one, also by the
-- order's email and id.
CREATE TRIGGER invoices_search_insert AFTER INSERT ON invoices BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('invoice', NEW.id, NEW.id, COALESCE(NEW.number, '#' || NEW.id),
            COALESCE((SELECT o.customer_email || ' ' || o.external_id FROM orders o WHERE o.id = NEW.order_id), ''));
END;
CREATE TRIGGER invoices_search_update AFTER UPDATE OF number ON invoices BEGIN
    UPDATE search_index SET title = COALESCE(NEW.number, '#' || NEW.id) WHERE kind = 'invoice' AND source_id = OLD.id;
END;
CREATE TRIGGER invoices_search_delete AFTER DELETE ON invoices BEGIN
    DELETE FROM search_index WHERE kind = 'invoice' AND source_id = OLD.id;
END;
