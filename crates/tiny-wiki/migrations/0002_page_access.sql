-- Page access (plan permissions.md step 3, ADR 37): a page with rows
-- here is visible only to members of those groups (and admins), and so
-- is everything below it. Restrictions add up along the path: a
-- subpage can narrow access, never widen it. Group ids belong to
-- tiny-auth; there is no foreign key across apps. Share links are not
-- affected: whoever has one sees that page (explicit, revocable).
CREATE TABLE page_groups (
    page_id  INTEGER NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    group_id INTEGER NOT NULL,
    PRIMARY KEY (page_id, group_id)
);
