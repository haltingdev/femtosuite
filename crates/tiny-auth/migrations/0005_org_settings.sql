-- Org settings (plan settings.md, step 2): one row, written when an
-- admin first saves. Until then reads fall back to the environment
-- (TINY_ORG_NAME, TINY_DEFAULT_LOCALE, TINY_TZ, TINY_DEFAULT_CURRENCY).

CREATE TABLE org_settings (
    id               INTEGER PRIMARY KEY CHECK (id = 1),
    display_name     TEXT NOT NULL DEFAULT '',
    default_locale   TEXT NOT NULL,
    time_zone        TEXT NOT NULL,
    default_currency TEXT NOT NULL,
    updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- The logo apart, so reading the settings never loads the image.
-- PNG or SVG, at most 256 KB (checked in tiny-auth-api).
CREATE TABLE org_logo (
    id           INTEGER PRIMARY KEY CHECK (id = 1),
    content_type TEXT NOT NULL CHECK (content_type IN ('image/png', 'image/svg+xml')),
    data         BLOB NOT NULL,
    -- Content hash: the ETag and the cache-busting `v=` in logo URLs.
    version      TEXT NOT NULL,
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
