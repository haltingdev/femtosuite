-- tiny-files: folders, files, search index (ADR 36).
--
-- A file row is metadata; the content is a blob in the store (S3 or a
-- local folder), keyed by its SHA-256, so identical uploads share one
-- blob. A blob is removed when the last file using it is deleted.

CREATE TABLE folders (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id  INTEGER REFERENCES folders(id) ON DELETE RESTRICT,
    name       TEXT NOT NULL,
    created_by TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_folders_parent ON folders(parent_id);

CREATE TABLE files (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    folder_id    INTEGER REFERENCES folders(id) ON DELETE RESTRICT,
    name         TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size         INTEGER NOT NULL,
    sha256       TEXT NOT NULL,
    uploaded_by  TEXT NOT NULL DEFAULT '',
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_files_folder ON files(folder_id);
CREATE INDEX idx_files_sha256 ON files(sha256);

-- Suite-wide search (plan search.md, tiny_core::search): names only.
CREATE VIRTUAL TABLE search_index USING fts5(
    kind UNINDEXED,
    record_id UNINDEXED,
    source_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER files_search_insert AFTER INSERT ON files BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('file', NEW.id, NEW.id, NEW.name, '');
END;

CREATE TRIGGER files_search_update AFTER UPDATE OF name ON files BEGIN
    DELETE FROM search_index WHERE kind = 'file' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('file', NEW.id, NEW.id, NEW.name, '');
END;

CREATE TRIGGER files_search_delete AFTER DELETE ON files BEGIN
    DELETE FROM search_index WHERE kind = 'file' AND source_id = OLD.id;
END;

CREATE TRIGGER folders_search_insert AFTER INSERT ON folders BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('folder', NEW.id, NEW.id, NEW.name, '');
END;

CREATE TRIGGER folders_search_update AFTER UPDATE OF name ON folders BEGIN
    DELETE FROM search_index WHERE kind = 'folder' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('folder', NEW.id, NEW.id, NEW.name, '');
END;

CREATE TRIGGER folders_search_delete AFTER DELETE ON folders BEGIN
    DELETE FROM search_index WHERE kind = 'folder' AND source_id = OLD.id;
END;
