-- Suite-wide search (plan docs/plans/search.md, tiny_core::search).
-- One FTS5 table, kept current by triggers. Ticket messages are
-- indexed as 'ticket_message' with record_id = their ticket, so a hit
-- in a message shows (and is filtered) as its ticket.

CREATE VIRTUAL TABLE search_index USING fts5(
    kind UNINDEXED,
    record_id UNINDEXED,
    source_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

-- Contacts: name; email, phone and notes as text.
CREATE TRIGGER contacts_search_insert AFTER INSERT ON contacts BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('contact', NEW.id, NEW.id, NEW.name, NEW.email || ' ' || NEW.phone || ' ' || NEW.notes);
END;
CREATE TRIGGER contacts_search_update AFTER UPDATE OF name, email, phone, notes ON contacts BEGIN
    DELETE FROM search_index WHERE kind = 'contact' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('contact', NEW.id, NEW.id, NEW.name, NEW.email || ' ' || NEW.phone || ' ' || NEW.notes);
END;
CREATE TRIGGER contacts_search_delete AFTER DELETE ON contacts BEGIN
    DELETE FROM search_index WHERE kind = 'contact' AND source_id = OLD.id;
END;

-- Companies: name.
CREATE TRIGGER companies_search_insert AFTER INSERT ON companies BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES ('company', NEW.id, NEW.id, NEW.name, '');
END;
CREATE TRIGGER companies_search_update AFTER UPDATE OF name ON companies BEGIN
    UPDATE search_index SET title = NEW.name WHERE kind = 'company' AND source_id = OLD.id;
END;
CREATE TRIGGER companies_search_delete AFTER DELETE ON companies BEGIN
    DELETE FROM search_index WHERE kind = 'company' AND source_id = OLD.id;
END;

-- Deals: title.
CREATE TRIGGER deals_search_insert AFTER INSERT ON deals BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES ('deal', NEW.id, NEW.id, NEW.title, '');
END;
CREATE TRIGGER deals_search_update AFTER UPDATE OF title ON deals BEGIN
    UPDATE search_index SET title = NEW.title WHERE kind = 'deal' AND source_id = OLD.id;
END;
CREATE TRIGGER deals_search_delete AFTER DELETE ON deals BEGIN
    DELETE FROM search_index WHERE kind = 'deal' AND source_id = OLD.id;
END;

-- Tickets: subject; who asked as text.
CREATE TRIGGER tickets_search_insert AFTER INSERT ON tickets BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('ticket', NEW.id, NEW.id, NEW.subject, NEW.requester_name || ' ' || NEW.requester_email);
END;
CREATE TRIGGER tickets_search_update AFTER UPDATE OF subject, requester_name, requester_email ON tickets BEGIN
    DELETE FROM search_index WHERE kind = 'ticket' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('ticket', NEW.id, NEW.id, NEW.subject, NEW.requester_name || ' ' || NEW.requester_email);
    UPDATE search_index SET title = NEW.subject WHERE kind = 'ticket_message' AND record_id = NEW.id;
END;
CREATE TRIGGER tickets_search_delete AFTER DELETE ON tickets BEGIN
    DELETE FROM search_index WHERE kind IN ('ticket', 'ticket_message') AND record_id = OLD.id;
END;

-- Messages: their text, under their ticket's subject.
CREATE TRIGGER messages_search_insert AFTER INSERT ON messages BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'ticket_message', NEW.ticket_id, NEW.id, t.subject, NEW.body || ' ' || NEW.from_name || ' ' || NEW.from_email
    FROM tickets t WHERE t.id = NEW.ticket_id;
END;
CREATE TRIGGER messages_search_update AFTER UPDATE OF body ON messages BEGIN
    UPDATE search_index SET body = NEW.body || ' ' || NEW.from_name || ' ' || NEW.from_email
    WHERE kind = 'ticket_message' AND source_id = OLD.id;
END;
CREATE TRIGGER messages_search_delete AFTER DELETE ON messages BEGIN
    DELETE FROM search_index WHERE kind = 'ticket_message' AND source_id = OLD.id;
END;

-- What exists already.
INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'contact', id, id, name, email || ' ' || phone || ' ' || notes FROM contacts;
INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'company', id, id, name, '' FROM companies;
INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'deal', id, id, title, '' FROM deals;
INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'ticket', id, id, subject, requester_name || ' ' || requester_email FROM tickets;
INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'ticket_message', m.ticket_id, m.id, t.subject, m.body || ' ' || m.from_name || ' ' || m.from_email
    FROM messages m JOIN tickets t ON t.id = m.ticket_id;
