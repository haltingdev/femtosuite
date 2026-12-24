-- Deal values carry an ISO 4217 currency code (i18n plan step 1:
-- replaces the hard-coded "$" display). Existing deals default to EUR;
-- new deals default to TINY_DEFAULT_CURRENCY at creation time.

ALTER TABLE deals ADD COLUMN currency TEXT NOT NULL DEFAULT 'EUR';
