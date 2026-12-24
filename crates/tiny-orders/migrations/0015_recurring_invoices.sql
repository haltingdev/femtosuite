-- Recurring invoices (plan reminders-recurring.md, R3–R5). A series
-- keeps a copy of an invoice (recipient, currency, tax case, note and
-- lines as an InvoiceDraft in JSON) and drafts it once per period.
-- Period k runs from start_date + k intervals to the day before
-- start_date + (k+1) intervals; `drafted` counts the periods done.
CREATE TABLE recurring_invoices (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    name          TEXT NOT NULL,
    template_json TEXT NOT NULL,
    interval      TEXT NOT NULL CHECK (interval IN ('month', 'quarter', 'year')),
    timing        TEXT NOT NULL DEFAULT 'advance' CHECK (timing IN ('advance', 'arrears')),
    start_date    TEXT NOT NULL, -- YYYY-MM-DD
    drafted       INTEGER NOT NULL DEFAULT 0,
    paused        INTEGER NOT NULL DEFAULT 0,
    created_by    TEXT NOT NULL DEFAULT '',
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- A draft knows its series; one draft per series and period, so two
-- processes during a release swap can't draft a period twice.
ALTER TABLE invoices ADD COLUMN recurring_id INTEGER REFERENCES recurring_invoices(id) ON DELETE SET NULL;
CREATE UNIQUE INDEX idx_invoices_recurring_period ON invoices(recurring_id, service_from) WHERE recurring_id IS NOT NULL;
