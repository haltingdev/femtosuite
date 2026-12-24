-- Billing details of a company or contact (ADR 40, plan
-- customer-billing.md B5): what an invoice needs of its buyer. One row
-- per company or per contact, deleted with it. Empty strings are "not
-- set"; an empty name means the company's or contact's own name.
CREATE TABLE billing_details (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id         INTEGER UNIQUE REFERENCES companies(id) ON DELETE CASCADE,
    contact_id         INTEGER UNIQUE REFERENCES contacts(id) ON DELETE CASCADE,
    name               TEXT NOT NULL DEFAULT '',
    street             TEXT NOT NULL DEFAULT '',
    postcode           TEXT NOT NULL DEFAULT '',
    city               TEXT NOT NULL DEFAULT '',
    country            TEXT NOT NULL DEFAULT '',
    vat_id             TEXT NOT NULL DEFAULT '',
    invoice_email      TEXT NOT NULL DEFAULT '',
    payment_terms_days INTEGER CHECK (payment_terms_days BETWEEN 0 AND 365),
    buyer_reference    TEXT NOT NULL DEFAULT '',
    updated_at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    CHECK ((company_id IS NULL) != (contact_id IS NULL))
);
