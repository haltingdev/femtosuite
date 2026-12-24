-- Triage inbox follow-ups: blocked senders, and waiting mail in the
-- suite search.

-- "Block sender" on dismiss: mail from this address to this mailbox is
-- dismissed on arrival. The reason is the one picked when blocking.
CREATE TABLE inbox_blocked_senders (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    mailbox_id         INTEGER NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    -- Lowercase, as ingest stores addresses.
    email              TEXT NOT NULL,
    reason             TEXT NOT NULL DEFAULT 'other',
    created_by_user_id INTEGER,
    created_by_label   TEXT NOT NULL DEFAULT '',
    created_at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE UNIQUE INDEX idx_inbox_blocked_senders_email ON inbox_blocked_senders(mailbox_id, email);

-- 1: dismissed by such a rule, not by a person. Keeps the decisions
-- people made (training data) apart from the automatic ones.
ALTER TABLE inbox_mails ADD COLUMN by_rule INTEGER NOT NULL DEFAULT 0;

-- Search (ADR 35): waiting mail is found under its conversation (the
-- first mail). Accepted mail is found as its ticket; dismissed mail is
-- left out, so newsletters don't fill the results.
CREATE TRIGGER inbox_mails_search_insert AFTER INSERT ON inbox_mails WHEN NEW.status = 'waiting' BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('inbox', COALESCE(NEW.parent_id, NEW.id), NEW.id,
            COALESCE(NULLIF(trim(NEW.subject), ''), NEW.requester_email),
            NEW.body || ' ' || NEW.requester_name || ' ' || NEW.requester_email || ' ' || NEW.from_name || ' ' || NEW.from_email);
END;
CREATE TRIGGER inbox_mails_search_decided AFTER UPDATE OF status ON inbox_mails
WHEN OLD.status = 'waiting' AND NEW.status <> 'waiting' BEGIN
    DELETE FROM search_index WHERE kind = 'inbox' AND source_id = OLD.id;
END;
CREATE TRIGGER inbox_mails_search_undone AFTER UPDATE OF status ON inbox_mails
WHEN OLD.status <> 'waiting' AND NEW.status = 'waiting' BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('inbox', COALESCE(NEW.parent_id, NEW.id), NEW.id,
            COALESCE(NULLIF(trim(NEW.subject), ''), NEW.requester_email),
            NEW.body || ' ' || NEW.requester_name || ' ' || NEW.requester_email || ' ' || NEW.from_name || ' ' || NEW.from_email);
END;
CREATE TRIGGER inbox_mails_search_delete AFTER DELETE ON inbox_mails BEGIN
    DELETE FROM search_index WHERE kind = 'inbox' AND source_id = OLD.id;
END;

-- What waits already.
INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'inbox', COALESCE(parent_id, id), id, COALESCE(NULLIF(trim(subject), ''), requester_email),
           body || ' ' || requester_name || ' ' || requester_email || ' ' || from_name || ' ' || from_email
    FROM inbox_mails WHERE status = 'waiting';
