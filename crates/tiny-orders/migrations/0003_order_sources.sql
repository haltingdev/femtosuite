-- Order sources (ADR 18): external systems that provide orders,
-- either by being fetched (GET {base_url}/orders) or by pushing to
-- the ingest endpoint (POST /api/v1/sources/{id}/ingest with the
-- source's ingest_token as bearer).
CREATE TABLE order_sources (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL,
    base_url     TEXT NOT NULL DEFAULT '',
    fetch_token  TEXT NOT NULL DEFAULT '',  -- write-only; never returned by the API
    mode         TEXT NOT NULL DEFAULT 'fetch'
                 CHECK (mode IN ('fetch', 'push', 'both')),
    ingest_token TEXT NOT NULL,             -- bearer credential for the push endpoint
    enabled      INTEGER NOT NULL DEFAULT 1,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
