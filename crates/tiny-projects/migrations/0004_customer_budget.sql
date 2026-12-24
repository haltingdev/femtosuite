-- Customer and hour budget per project (plan time-tracking.md step 4).
-- crm_company_id is a loose reference to a tiny-crm company (ADR 5):
-- hours booked on the project count for that customer in tiny-time and
-- the CRM. budget_minutes is the hour budget; tiny-time reports and the
-- project page warn at 80 % and 100 %.
ALTER TABLE projects ADD COLUMN crm_company_id INTEGER;
ALTER TABLE projects ADD COLUMN budget_minutes INTEGER CHECK (budget_minutes IS NULL OR budget_minutes >= 0);
