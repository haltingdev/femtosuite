-- Private folders (plan permissions.md step 2, ADR 37): a folder with
-- rows here is visible only to members of those groups (and admins).
-- Restrictions add up along the path: a subfolder can narrow access,
-- never widen it. Group ids belong to tiny-auth; there is no foreign
-- key across apps.
CREATE TABLE folder_groups (
    folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    group_id  INTEGER NOT NULL,
    PRIMARY KEY (folder_id, group_id)
);
