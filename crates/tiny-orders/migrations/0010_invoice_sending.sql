-- Sending invoices by email (ADR 43): the seller's sending mailbox (a
-- tiny-crm mailbox, loose id) and a log of every attempt per invoice.
ALTER TABLE seller_settings ADD COLUMN send_mailbox_id INTEGER;

CREATE TABLE invoice_sends (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id  INTEGER NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    sent_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    to_email    TEXT NOT NULL,
    with_xml    INTEGER NOT NULL DEFAULT 0,
    ok          INTEGER NOT NULL,
    message_id  TEXT NOT NULL DEFAULT '',
    error       TEXT NOT NULL DEFAULT '',
    sent_by     TEXT NOT NULL DEFAULT ''
);
CREATE INDEX invoice_sends_invoice ON invoice_sends (invoice_id, id);
