-- Service types, bill rates and the rounding of hours (plan
-- customer-billing.md step 5, B7, B8, B10, B22–B25).

-- Kinds of work with their own price. tiny-time entries refer to them
-- by id (loose, ADR 5), so they are archived, never deleted.
CREATE TABLE service_types (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    unit       TEXT NOT NULL DEFAULT 'h' CHECK (unit IN ('h', 'pcs', 'day', 'flat')),
    archived   INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE UNIQUE INDEX idx_service_types_name ON service_types(name COLLATE NOCASE);

-- Bill rates (B7): the more of company, project and service type are
-- set, the more specific. A project rate is always a company's (B23).
-- One rate per key and start date.
CREATE TABLE bill_rates (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    crm_company_id  INTEGER,
    project_id      INTEGER,
    service_type_id INTEGER REFERENCES service_types(id),
    currency        TEXT NOT NULL,
    amount_cents    INTEGER NOT NULL CHECK (amount_cents >= 0),
    valid_from      TEXT NOT NULL,
    note            TEXT NOT NULL DEFAULT '',
    created_by      TEXT NOT NULL DEFAULT '',
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    CHECK (project_id IS NULL OR crm_company_id IS NOT NULL)
);
CREATE UNIQUE INDEX idx_bill_rates_key
    ON bill_rates(COALESCE(crm_company_id, 0), COALESCE(project_id, 0), COALESCE(service_type_id, 0), currency, valid_from);

-- Rounding of hours (B10, B25): company 0 is the org default.
CREATE TABLE billing_rounding (
    crm_company_id INTEGER PRIMARY KEY,
    mode           TEXT NOT NULL CHECK (mode IN ('entry', 'line')),
    minutes        INTEGER NOT NULL CHECK (minutes IN (1, 6, 15, 30))
);
INSERT INTO billing_rounding (crm_company_id, mode, minutes) VALUES (0, 'line', 15);

-- A line's service type and the rate its price came from (B24). A rate
-- used by a line is kept: the foreign key refuses deleting it.
ALTER TABLE invoice_lines ADD COLUMN service_type_id INTEGER REFERENCES service_types(id);
ALTER TABLE invoice_lines ADD COLUMN rate_id INTEGER REFERENCES bill_rates(id);
