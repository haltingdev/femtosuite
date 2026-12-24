-- Email tickets step 4: outbound replies.
-- Optionally copy each sent reply into the mailbox's Sent folder over
-- IMAP, so it shows in the provider's webmail.
ALTER TABLE mailboxes ADD COLUMN append_sent INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mailboxes ADD COLUMN sent_folder TEXT NOT NULL DEFAULT 'Sent';
-- When an outbound mail was handed to the SMTP server.
ALTER TABLE messages ADD COLUMN sent_at TEXT;
CREATE INDEX idx_messages_outbox ON messages(delivery_status, next_attempt_at);
