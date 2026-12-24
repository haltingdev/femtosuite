-- Mailbox access by groups (plan permissions.md step 2, ADR 37): a
-- `members` mailbox's tickets are visible to admins and to the members
-- of these tiny-auth groups. The per-user list in mailbox_members is
-- the older way; an admin converts it to groups once ("Convert to
-- groups" on the mailbox list), until then it still counts.
CREATE TABLE mailbox_groups (
    mailbox_id INTEGER NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    group_id   INTEGER NOT NULL,
    PRIMARY KEY (mailbox_id, group_id)
);
