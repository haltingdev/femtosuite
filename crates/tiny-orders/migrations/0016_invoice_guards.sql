-- Guards behind the invoice rules (ADR 15, 26, 39), so a race or a bug
-- in a handler can't break them. Additive: two triggers and one table.

-- Only drafts are ever deleted. Anything that left `draft` stays
-- (issued documents for GoBD; a cancelled draft as the record of it).
CREATE TRIGGER invoices_keep_issued BEFORE DELETE ON invoices
WHEN OLD.status != 'draft'
BEGIN SELECT RAISE(ABORT, 'invoice is not a draft: it cannot be deleted'); END;

-- What an issued invoice says never changes: its number and kind, the
-- invoice it corrects, currency, tax case, totals, issue date and
-- snapshot. Status, order link and series may still change; the lines
-- have their own triggers (migration 0008).
CREATE TRIGGER invoices_issued_locked
BEFORE UPDATE OF number, kind, corrects_id, currency, tax_case, net_cents, tax_cents, amount_cents, issued_at, snapshot ON invoices
WHEN OLD.status != 'draft' AND (
       NEW.number IS NOT OLD.number OR NEW.kind IS NOT OLD.kind OR NEW.corrects_id IS NOT OLD.corrects_id
    OR NEW.currency IS NOT OLD.currency OR NEW.tax_case IS NOT OLD.tax_case
    OR NEW.net_cents IS NOT OLD.net_cents OR NEW.tax_cents IS NOT OLD.tax_cents OR NEW.amount_cents IS NOT OLD.amount_cents
    OR NEW.issued_at IS NOT OLD.issued_at OR NEW.snapshot IS NOT OLD.snapshot)
BEGIN SELECT RAISE(ABORT, 'invoice is issued: its number, amounts and snapshot are locked'); END;

-- A reminder level is claimed here before its mail goes out, so two
-- requests at once can't both send it. The claim stays when the mail
-- was sent and is removed when it failed; one left behind by a crash
-- can be taken over after ten minutes (see `db::claim_reminder`).
CREATE TABLE invoice_reminder_claims (
    invoice_id INTEGER NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    level      INTEGER NOT NULL CHECK (level BETWEEN 1 AND 3),
    claimed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (invoice_id, level)
);
