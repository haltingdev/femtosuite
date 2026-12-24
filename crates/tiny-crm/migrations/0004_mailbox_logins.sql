-- Tickets from email, step 3: IMAP/SMTP logins (password or OAuth2) and
-- sync state per mailbox. Columns ending in _enc hold secrets sealed
-- with TINY_CRM_SECRET_KEY (ChaCha20-Poly1305); they are never returned
-- by the UI or the API.

ALTER TABLE mailboxes ADD COLUMN auth_kind TEXT NOT NULL DEFAULT 'password'
    CHECK (auth_kind IN ('password', 'oauth_google', 'oauth_microsoft'));

ALTER TABLE mailboxes ADD COLUMN imap_host TEXT NOT NULL DEFAULT '';
ALTER TABLE mailboxes ADD COLUMN imap_port INTEGER NOT NULL DEFAULT 993;
ALTER TABLE mailboxes ADD COLUMN imap_tls TEXT NOT NULL DEFAULT 'tls'
    CHECK (imap_tls IN ('tls', 'starttls', 'none'));
ALTER TABLE mailboxes ADD COLUMN imap_user TEXT NOT NULL DEFAULT '';
ALTER TABLE mailboxes ADD COLUMN imap_password_enc TEXT NOT NULL DEFAULT '';
ALTER TABLE mailboxes ADD COLUMN imap_folder TEXT NOT NULL DEFAULT 'INBOX';
-- track: leave mail untouched (shared mailbox); move: to move_folder
-- (dedicated mailbox); flag: mark \Seen.
ALTER TABLE mailboxes ADD COLUMN after_import TEXT NOT NULL DEFAULT 'track'
    CHECK (after_import IN ('track', 'move', 'flag'));
ALTER TABLE mailboxes ADD COLUMN move_folder TEXT NOT NULL DEFAULT 'Tickets/Imported';

-- Empty SMTP user/password = the IMAP login (most providers use one).
ALTER TABLE mailboxes ADD COLUMN smtp_host TEXT NOT NULL DEFAULT '';
ALTER TABLE mailboxes ADD COLUMN smtp_port INTEGER NOT NULL DEFAULT 587;
ALTER TABLE mailboxes ADD COLUMN smtp_tls TEXT NOT NULL DEFAULT 'starttls'
    CHECK (smtp_tls IN ('tls', 'starttls', 'none'));
ALTER TABLE mailboxes ADD COLUMN smtp_user TEXT NOT NULL DEFAULT '';
ALTER TABLE mailboxes ADD COLUMN smtp_password_enc TEXT NOT NULL DEFAULT '';

-- OAuth2 with the org's own app (client id/secret per mailbox).
ALTER TABLE mailboxes ADD COLUMN oauth_client_id TEXT NOT NULL DEFAULT '';
ALTER TABLE mailboxes ADD COLUMN oauth_client_secret_enc TEXT NOT NULL DEFAULT '';
-- Microsoft directory (tenant) id; empty = "organizations".
ALTER TABLE mailboxes ADD COLUMN oauth_tenant TEXT NOT NULL DEFAULT '';
ALTER TABLE mailboxes ADD COLUMN oauth_refresh_token_enc TEXT NOT NULL DEFAULT '';
-- The account that signed in (shown on the page).
ALTER TABLE mailboxes ADD COLUMN oauth_account TEXT NOT NULL DEFAULT '';

-- Sync state.
ALTER TABLE mailboxes ADD COLUMN uidvalidity INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mailboxes ADD COLUMN last_uid INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mailboxes ADD COLUMN last_polled_at TEXT;
ALTER TABLE mailboxes ADD COLUMN last_error TEXT NOT NULL DEFAULT '';
-- The login was refused (wrong password, revoked consent): polling and
-- sending stop until an admin saves new credentials or reconnects.
ALTER TABLE mailboxes ADD COLUMN needs_reconnect INTEGER NOT NULL DEFAULT 0;
