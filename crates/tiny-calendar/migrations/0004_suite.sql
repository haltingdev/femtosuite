-- The calendar and the rest of the suite (ADR 82).

-- Which of the suite's dates a person has switched on or off. Without a
-- row they show.
CREATE TABLE shown_layers (
    person_id INTEGER NOT NULL,
    -- 'holiday', 'absence', 'task', 'invoice'
    layer     TEXT NOT NULL,
    shown     INTEGER NOT NULL,
    PRIMARY KEY (person_id, layer)
);

-- Records of other apps an event is about, such as crm, contact, 12.
CREATE TABLE event_links (
    event_id  INTEGER NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    app       TEXT NOT NULL,
    kind      TEXT NOT NULL,
    record_id INTEGER NOT NULL,
    PRIMARY KEY (event_id, app, kind, record_id)
);
CREATE INDEX event_links_record ON event_links (app, kind, record_id);

-- Suite-wide search (tiny_core::search). Place, notes and what differs in
-- single occurrences are only in the source, so the app writes them here.
ALTER TABLE events ADD COLUMN search_text TEXT NOT NULL DEFAULT '';

CREATE VIRTUAL TABLE search_index USING fts5(
    kind UNINDEXED,
    record_id UNINDEXED,
    source_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER search_event_ai AFTER INSERT ON events WHEN NEW.deleted_at IS NULL BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('event', NEW.id, NEW.id, NEW.title, NEW.search_text);
END;
CREATE TRIGGER search_event_au AFTER UPDATE OF title, search_text, deleted_at ON events BEGIN
    DELETE FROM search_index WHERE kind = 'event' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'event', NEW.id, NEW.id, NEW.title, NEW.search_text WHERE NEW.deleted_at IS NULL;
END;
CREATE TRIGGER search_event_ad AFTER DELETE ON events BEGIN
    DELETE FROM search_index WHERE kind = 'event' AND source_id = OLD.id;
END;

INSERT INTO search_index (kind, record_id, source_id, title, body)
SELECT 'event', id, id, title, '' FROM events WHERE deleted_at IS NULL;
