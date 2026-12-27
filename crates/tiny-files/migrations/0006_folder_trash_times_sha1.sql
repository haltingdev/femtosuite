-- Folders in the trash, modification time, SHA-1 (ADR 81).

-- A folder goes to the trash with everything in it: each folder and file
-- that was live gets the same `deleted_at`, and `trashed_with` names the
-- folder that was deleted (its own id on that folder itself). So "live"
-- stays `deleted_at IS NULL` for every row, and restoring that folder
-- brings back what went with it, not what was in the trash before.
ALTER TABLE folders ADD COLUMN deleted_at TEXT;
ALTER TABLE folders ADD COLUMN deleted_by TEXT NOT NULL DEFAULT '';
ALTER TABLE folders ADD COLUMN trashed_with INTEGER;
ALTER TABLE files ADD COLUMN trashed_with INTEGER;

CREATE INDEX idx_folders_trashed_with ON folders(trashed_with);
CREATE INDEX idx_files_trashed_with ON files(trashed_with);

-- Search: a folder in the trash is not found; restored, it is again.
DROP TRIGGER folders_search_update;

CREATE TRIGGER folders_search_update AFTER UPDATE OF name, deleted_at ON folders BEGIN
    DELETE FROM search_index WHERE kind = 'folder' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'folder', NEW.id, NEW.id, NEW.name, '' WHERE NEW.deleted_at IS NULL;
END;

-- Nothing live is ever in a folder in the trash: it would be removed for
-- good with it. The app checks this too; the triggers also hold for the
-- previous release, which runs next to this one during an update and
-- doesn't know that folders can be in the trash.
CREATE TRIGGER files_insert_live_folder BEFORE INSERT ON files
WHEN NEW.deleted_at IS NULL AND EXISTS (SELECT 1 FROM folders WHERE id = NEW.folder_id AND deleted_at IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'the folder is in the trash'); END;

CREATE TRIGGER files_update_live_folder BEFORE UPDATE OF folder_id, deleted_at ON files
WHEN NEW.deleted_at IS NULL AND EXISTS (SELECT 1 FROM folders WHERE id = NEW.folder_id AND deleted_at IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'the folder is in the trash'); END;

CREATE TRIGGER folders_insert_live_parent BEFORE INSERT ON folders
WHEN NEW.deleted_at IS NULL AND EXISTS (SELECT 1 FROM folders WHERE id = NEW.parent_id AND deleted_at IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'the folder is in the trash'); END;

CREATE TRIGGER folders_update_live_parent BEFORE UPDATE OF parent_id ON folders
WHEN NEW.deleted_at IS NULL AND EXISTS (SELECT 1 FROM folders WHERE id = NEW.parent_id AND deleted_at IS NOT NULL)
BEGIN SELECT RAISE(ABORT, 'the folder is in the trash'); END;

-- When the content was last changed on the uploader's computer, if the
-- upload said so; NULL: the time of the upload.
ALTER TABLE file_versions ADD COLUMN modified_at TEXT;

-- Hex SHA-1 of the content, which sync clients compare. NULL: not
-- computed yet (contents from before, filled in by a background job).
ALTER TABLE file_versions ADD COLUMN sha1 TEXT;
