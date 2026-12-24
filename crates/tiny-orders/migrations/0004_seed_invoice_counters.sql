-- Seed the per-year invoice counters (ADR 15) from invoices that
-- already exist.
--
-- Migration 0002 created `invoice_counters` empty. On a database that
-- already held invoices (numbered `INV-<year>-<seq>` by the old
-- MAX(id)+1 scheme), the first new invoice of that year got sequence
-- 0001 again, hit the UNIQUE constraint on `number`, and rolled back
-- the counter increment with it, so every later attempt failed the
-- same way. Raising each year's counter to the highest number already
-- issued fixes that; counters that are already higher are kept.

INSERT INTO invoice_counters (year, last_number)
SELECT CAST(substr(number, 5, 4) AS INTEGER) AS year,
       MAX(CAST(substr(number, 10) AS INTEGER)) AS last_number
FROM invoices
WHERE number GLOB 'INV-[0-9][0-9][0-9][0-9]-[0-9]*'
GROUP BY year
ON CONFLICT(year) DO UPDATE SET last_number = MAX(last_number, excluded.last_number);
