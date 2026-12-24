-- Sign-in link requests per client address (ADR 59).
--
-- The limit per email address counts `magic_tokens` rows and only
-- exists for accounts; this one counts every request an address
-- makes, whether or not the email it asks for has an account. One row
-- per address and window: rows of ended windows are deleted with the
-- next request, and the number of rows is capped in code
-- (service::MAX_THROTTLED_CLIENTS), so the table cannot grow without
-- bound whatever addresses are sent.

CREATE TABLE link_request_clients (
    client       TEXT PRIMARY KEY,
    window_start TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    requests     INTEGER NOT NULL DEFAULT 1
);

CREATE INDEX idx_link_request_clients_window ON link_request_clients(window_start);
