-- tiny-time step 5 (ADR 38): the billing API for customer billing in
-- tiny-orders. service_id is a tiny-orders service type and invoice_id
-- the tiny-orders invoice that billed the entry; both loose (ADR 5).
ALTER TABLE entries ADD COLUMN service_id INTEGER;
ALTER TABLE entries ADD COLUMN invoice_id INTEGER;
CREATE INDEX idx_entries_invoice ON entries(invoice_id);
