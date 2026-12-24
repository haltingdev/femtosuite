-- Order provenance (ADR 25): which source an order came from.
--
-- A source may only create or update its own orders, so one leaked
-- ingest token can't rewrite orders (and the invoices built on them)
-- that came from a different system. Orders synced before this
-- migration have no source; the first source that delivers the same
-- external_id claims them.
--
-- No foreign key on purpose: when a source is deleted its orders keep
-- the (never reused, AUTOINCREMENT) id, so no other source can claim
-- them afterwards.
ALTER TABLE orders ADD COLUMN source_id INTEGER;

CREATE INDEX idx_orders_source ON orders(source_id);
