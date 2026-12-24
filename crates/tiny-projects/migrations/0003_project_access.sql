-- Project access (plan permissions.md step 4, ADR 37): a project with
-- rows here is seen, with its tasks, only by members of these groups
-- (and admins). Groups live in tiny-auth; group_id is a loose reference.
CREATE TABLE project_groups (
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    group_id   INTEGER NOT NULL,
    PRIMARY KEY (project_id, group_id)
);
