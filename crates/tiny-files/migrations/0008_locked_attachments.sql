-- Locked files (ADR 86). A record's app can lock a file it relies on as
-- evidence (a checked receipt in tiny-books). The lock is on the link
-- between the two, so it says which record needs the file; while a file
-- has one, its content, its place and that link stay as they are.
ALTER TABLE attachments ADD COLUMN locked_at TEXT;
ALTER TABLE attachments ADD COLUMN locked_by TEXT NOT NULL DEFAULT '';

CREATE INDEX idx_attachments_locked ON attachments(file_id) WHERE locked_at IS NOT NULL;

-- The app refuses these with a proper answer. The triggers make it hold
-- on every path, also one written later, and for the previous release,
-- which runs next to this one during an update and knows no locks.
CREATE TRIGGER files_locked_update
BEFORE UPDATE OF folder_id, attachment_only, content_type, size, sha256, version, deleted_at ON files
WHEN EXISTS (SELECT 1 FROM attachments WHERE file_id = OLD.id AND locked_at IS NOT NULL)
 -- Folder sync writes the folder with every new name, also the same one.
 AND (OLD.folder_id IS NOT NEW.folder_id OR OLD.attachment_only IS NOT NEW.attachment_only
      OR OLD.content_type IS NOT NEW.content_type OR OLD.size IS NOT NEW.size OR OLD.sha256 IS NOT NEW.sha256
      OR OLD.version IS NOT NEW.version OR OLD.deleted_at IS NOT NEW.deleted_at)
BEGIN SELECT RAISE(ABORT, 'the file is locked'); END;

CREATE TRIGGER files_locked_delete BEFORE DELETE ON files
WHEN EXISTS (SELECT 1 FROM attachments WHERE file_id = OLD.id AND locked_at IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'the file is locked'); END;

CREATE TRIGGER file_versions_locked_insert BEFORE INSERT ON file_versions
WHEN EXISTS (SELECT 1 FROM attachments WHERE file_id = NEW.file_id AND locked_at IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'the file is locked'); END;

CREATE TRIGGER file_versions_locked_update BEFORE UPDATE OF file_id, number, content_type, size, sha256 ON file_versions
WHEN EXISTS (SELECT 1 FROM attachments WHERE file_id = OLD.file_id AND locked_at IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'the file is locked'); END;

CREATE TRIGGER file_versions_locked_delete BEFORE DELETE ON file_versions
WHEN EXISTS (SELECT 1 FROM attachments WHERE file_id = OLD.file_id AND locked_at IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'the file is locked'); END;

CREATE TRIGGER attachments_locked_update BEFORE UPDATE ON attachments
WHEN OLD.locked_at IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'the file is locked'); END;

CREATE TRIGGER attachments_locked_delete BEFORE DELETE ON attachments
WHEN OLD.locked_at IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'the file is locked'); END;
