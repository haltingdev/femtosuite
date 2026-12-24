-- Quotes, step 2 (plan quotes.md, ADR 64): a log of the mails, the
-- customer's answer, and the invoice made from an accepted quote.

CREATE TABLE quote_sends (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    quote_id    INTEGER NOT NULL REFERENCES quotes(id) ON DELETE CASCADE,
    sent_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    to_email    TEXT NOT NULL,
    ok          INTEGER NOT NULL,
    message_id  TEXT NOT NULL DEFAULT '',
    error       TEXT NOT NULL DEFAULT '',
    sent_by     TEXT NOT NULL DEFAULT ''
);
CREATE INDEX quote_sends_quote ON quote_sends (quote_id, id);

-- The answer, recorded by a person (Q6). Empty while there is none.
ALTER TABLE quotes ADD COLUMN answered_on TEXT;                      -- YYYY-MM-DD
ALTER TABLE quotes ADD COLUMN answer_note TEXT NOT NULL DEFAULT '';
ALTER TABLE quotes ADD COLUMN answered_by TEXT NOT NULL DEFAULT '';

-- The quote an invoice was made from. One live invoice per quote (Q8):
-- a cancelled draft and a fully credited invoice are 'cancelled'.
ALTER TABLE invoices ADD COLUMN quote_id INTEGER REFERENCES quotes(id);
CREATE UNIQUE INDEX idx_invoices_live_quote ON invoices(quote_id)
WHERE quote_id IS NOT NULL AND kind = 'invoice' AND status != 'cancelled';

CREATE TRIGGER invoices_from_accepted_quote BEFORE INSERT ON invoices
WHEN NEW.quote_id IS NOT NULL AND (SELECT status FROM quotes WHERE id = NEW.quote_id) IS NOT 'accepted'
BEGIN SELECT RAISE(ABORT, 'quote is not accepted: no invoice can be made from it'); END;

-- Taking the "yes" back would leave its invoice without a reason.
CREATE TRIGGER quotes_accepted_while_invoiced BEFORE UPDATE OF status ON quotes
WHEN OLD.status = 'accepted' AND NEW.status != 'accepted'
 AND EXISTS (SELECT 1 FROM invoices WHERE quote_id = OLD.id AND kind = 'invoice' AND status != 'cancelled')
BEGIN SELECT RAISE(ABORT, 'quote has an invoice: its answer stays'); END;
