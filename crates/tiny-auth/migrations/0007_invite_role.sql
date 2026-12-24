-- An invitation carries the role it grants (ADR 59). Accepting one
-- used to create a member whatever the inviter meant; a guest
-- (ADR 37) had to be invited as a member and demoted afterwards.
--
-- Invitations are `magic_tokens` rows with purpose 'invite'. Rows
-- from before this migration, and sign-in links, read 'member': the
-- role is only looked at when an invitation creates the account.

ALTER TABLE magic_tokens ADD COLUMN role TEXT NOT NULL DEFAULT 'member';
