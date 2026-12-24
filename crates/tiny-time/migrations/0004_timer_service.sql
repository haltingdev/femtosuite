-- The service type of a running timer (a tiny-orders service type,
-- loose, ADR 5), so the entry it makes carries it (ADR 53 follow-up).
ALTER TABLE timers ADD COLUMN service_id INTEGER;
