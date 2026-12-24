-- The sync with Brevo (plan integrations.md, step 4).

-- Everything Brevo changed before this time is read (UTC). NULL = read
-- from the start.
ALTER TABLE brevo_connection ADD COLUMN read_since TEXT;
-- When every contact was last read, not only the changed ones.
ALTER TABLE brevo_connection ADD COLUMN full_read_at TEXT;
ALTER TABLE brevo_connection ADD COLUMN last_run_at TEXT;
ALTER TABLE brevo_connection ADD COLUMN next_run_at TEXT;
-- Runs that failed in a row.
ALTER TABLE brevo_connection ADD COLUMN failures INTEGER NOT NULL DEFAULT 0;
-- Why the last run failed (a code, and what it is about); '' = it didn't.
ALTER TABLE brevo_connection ADD COLUMN problem TEXT NOT NULL DEFAULT '';
ALTER TABLE brevo_connection ADD COLUMN problem_detail TEXT NOT NULL DEFAULT '';
-- 1 = no more runs until a person has looked at the problem.
ALTER TABLE brevo_connection ADD COLUMN paused INTEGER NOT NULL DEFAULT 0;
-- The run in progress. Only the process that knows the token goes on; a
-- run whose process died ends at `run_until`.
ALTER TABLE brevo_connection ADD COLUMN run_token TEXT;
ALTER TABLE brevo_connection ADD COLUMN run_until TEXT;

-- The addresses the CRM put on a Brevo list. A row is written before the
-- call to Brevo, so that a cut-off call can't leave someone on the list
-- whom nobody would take off again.
CREATE TABLE brevo_contacts (
    -- lower(trim(email))
    email_key          TEXT PRIMARY KEY,
    -- NULL = not known (yet).
    brevo_id           INTEGER,
    list_id            INTEGER NOT NULL,
    -- Hash of what was sent; '' = nothing confirmed yet.
    fingerprint        TEXT NOT NULL DEFAULT '',
    -- Names of the attributes that got a value, comma-separated.
    attributes         TEXT NOT NULL DEFAULT '',
    sent_at            TEXT,
    -- Brevo refused this one: why, for which data, and when to try again.
    error              TEXT NOT NULL DEFAULT '',
    failed_fingerprint TEXT NOT NULL DEFAULT '',
    retry_at           TEXT
);

-- Addresses in the CRM that are unsubscribed or blocked in Brevo and
-- whose block was taken over as an unsubscribe. If a person records a new
-- consent later, the block isn't taken over a second time, but nothing is
-- sent either until it is gone in Brevo.
CREATE TABLE brevo_blocks (
    email_key TEXT PRIMARY KEY,
    seen_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
