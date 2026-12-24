-- Triage inbox for shared mailboxes (plan mail-triage.md): new mail can
-- wait until someone decides whether it is a ticket and whether its
-- sender becomes a contact.

-- off: every new mail opens a ticket (as before);
-- unknown_senders: mail from senders without a contact waits;
-- all: every new mail waits. Replies to tickets never wait.
ALTER TABLE mailboxes ADD COLUMN triage TEXT NOT NULL DEFAULT 'off'
    CHECK (triage IN ('off', 'unknown_senders', 'all'));

-- One row per mail. A follow-up (a reply to a waiting mail, or the same
-- sender again) points at the first mail with parent_id and is decided
-- together with it.
CREATE TABLE inbox_mails (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    mailbox_id         INTEGER NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    parent_id          INTEGER REFERENCES inbox_mails(id) ON DELETE CASCADE,
    status             TEXT NOT NULL DEFAULT 'waiting'
                       CHECK (status IN ('waiting', 'accepted', 'dismissed')),
    -- The mail, as messages stores it.
    message_id         TEXT NOT NULL DEFAULT '',
    in_reply_to        TEXT NOT NULL DEFAULT '',
    mail_references    TEXT NOT NULL DEFAULT '',
    from_email         TEXT NOT NULL DEFAULT '',
    from_name          TEXT NOT NULL DEFAULT '',
    requester_email    TEXT NOT NULL DEFAULT '',
    requester_name     TEXT NOT NULL DEFAULT '',
    to_emails          TEXT NOT NULL DEFAULT '',
    cc_emails          TEXT NOT NULL DEFAULT '',
    subject            TEXT NOT NULL DEFAULT '',
    body               TEXT NOT NULL DEFAULT '',
    body_full          TEXT NOT NULL DEFAULT '',
    attachments        INTEGER NOT NULL DEFAULT 0,
    raw_path           TEXT NOT NULL DEFAULT '',
    received_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    -- The decision (training data for decision-models.md).
    dismiss_reason     TEXT NOT NULL DEFAULT ''
                       CHECK (dismiss_reason IN ('', 'marketing', 'newsletter', 'spam', 'other')),
    contact_action     TEXT NOT NULL DEFAULT ''
                       CHECK (contact_action IN ('', 'created', 'linked', 'none')),
    contact_id         INTEGER REFERENCES contacts(id) ON DELETE SET NULL,
    ticket_id          INTEGER REFERENCES tickets(id) ON DELETE SET NULL,
    -- Whether the mail was added to a ticket that already existed.
    joined_existing    INTEGER NOT NULL DEFAULT 0,
    category_id        INTEGER REFERENCES ticket_categories(id) ON DELETE SET NULL,
    priority           TEXT NOT NULL DEFAULT '',
    decided_by_user_id INTEGER,
    decided_by_label   TEXT NOT NULL DEFAULT '',
    decided_at         TEXT,
    -- Set when a dismissed mail's text was removed after the retention
    -- period; the decision, subject and sender domain stay.
    stripped_at        TEXT
);
CREATE INDEX idx_inbox_mails_waiting ON inbox_mails(mailbox_id, status, received_at);
CREATE INDEX idx_inbox_mails_message ON inbox_mails(mailbox_id, message_id);
CREATE INDEX idx_inbox_mails_parent ON inbox_mails(parent_id);

-- Ticket history: 'triage' marks changes made when a mail was accepted
-- from the inbox. SQLite can't change a CHECK, so the table is rebuilt.
CREATE TABLE ticket_events_new (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    ticket_id     INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    field         TEXT NOT NULL CHECK (field IN ('status', 'category', 'priority')),
    old_value     TEXT NOT NULL DEFAULT '',
    new_value     TEXT NOT NULL DEFAULT '',
    actor_user_id INTEGER,
    actor_label   TEXT NOT NULL DEFAULT '',
    source        TEXT NOT NULL DEFAULT 'manual'
                  CHECK (source IN ('manual', 'mail', 'triage', 'suggestion')),
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
INSERT INTO ticket_events_new SELECT * FROM ticket_events;
DROP TABLE ticket_events;
ALTER TABLE ticket_events_new RENAME TO ticket_events;
CREATE INDEX idx_ticket_events_ticket ON ticket_events(ticket_id, created_at);
