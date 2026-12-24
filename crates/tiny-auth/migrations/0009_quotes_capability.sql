-- Quotes in tiny-orders come with a capability of their own (plan
-- quotes.md, Q11). Groups that write invoices write quotes too, until
-- an admin changes that.
INSERT OR IGNORE INTO group_capabilities (group_id, capability)
SELECT group_id, 'orders.quotes.manage' FROM group_capabilities WHERE capability = 'orders.invoices.issue';
