-- Integrations (plan integrations.md, step 1): which optional
-- integrations an admin switched on, and each person's meeting link.

-- No row = off. The known ids are in tiny_core::integrations.
CREATE TABLE integrations (
    id         TEXT PRIMARY KEY,
    enabled    INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

-- The person's own Zoom, Teams or Google Meet link. NULL = none.
ALTER TABLE users ADD COLUMN meeting_url TEXT;
