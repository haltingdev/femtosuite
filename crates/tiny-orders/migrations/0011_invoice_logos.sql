-- The org logo as issued invoices show it (plan settings.md, step 6).
-- Copied from tiny-auth when an invoice is issued and kept by its
-- content hash, so an invoice's PDF keeps the logo it was issued with
-- even after the org changes or removes it (ADR 40: issued invoices
-- don't change).
CREATE TABLE invoice_logos (
    version      TEXT PRIMARY KEY,           -- first 16 hex chars of SHA-256
    content_type TEXT NOT NULL CHECK (content_type IN ('image/png', 'image/svg+xml')),
    data         BLOB NOT NULL,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
