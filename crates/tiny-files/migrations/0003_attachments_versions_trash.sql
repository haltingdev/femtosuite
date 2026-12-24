-- tiny-files plan steps 2 and 3 (ADR 42): attachments to records in
-- other apps, versions, and the trash.

-- Versions: every upload of a file's content, the first included. The
-- `files` row mirrors its current version (content_type, size, sha256),
-- so listings stay one table. A blob is in use while any version
-- refers to it, also a version of a file in the trash.
CREATE TABLE file_versions (
    file_id      INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    number       INTEGER NOT NULL,
    content_type TEXT NOT NULL,
    size         INTEGER NOT NULL,
    sha256       TEXT NOT NULL,
    uploaded_by  TEXT NOT NULL DEFAULT '',
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (file_id, number)
);

CREATE INDEX idx_file_versions_sha256 ON file_versions(sha256);

INSERT INTO file_versions (file_id, number, content_type, size, sha256, uploaded_by, created_at)
SELECT id, 1, content_type, size, sha256, uploaded_by, created_at FROM files;

ALTER TABLE files ADD COLUMN version INTEGER NOT NULL DEFAULT 1;

-- Uploaded from a record's attachment panel: not listed in the folders.
-- Seen like a top-level file (members, not guests).
ALTER TABLE files ADD COLUMN attachment_only INTEGER NOT NULL DEFAULT 0;

-- The trash: a deleted file keeps its row and blobs until it is
-- restored or removed for good (after TINY_FILES_TRASH_DAYS, 30).
ALTER TABLE files ADD COLUMN deleted_at TEXT;
ALTER TABLE files ADD COLUMN deleted_by TEXT NOT NULL DEFAULT '';

CREATE INDEX idx_files_deleted ON files(deleted_at);

-- A file linked to a record in another app: `app:kind:record_id`, the
-- loose ids of ADR 5 (no foreign key across apps). One file can be on
-- any number of records.
CREATE TABLE attachments (
    app         TEXT NOT NULL,
    kind        TEXT NOT NULL,
    record_id   INTEGER NOT NULL,
    file_id     INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    attached_by TEXT NOT NULL DEFAULT '',
    attached_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (app, kind, record_id, file_id)
);

CREATE INDEX idx_attachments_file ON attachments(file_id);

-- Search: a file in the trash is not found; restored, it is again.
DROP TRIGGER files_search_update;

CREATE TRIGGER files_search_update AFTER UPDATE OF name, deleted_at ON files BEGIN
    DELETE FROM search_index WHERE kind = 'file' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'file', NEW.id, NEW.id, NEW.name, '' WHERE NEW.deleted_at IS NULL;
END;
