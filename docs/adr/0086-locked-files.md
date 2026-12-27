# 86. A record's app can lock a file in tiny-files for good

- Status: accepted
- Date: 2026-12-27
- Plan: [receipts.md](../plans/receipts.md), step 1
- Extends: [ADR 45](0045-files-attachments-versions-trash.md), [ADR 62](0062-attachments-follow-the-record.md)

## Context

A checked receipt is worth as much as its original. In tiny-files,
though, whoever may see an attachment can replace, detach or delete it.
Keeping originals in tiny-books instead would mean a second file store
with its own quota and backup.

## Decision

- **The lock is on the attachment**: this file, for this record. The
  record's app asks for it with the stack secret
  (`POST /api/v1/attachments/lock`) and names the content it means by its
  hash. If the file has changed since, the answer is `file-changed` and
  nothing is locked. Asking twice is fine.
- **While a file has a locked attachment**, it gets no new version and no
  restored one, it can't be moved, trashed or purged, and that attachment
  can't be removed. This holds for admins too. Other records can still
  let go of the file, and it can be renamed.
- **The database enforces it** with triggers on files, versions and
  attachments, so a path added later is covered without knowing about
  locks. The API answers 409 with `file-locked`, and the page hides what
  no longer works and says why.
- **There is no unlocking.** A receipt that is reopened keeps its locked
  original. How long it has to be kept, and removing it afterwards, is
  decided with the tax adviser before we promise anything.

## Consequences

- Locked files count towards the quota and stay until there is a rule for
  removing them.
- Someone with access to the server can still change the database or the
  storage. The lock guards against mistakes and against people using the
  app, not against its operator.
- A folder that holds a locked file can't be trashed. Folder sync
  ([ADR 84](0084-folder-sync.md)) answers 409 to the same things the
  pages refuse; a renamed file stays the same file.
