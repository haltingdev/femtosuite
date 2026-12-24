-- Email tickets step 5: who sees a mailbox's tickets.
-- everyone: every signed-in user (the default, as before);
-- members: admins and the users listed in mailbox_members only.
ALTER TABLE mailboxes ADD COLUMN visibility TEXT NOT NULL DEFAULT 'everyone'
    CHECK (visibility IN ('everyone', 'members'));

-- user_id is a tiny-auth user id (a loose id, ADR 5).
CREATE TABLE mailbox_members (
    mailbox_id INTEGER NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    user_id    INTEGER NOT NULL,
    PRIMARY KEY (mailbox_id, user_id)
);
CREATE INDEX idx_mailbox_members_user ON mailbox_members(user_id);
