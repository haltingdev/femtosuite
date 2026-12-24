-- tiny-wiki: pages, revisions, links, share links, search index.
--
-- Pages form a tree (parent_id). Each save writes a revision; the
-- page row carries the current text and the id of its revision, so
-- reads never need the revisions table. Deleted pages stay for 30
-- days (deleted_at) and can be restored from the trash.

CREATE TABLE pages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id   INTEGER REFERENCES pages(id) ON DELETE SET NULL,
    title       TEXT NOT NULL,
    slug        TEXT NOT NULL DEFAULT '',
    body        TEXT NOT NULL DEFAULT '',
    -- body without Markdown, for the search index (set on save)
    body_text   TEXT NOT NULL DEFAULT '',
    is_template INTEGER NOT NULL DEFAULT 0,
    revision_id INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_by  TEXT NOT NULL DEFAULT '',
    deleted_at  TEXT,
    deleted_by  TEXT
);

CREATE INDEX idx_pages_parent ON pages(parent_id);
CREATE INDEX idx_pages_title ON pages(title COLLATE NOCASE);

CREATE TABLE revisions (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    page_id    INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    title      TEXT NOT NULL,
    body       TEXT NOT NULL,
    author     TEXT NOT NULL,
    note       TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_revisions_page ON revisions(page_id, id);

-- Links found in a page's current text, rewritten on every save.
-- target: 'crm:contact:12', 'wiki:page:5', or 'wiki:title:<title>'
-- for a link to a page that does not exist yet.
CREATE TABLE links (
    page_id INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    target  TEXT NOT NULL,
    PRIMARY KEY (page_id, target)
);

CREATE INDEX idx_links_target ON links(target);

CREATE TABLE share_links (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    page_id    INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    token      TEXT NOT NULL UNIQUE,
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    expires_on TEXT, -- YYYY-MM-DD, last day the link works
    revoked_at TEXT
);

CREATE INDEX idx_share_links_page ON share_links(page_id);

-- Suite-wide search (plan search.md, tiny_core::search).
CREATE VIRTUAL TABLE search_index USING fts5(
    kind UNINDEXED,
    record_id UNINDEXED,
    source_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER pages_search_insert AFTER INSERT ON pages
WHEN NEW.deleted_at IS NULL BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('page', NEW.id, NEW.id, NEW.title, NEW.body_text);
END;

CREATE TRIGGER pages_search_update AFTER UPDATE OF title, body_text, deleted_at ON pages BEGIN
    DELETE FROM search_index WHERE kind = 'page' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'page', NEW.id, NEW.id, NEW.title, NEW.body_text WHERE NEW.deleted_at IS NULL;
END;

CREATE TRIGGER pages_search_delete AFTER DELETE ON pages BEGIN
    DELETE FROM search_index WHERE kind = 'page' AND source_id = OLD.id;
END;
