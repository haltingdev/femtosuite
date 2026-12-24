-- Who asked for a sign-in link (ADR 68): the client address, as counted
-- by `link_request_clients`. The limit per email counts each client by
-- itself, so somebody else asking for a person's links can't use up
-- that person's requests, and a request retires only the links the same
-- client asked for. Empty: an invitation, the first admin's link, or a
-- row from before this migration.

ALTER TABLE magic_tokens ADD COLUMN client TEXT NOT NULL DEFAULT '';
