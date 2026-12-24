-- Quotes (plan quotes.md, ADR 64). Tables of their own, so nothing that
-- reads invoices (overdue, open amounts, bank matching) can meet one.

CREATE TABLE quotes (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    number         TEXT,                        -- AN-2027-0004, shared by all versions
    version        INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    -- The version this one takes the place of; each has one successor.
    replaces_id    INTEGER UNIQUE REFERENCES quotes(id),
    status         TEXT NOT NULL DEFAULT 'draft'
                   CHECK (status IN ('draft', 'open', 'accepted', 'declined', 'replaced')),
    title          TEXT NOT NULL DEFAULT '',
    crm_company_id INTEGER,                     -- loose reference to tiny-crm, no FK
    crm_contact_id INTEGER,                     -- loose reference to tiny-crm, no FK
    currency       TEXT NOT NULL,
    tax_case       TEXT NOT NULL
                   CHECK (tax_case IN ('standard', 'zero_rated', 'exempt', 'small_business', 'reverse_charge',
                                       'intra_community', 'export', 'not_taxable')),
    valid_until    TEXT,                        -- YYYY-MM-DD
    text_before    TEXT NOT NULL DEFAULT '',
    text_after     TEXT NOT NULL DEFAULT '',
    net_cents      INTEGER NOT NULL DEFAULT 0,
    tax_cents      INTEGER NOT NULL DEFAULT 0,
    amount_cents   INTEGER NOT NULL DEFAULT 0,  -- gross total
    snapshot       TEXT,                        -- JSON, written on finalising
    finalised_on   TEXT,                        -- YYYY-MM-DD
    created_by     TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (number, version),
    CHECK (status = 'draft' OR (number IS NOT NULL AND valid_until IS NOT NULL
                                AND snapshot IS NOT NULL AND finalised_on IS NOT NULL))
);
CREATE INDEX idx_quotes_status ON quotes(status);
CREATE INDEX idx_quotes_company ON quotes(crm_company_id);
CREATE INDEX idx_quotes_contact ON quotes(crm_contact_id);

CREATE TABLE quote_lines (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    quote_id         INTEGER NOT NULL REFERENCES quotes(id) ON DELETE CASCADE,
    position         INTEGER NOT NULL,
    text             TEXT NOT NULL,
    quantity_milli   INTEGER NOT NULL CHECK (quantity_milli > 0),
    unit             TEXT NOT NULL CHECK (unit IN ('h', 'pcs', 'day', 'flat')),
    unit_price_cents INTEGER NOT NULL,
    tax_category     TEXT NOT NULL CHECK (tax_category IN ('S', 'Z', 'E', 'AE', 'K', 'G', 'O')),
    tax_rate_bp      INTEGER NOT NULL DEFAULT 0 CHECK (tax_rate_bp >= 0),
    exemption_reason TEXT NOT NULL DEFAULT '',
    net_cents        INTEGER NOT NULL,
    service_type_id  INTEGER REFERENCES service_types(id),
    rate_id          INTEGER REFERENCES bill_rates(id)
);
CREATE INDEX idx_quote_lines_quote ON quote_lines(quote_id, position);

CREATE TABLE quote_counters (
    year        INTEGER PRIMARY KEY,
    last_number INTEGER NOT NULL
);

-- What the customer may have in hand never changes (Q4). A change is a
-- new version. Only the status moves on, along the rule below.
CREATE TRIGGER quotes_locked BEFORE UPDATE ON quotes
WHEN OLD.status != 'draft' AND (
       NEW.number IS NOT OLD.number OR NEW.version IS NOT OLD.version OR NEW.replaces_id IS NOT OLD.replaces_id
    OR NEW.title IS NOT OLD.title OR NEW.crm_company_id IS NOT OLD.crm_company_id
    OR NEW.crm_contact_id IS NOT OLD.crm_contact_id OR NEW.currency IS NOT OLD.currency
    OR NEW.tax_case IS NOT OLD.tax_case OR NEW.valid_until IS NOT OLD.valid_until
    OR NEW.text_before IS NOT OLD.text_before OR NEW.text_after IS NOT OLD.text_after
    OR NEW.net_cents IS NOT OLD.net_cents OR NEW.tax_cents IS NOT OLD.tax_cents
    OR NEW.amount_cents IS NOT OLD.amount_cents OR NEW.snapshot IS NOT OLD.snapshot
    OR NEW.finalised_on IS NOT OLD.finalised_on)
BEGIN SELECT RAISE(ABORT, 'quote is finalised: its content is locked'); END;

-- Never back to a draft; a replaced version stays replaced; an accepted
-- one is reopened before anything else happens to it.
CREATE TRIGGER quotes_status_flow BEFORE UPDATE OF status ON quotes
WHEN NEW.status != OLD.status AND NOT (
       (OLD.status = 'draft' AND NEW.status = 'open')
    OR (OLD.status = 'open' AND NEW.status IN ('accepted', 'declined', 'replaced'))
    OR (OLD.status = 'declined' AND NEW.status IN ('open', 'replaced'))
    OR (OLD.status = 'accepted' AND NEW.status = 'open'))
BEGIN SELECT RAISE(ABORT, 'quote status cannot change this way'); END;

CREATE TRIGGER quotes_keep_finalised BEFORE DELETE ON quotes
WHEN OLD.status != 'draft'
BEGIN SELECT RAISE(ABORT, 'quote is not a draft: it cannot be deleted'); END;

-- Deleting a draft cascades to its lines, which these allow.
CREATE TRIGGER quote_lines_locked_insert BEFORE INSERT ON quote_lines
WHEN (SELECT status FROM quotes WHERE id = NEW.quote_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'quote is finalised: its lines are locked'); END;
CREATE TRIGGER quote_lines_locked_update BEFORE UPDATE ON quote_lines
WHEN (SELECT status FROM quotes WHERE id = OLD.quote_id) != 'draft'
  OR (SELECT status FROM quotes WHERE id = NEW.quote_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'quote is finalised: its lines are locked'); END;
CREATE TRIGGER quote_lines_locked_delete BEFORE DELETE ON quote_lines
WHEN (SELECT status FROM quotes WHERE id = OLD.quote_id) != 'draft'
BEGIN SELECT RAISE(ABORT, 'quote is finalised: its lines are locked'); END;

-- What new quotes start with (Q5). NULL days: 30.
ALTER TABLE seller_settings ADD COLUMN quote_valid_days INTEGER;
ALTER TABLE seller_settings ADD COLUMN quote_text_before TEXT NOT NULL DEFAULT '';
ALTER TABLE seller_settings ADD COLUMN quote_text_after TEXT NOT NULL DEFAULT '';
