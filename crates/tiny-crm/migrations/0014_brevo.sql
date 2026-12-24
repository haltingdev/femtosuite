-- The connection to Brevo (plan integrations.md, step 3). One row at
-- most; it stays, emptied, after disconnecting, so `revision` only grows.
CREATE TABLE brevo_connection (
    id            INTEGER PRIMARY KEY CHECK (id = 1),
    -- Sealed with TINY_CRM_SECRET_KEY, slot `brevo:api_key`. Empty = not
    -- connected.
    api_key_enc   TEXT NOT NULL DEFAULT '',
    -- The account the key belongs to, as Brevo named it. `account_id`
    -- tells whether a new key is for the same account.
    account_id    TEXT NOT NULL DEFAULT '',
    account_name  TEXT NOT NULL DEFAULT '',
    account_email TEXT NOT NULL DEFAULT '',
    list_id       INTEGER,
    list_name     TEXT NOT NULL DEFAULT '',
    -- Grows whenever the account, the list or the fields change. A form
    -- names the revision it was made for and is refused for any other.
    revision      INTEGER NOT NULL DEFAULT 0,
    -- When a person confirmed the preview of this revision. NULL = not
    -- confirmed: nothing may be sent.
    confirmed_at  TEXT,
    confirmed_by  TEXT NOT NULL DEFAULT ''
);

-- Which contact fields go into which Brevo attribute. The email address
-- always goes; a field without a row never does.
CREATE TABLE brevo_fields (
    field     TEXT PRIMARY KEY
              CHECK (field IN ('name', 'first_name', 'last_name', 'company', 'phone')),
    attribute TEXT NOT NULL UNIQUE
);
