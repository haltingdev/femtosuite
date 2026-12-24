-- Undoing a match (plan bank-matching.md): a payment the match recorded
-- is deleted, one that was entered by hand before is only unlinked.
-- Older matches don't know, so theirs stay.
ALTER TABLE bank_matches ADD COLUMN recorded INTEGER NOT NULL DEFAULT 0;
