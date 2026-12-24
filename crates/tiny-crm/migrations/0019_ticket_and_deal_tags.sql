-- Tags on tickets and deals (ADR 71).

-- `tags.scope` only allows companies and contacts, and a CHECK can't be
-- widened without rebuilding the table, so these scopes get a table of
-- their own. The app allows only its own scopes; without a CHECK here
-- the next scope needs no third table.
-- Ids start above a billion: `/tags/{id}` then names one tag, whichever
-- table it is in.
CREATE TABLE work_tags (
    id         INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 1000000000),
    scope      TEXT NOT NULL,
    name       TEXT NOT NULL,
    -- As in `tags`: the name lowercased by the app.
    name_key   TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
INSERT INTO sqlite_sequence (name, seq) VALUES ('work_tags', 1000000000);
CREATE UNIQUE INDEX idx_work_tags_scope_name ON work_tags(scope, name_key);

CREATE TABLE ticket_tags (
    ticket_id INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    tag_id    INTEGER NOT NULL REFERENCES work_tags(id) ON DELETE CASCADE,
    PRIMARY KEY (ticket_id, tag_id)
);
CREATE INDEX idx_ticket_tags_tag ON ticket_tags(tag_id);

CREATE TABLE deal_tags (
    deal_id INTEGER NOT NULL REFERENCES deals(id) ON DELETE CASCADE,
    tag_id  INTEGER NOT NULL REFERENCES work_tags(id) ON DELETE CASCADE,
    PRIMARY KEY (deal_id, tag_id)
);
CREATE INDEX idx_deal_tags_tag ON deal_tags(tag_id);

-- Search (ADR 35): tickets and deals are also found by their tags, like
-- companies and contacts (0010).
CREATE TRIGGER ticket_tags_search_insert AFTER INSERT ON ticket_tags BEGIN
    UPDATE search_index SET body = (
        SELECT k.requester_name || ' ' || k.requester_email || ' ' || COALESCE((
            SELECT group_concat(t.name, ' ') FROM ticket_tags l JOIN work_tags t ON t.id = l.tag_id
            WHERE l.ticket_id = k.id), '')
        FROM tickets k WHERE k.id = NEW.ticket_id)
    WHERE kind = 'ticket' AND source_id = NEW.ticket_id;
END;
-- Not while the ticket itself is deleted: its row is gone then, and
-- tickets_search_delete clears the index.
CREATE TRIGGER ticket_tags_search_delete AFTER DELETE ON ticket_tags
WHEN EXISTS (SELECT 1 FROM tickets WHERE id = OLD.ticket_id) BEGIN
    UPDATE search_index SET body = (
        SELECT k.requester_name || ' ' || k.requester_email || ' ' || COALESCE((
            SELECT group_concat(t.name, ' ') FROM ticket_tags l JOIN work_tags t ON t.id = l.tag_id
            WHERE l.ticket_id = k.id), '')
        FROM tickets k WHERE k.id = OLD.ticket_id)
    WHERE kind = 'ticket' AND source_id = OLD.ticket_id;
END;
CREATE TRIGGER deal_tags_search_insert AFTER INSERT ON deal_tags BEGIN
    UPDATE search_index SET body = (
        SELECT COALESCE(group_concat(t.name, ' '), '') FROM deal_tags l JOIN work_tags t ON t.id = l.tag_id
        WHERE l.deal_id = NEW.deal_id)
    WHERE kind = 'deal' AND source_id = NEW.deal_id;
END;
CREATE TRIGGER deal_tags_search_delete AFTER DELETE ON deal_tags BEGIN
    UPDATE search_index SET body = (
        SELECT COALESCE(group_concat(t.name, ' '), '') FROM deal_tags l JOIN work_tags t ON t.id = l.tag_id
        WHERE l.deal_id = OLD.deal_id)
    WHERE kind = 'deal' AND source_id = OLD.deal_id;
END;
-- The ticket update trigger from 0007 rebuilds the body without tags;
-- replace it with one that keeps them.
DROP TRIGGER tickets_search_update;
CREATE TRIGGER tickets_search_update AFTER UPDATE OF subject, requester_name, requester_email ON tickets BEGIN
    DELETE FROM search_index WHERE kind = 'ticket' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('ticket', NEW.id, NEW.id, NEW.subject, NEW.requester_name || ' ' || NEW.requester_email || ' ' || COALESCE((
        SELECT group_concat(t.name, ' ') FROM ticket_tags l JOIN work_tags t ON t.id = l.tag_id
        WHERE l.ticket_id = NEW.id), ''));
    UPDATE search_index SET title = NEW.subject WHERE kind = 'ticket_message' AND record_id = NEW.id;
END;
-- A renamed tag is found under its new name.
CREATE TRIGGER work_tags_search_rename AFTER UPDATE OF name ON work_tags BEGIN
    UPDATE search_index SET body = (
        SELECT k.requester_name || ' ' || k.requester_email || ' ' || COALESCE((
            SELECT group_concat(t.name, ' ') FROM ticket_tags l JOIN work_tags t ON t.id = l.tag_id
            WHERE l.ticket_id = k.id), '')
        FROM tickets k WHERE k.id = search_index.source_id)
    WHERE kind = 'ticket' AND source_id IN (SELECT ticket_id FROM ticket_tags WHERE tag_id = NEW.id);
    UPDATE search_index SET body = (
        SELECT COALESCE(group_concat(t.name, ' '), '') FROM deal_tags l JOIN work_tags t ON t.id = l.tag_id
        WHERE l.deal_id = search_index.source_id)
    WHERE kind = 'deal' AND source_id IN (SELECT deal_id FROM deal_tags WHERE tag_id = NEW.id);
END;
