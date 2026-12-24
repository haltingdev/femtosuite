-- Suite-wide search (plan docs/plans/search.md, tiny_core::search).

CREATE VIRTUAL TABLE search_index USING fts5(
    kind UNINDEXED,
    record_id UNINDEXED,
    source_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER projects_search_insert AFTER INSERT ON projects BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES ('project', NEW.id, NEW.id, NEW.name, NEW.description);
END;
CREATE TRIGGER projects_search_update AFTER UPDATE OF name, description ON projects BEGIN
    DELETE FROM search_index WHERE kind = 'project' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES ('project', NEW.id, NEW.id, NEW.name, NEW.description);
END;
CREATE TRIGGER projects_search_delete AFTER DELETE ON projects BEGIN
    DELETE FROM search_index WHERE kind = 'project' AND source_id = OLD.id;
END;

CREATE TRIGGER tasks_search_insert AFTER INSERT ON tasks BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES ('task', NEW.id, NEW.id, NEW.title, NEW.notes);
END;
CREATE TRIGGER tasks_search_update AFTER UPDATE OF title, notes ON tasks BEGIN
    DELETE FROM search_index WHERE kind = 'task' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES ('task', NEW.id, NEW.id, NEW.title, NEW.notes);
END;
CREATE TRIGGER tasks_search_delete AFTER DELETE ON tasks BEGIN
    DELETE FROM search_index WHERE kind = 'task' AND source_id = OLD.id;
END;

INSERT INTO search_index (kind, record_id, source_id, title, body) SELECT 'project', id, id, name, description FROM projects;
INSERT INTO search_index (kind, record_id, source_id, title, body) SELECT 'task', id, id, title, notes FROM tasks;
