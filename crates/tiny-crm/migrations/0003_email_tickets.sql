-- Tickets from email (plan email-tickets, step 2): mailboxes, the
-- requester on tickets, mail metadata on messages, contact provenance.
-- Login/sync columns of mailboxes arrive with IMAP fetching (0004).

CREATE TABLE mailboxes (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    name                 TEXT NOT NULL,
    -- The From of replies; also the loop guard (mail from any mailbox
    -- address is never imported).
    address              TEXT NOT NULL UNIQUE COLLATE NOCASE,
    enabled              INTEGER NOT NULL DEFAULT 1,
    -- Unknown senders become contacts (source = 'email').
    auto_create_contacts INTEGER NOT NULL DEFAULT 1,
    created_at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

ALTER TABLE contacts ADD COLUMN source TEXT NOT NULL DEFAULT 'manual'
    CHECK (source IN ('manual', 'email'));
ALTER TABLE contacts ADD COLUMN source_mailbox_id INTEGER
    REFERENCES mailboxes(id) ON DELETE SET NULL;

ALTER TABLE tickets ADD COLUMN mailbox_id INTEGER
    REFERENCES mailboxes(id) ON DELETE SET NULL;
ALTER TABLE tickets ADD COLUMN requester_email TEXT NOT NULL DEFAULT '';
ALTER TABLE tickets ADD COLUMN requester_name TEXT NOT NULL DEFAULT '';

ALTER TABLE messages ADD COLUMN mailbox_id INTEGER
    REFERENCES mailboxes(id) ON DELETE SET NULL;
-- Message-ID header without brackets; for mail without one, "sha256:<hex>"
-- of the raw bytes. Unique per mailbox (dedup on re-fetch).
ALTER TABLE messages ADD COLUMN message_id TEXT;
ALTER TABLE messages ADD COLUMN in_reply_to TEXT NOT NULL DEFAULT '';
-- Space-separated ids, oldest first.
ALTER TABLE messages ADD COLUMN mail_references TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN from_email TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN from_name TEXT NOT NULL DEFAULT '';
-- Comma-separated addresses.
ALTER TABLE messages ADD COLUMN to_emails TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN cc_emails TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN subject TEXT NOT NULL DEFAULT '';
-- `body` holds the cleaned text (quoted history stripped); the full
-- text stays here. Empty for messages typed in by hand.
ALTER TABLE messages ADD COLUMN body_full TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN attachments INTEGER NOT NULL DEFAULT 0;
-- Path of the stored .eml, relative to TINY_MAIL_DIR.
ALTER TABLE messages ADD COLUMN raw_path TEXT NOT NULL DEFAULT '';
-- tiny-auth user id of the person who wrote an outbound message.
ALTER TABLE messages ADD COLUMN author_user_id INTEGER;
ALTER TABLE messages ADD COLUMN author_label TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN delivery_status TEXT NOT NULL DEFAULT 'none'
    CHECK (delivery_status IN ('none', 'queued', 'sent', 'failed'));
ALTER TABLE messages ADD COLUMN delivery_error TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN next_attempt_at TEXT;

CREATE UNIQUE INDEX idx_messages_mailbox_message_id
    ON messages(mailbox_id, message_id) WHERE message_id IS NOT NULL;
CREATE INDEX idx_messages_message_id ON messages(message_id);
CREATE INDEX idx_messages_delivery ON messages(delivery_status);
CREATE INDEX idx_tickets_mailbox ON tickets(mailbox_id);
CREATE INDEX idx_contacts_email ON contacts(lower(email));
