# 81. tiny-files: folders in the trash, modification time, SHA-1

- Status: accepted
- Date: 2026-12-26
- Plan: [files-sync.md](../plans/files-sync.md), rest of step 1 (S6)
- Amends: [ADR 36](0036-tiny-files.md), [ADR 45](0045-files-attachments-versions-trash.md)

## Context

Only an empty folder could be deleted, for good, and one with a file in
the trash didn't count as empty. A sync client deletes whole folders, and
a sync that goes wrong must be reversible. It also compares files by
their modification time and by a hash; rclone reads only SHA-1 and MD5
from a Nextcloud server, and we had the upload time and SHA-256.

## Decision

**Folders in the trash**

- **Deleting a folder moves it to the trash with everything in it**, as
  one entry. Restoring it brings back exactly that: what was deleted
  before the folder stays in the trash. Every row that goes along is
  marked with the folder it went with (`trashed_with`), so "live" is
  still just `deleted_at IS NULL`.
- **Members do it**, on folders they see. If the folder holds one that is
  hidden from them, it is refused (409, `folder-holds-hidden`): nobody
  deletes what they can't see. The person learns that something hidden is
  there, but not what. Removing for good needs `files.delete`, with the
  same rule.
- **Back to the same place only.** While the folder above is in the trash
  itself, restoring is refused (409, `restore-folder-first`), for files
  too. Anywhere else, others could see it (ADR 45). A name that is in use
  by now gets a number (ADR 80).
- **Access stays** as it was, in the trash and after. The trash shows a
  folder to those who may see it, and counts only files they may see.
- After `TINY_FILES_TRASH_DAYS` the folder goes for good with all that is
  in it, also what was deleted before it.
- **Nothing live is ever in a folder in the trash**, since it would be
  removed with it. The code checks this, and triggers in the database
  hold it for the previous release too, which runs alongside during an
  update (ADR 70).
- `GET /api/v1/trash` lists files as before; folders have
  `/api/v1/trash/folders`. Audit: `folder.trashed`, `folder.restored`,
  `folder.purged`.

**Modification time**

- An upload may say when the file was last changed: a `modified` field
  (RFC 3339, from 1970 on) before the `file` part it is for. Without it,
  the time of the upload counts. The pages send it when JavaScript is on.
- It belongs to the version, like the content. Renaming and moving don't
  change it. Making an older version current again is a change made now;
  with its old time, a sync client would take it for the older content.
- It is what the uploader says, and nothing relies on it for access or
  the trash. The upload time stays.

**SHA-1**

- Computed while the upload streams, next to the SHA-256, without a
  second pass. It is only there for clients to compare. Contents are still
  named and recognised by the SHA-256, since SHA-1 can be forged.
- Contents from before, and those the previous release still stores
  during an update, get it from the hourly job, one process at a time.
  Until then `sha1` is `null`. A content that can't be read is logged and
  tried again.

## Consequences

- `DELETE /api/v1/folders/{id}` used to fail for a folder with content;
  now it moves it to the trash.
- After the update, the job reads every stored content once.
- A folder with something hidden in it can only be deleted by someone who
  sees all of it, usually an admin.
