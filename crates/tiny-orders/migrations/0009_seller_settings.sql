-- Seller settings (ADR 40, plan customer-billing.md step 2): one row,
-- edited by admins. Empty strings are "not set"; completeness is
-- checked when an invoice is issued.
CREATE TABLE seller_settings (
    id                 INTEGER PRIMARY KEY CHECK (id = 1),
    name               TEXT NOT NULL DEFAULT '',
    street             TEXT NOT NULL DEFAULT '',
    postcode           TEXT NOT NULL DEFAULT '',
    city               TEXT NOT NULL DEFAULT '',
    country            TEXT NOT NULL DEFAULT 'DE',
    vat_id             TEXT NOT NULL DEFAULT '',
    tax_number         TEXT NOT NULL DEFAULT '',
    email              TEXT NOT NULL DEFAULT '',
    phone              TEXT NOT NULL DEFAULT '',
    account_holder     TEXT NOT NULL DEFAULT '',
    iban               TEXT NOT NULL DEFAULT '',
    bic                TEXT NOT NULL DEFAULT '',
    payment_terms_days INTEGER CHECK (payment_terms_days BETWEEN 0 AND 365),
    footer             TEXT NOT NULL DEFAULT '',
    small_business     INTEGER NOT NULL DEFAULT 0 CHECK (small_business IN (0, 1)),
    updated_at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
INSERT INTO seller_settings (id) VALUES (1);
