-- Fields for sorting and deciding (plan docs/plans/crm-fields.md):
-- tags on companies and contacts, a primary contact per company,
-- ticket category and priority, and a change history for tickets.

-- Tags: one shared list per scope. Anyone creates them while tagging;
-- admins rename, merge and delete them.
CREATE TABLE tags (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    scope      TEXT NOT NULL CHECK (scope IN ('company', 'contact')),
    name       TEXT NOT NULL,
    -- The name lowercased by the app (Unicode, unlike COLLATE NOCASE,
    -- which folds only ASCII): "Öffentlich" and "öffentlich" are one tag.
    name_key   TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE UNIQUE INDEX idx_tags_scope_name ON tags(scope, name_key);

CREATE TABLE company_tags (
    company_id INTEGER NOT NULL REFERENCES companies(id) ON DELETE CASCADE,
    tag_id     INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (company_id, tag_id)
);
CREATE INDEX idx_company_tags_tag ON company_tags(tag_id);

CREATE TABLE contact_tags (
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    tag_id     INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (contact_id, tag_id)
);
CREATE INDEX idx_contact_tags_tag ON contact_tags(tag_id);

-- The company's default addressee; must be one of its contacts (checked
-- in the contract crate). Cleared when the contact goes.
ALTER TABLE companies ADD COLUMN primary_contact_id INTEGER
    REFERENCES contacts(id) ON DELETE SET NULL;

-- Ticket categories: a short list admins keep. Archived instead of
-- deleted, so history entries keep a name.
CREATE TABLE ticket_categories (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    position   INTEGER NOT NULL DEFAULT 0,
    archived   INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE UNIQUE INDEX idx_ticket_categories_name ON ticket_categories(name COLLATE NOCASE);

ALTER TABLE tickets ADD COLUMN category_id INTEGER
    REFERENCES ticket_categories(id) ON DELETE SET NULL;
ALTER TABLE tickets ADD COLUMN priority TEXT NOT NULL DEFAULT 'normal'
    CHECK (priority IN ('low', 'normal', 'high', 'urgent'));
CREATE INDEX idx_tickets_category ON tickets(category_id);

-- Who changed what on a ticket, and from where. `old_value`/`new_value`
-- hold the status or priority value, or the category id ('' = none).
-- `source`: 'manual' (web, REST, MCP), 'mail' (ingest reopened it);
-- later 'suggestion' for an accepted model suggestion.
CREATE TABLE ticket_events (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    ticket_id     INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    field         TEXT NOT NULL CHECK (field IN ('status', 'category', 'priority')),
    old_value     TEXT NOT NULL DEFAULT '',
    new_value     TEXT NOT NULL DEFAULT '',
    actor_user_id INTEGER,
    actor_label   TEXT NOT NULL DEFAULT '',
    source        TEXT NOT NULL DEFAULT 'manual' CHECK (source IN ('manual', 'mail', 'suggestion')),
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX idx_ticket_events_ticket ON ticket_events(ticket_id, created_at);

-- Search (ADR 35): a company or contact is also found by its tags.
-- The body is rebuilt from the record's own fields plus its tag names.
CREATE TRIGGER company_tags_search_insert AFTER INSERT ON company_tags BEGIN
    UPDATE search_index SET body = (
        SELECT COALESCE(group_concat(t.name, ' '), '') FROM company_tags ct JOIN tags t ON t.id = ct.tag_id
        WHERE ct.company_id = NEW.company_id)
    WHERE kind = 'company' AND source_id = NEW.company_id;
END;
CREATE TRIGGER company_tags_search_delete AFTER DELETE ON company_tags BEGIN
    UPDATE search_index SET body = (
        SELECT COALESCE(group_concat(t.name, ' '), '') FROM company_tags ct JOIN tags t ON t.id = ct.tag_id
        WHERE ct.company_id = OLD.company_id)
    WHERE kind = 'company' AND source_id = OLD.company_id;
END;
CREATE TRIGGER contact_tags_search_insert AFTER INSERT ON contact_tags BEGIN
    UPDATE search_index SET body = (
        SELECT c.email || ' ' || c.phone || ' ' || c.notes || ' ' || COALESCE((
            SELECT group_concat(t.name, ' ') FROM contact_tags ct JOIN tags t ON t.id = ct.tag_id
            WHERE ct.contact_id = c.id), '')
        FROM contacts c WHERE c.id = NEW.contact_id)
    WHERE kind = 'contact' AND source_id = NEW.contact_id;
END;
CREATE TRIGGER contact_tags_search_delete AFTER DELETE ON contact_tags BEGIN
    UPDATE search_index SET body = (
        SELECT c.email || ' ' || c.phone || ' ' || c.notes || ' ' || COALESCE((
            SELECT group_concat(t.name, ' ') FROM contact_tags ct JOIN tags t ON t.id = ct.tag_id
            WHERE ct.contact_id = c.id), '')
        FROM contacts c WHERE c.id = OLD.contact_id)
    WHERE kind = 'contact' AND source_id = OLD.contact_id;
END;
-- The contact update trigger from 0007 rebuilds the body without tags;
-- replace it with one that keeps them.
DROP TRIGGER contacts_search_update;
CREATE TRIGGER contacts_search_update AFTER UPDATE OF name, email, phone, notes ON contacts BEGIN
    DELETE FROM search_index WHERE kind = 'contact' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('contact', NEW.id, NEW.id, NEW.name, NEW.email || ' ' || NEW.phone || ' ' || NEW.notes || ' ' || COALESCE((
        SELECT group_concat(t.name, ' ') FROM contact_tags ct JOIN tags t ON t.id = ct.tag_id
        WHERE ct.contact_id = NEW.id), ''));
END;
-- A renamed tag is found under its new name.
CREATE TRIGGER tags_search_rename AFTER UPDATE OF name ON tags BEGIN
    UPDATE search_index SET body = (
        SELECT COALESCE(group_concat(t.name, ' '), '') FROM company_tags ct JOIN tags t ON t.id = ct.tag_id
        WHERE ct.company_id = search_index.source_id)
    WHERE kind = 'company' AND source_id IN (SELECT company_id FROM company_tags WHERE tag_id = NEW.id);
    UPDATE search_index SET body = (
        SELECT c.email || ' ' || c.phone || ' ' || c.notes || ' ' || COALESCE((
            SELECT group_concat(t.name, ' ') FROM contact_tags ct JOIN tags t ON t.id = ct.tag_id
            WHERE ct.contact_id = c.id), '')
        FROM contacts c WHERE c.id = search_index.source_id)
    WHERE kind = 'contact' AND source_id IN (SELECT contact_id FROM contact_tags WHERE tag_id = NEW.id);
END;
