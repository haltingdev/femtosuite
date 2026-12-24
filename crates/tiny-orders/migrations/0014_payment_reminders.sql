-- Payment reminders (plan reminders-recurring.md, R1): a reminder is a
-- send of the invoice with a level. 0 is the invoice itself; 1 is the
-- payment reminder, 2 and 3 the first and second dunning notice.
ALTER TABLE invoice_sends ADD COLUMN reminder_level INTEGER NOT NULL DEFAULT 0
    CHECK (reminder_level BETWEEN 0 AND 3);
