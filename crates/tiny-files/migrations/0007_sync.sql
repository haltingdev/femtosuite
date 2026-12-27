-- Folder sync (ADR 84). A sync client says "rename" as an upload and a
-- delete, and "delete this folder" as many deletes. These columns let us
-- see what belongs together; all are NULL for what was done elsewhere.

-- The device (tiny-auth's device_passwords.id) that added it by sync.
ALTER TABLE files ADD COLUMN device_id INTEGER;
ALTER TABLE folders ADD COLUMN device_id INTEGER;
-- The device that put it into the trash.
ALTER TABLE files ADD COLUMN deleted_device INTEGER;
ALTER TABLE folders ADD COLUMN deleted_device INTEGER;
-- The folder it was in before a sync client renamed or moved it.
ALTER TABLE files ADD COLUMN moved_from INTEGER;
ALTER TABLE folders ADD COLUMN moved_from INTEGER;

-- Uploads that began and did not end well: the client deletes the path
-- afterwards, and that must not cost the file that is still there. The
-- row goes away when the upload succeeds.
CREATE TABLE sync_uploads (
    device_id  INTEGER NOT NULL,
    path       TEXT NOT NULL,
    started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    -- NULL: still running, or the server stopped during it.
    failed_at  TEXT,
    PRIMARY KEY (device_id, path)
);
