-- Tiny Orders: per-year invoice number counters (ADR 15).
--
-- German bookkeeping (GoBD) requires invoice numbers to be unique,
-- sequential per year, and NEVER reused — even when an invoice is
-- deleted. The sequence therefore lives in its own counter table,
-- keyed by year, which only ever increments:
--   - deleting an invoice does not touch the counter (no reuse),
--   - a new year starts a fresh sequence (INV-<year>-0001),
--   - the increment happens in the same transaction as the insert.

CREATE TABLE invoice_counters (
    year        INTEGER PRIMARY KEY,
    last_number INTEGER NOT NULL DEFAULT 0
);
