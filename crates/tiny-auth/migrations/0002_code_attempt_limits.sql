-- Brute-force limits for 6-digit codes (ADR 22).
--
-- A 6-digit code has only 10^6 values, so guessing must be bounded:
--   - each magic token counts wrong code guesses made against its
--     email; at MAX_ATTEMPTS_PER_TOKEN the code stops working (the link
--     still works),
--   - every wrong guess is recorded per email, and code sign-in for
--     that email is refused while the recent failures exceed a cap.

ALTER TABLE magic_tokens ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;

CREATE TABLE code_failures (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    email      TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_code_failures_email ON code_failures(email, created_at);
CREATE INDEX idx_magic_email_created ON magic_tokens(email, created_at);
CREATE INDEX idx_sessions_expires ON sessions(expires_at);
