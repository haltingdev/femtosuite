-- Apps an admin switched off (ADR 97). No row = the org uses it, so an
-- app that a later release brings along is there at once. The known ids
-- are in tiny_core::features.
CREATE TABLE switched_off (
    id     TEXT PRIMARY KEY,
    off_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    off_by TEXT NOT NULL
);
