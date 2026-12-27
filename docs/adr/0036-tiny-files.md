# 36. tiny-files: documents in folders, contents on S3

- Status: accepted
- Date: 2026-12-19
- Plan: [files.md](../plans/files.md)
- Extends: [ADR 5](0005-interop-loose-ids-read-time-resolution.md), [ADR 14](0014-docker-compose-deployment.md), [ADR 17](0017-stack-auth.md), [ADR 27](0027-production-on-a-vps.md), [ADR 35](0035-suite-search.md)
- Amended by: [ADR 37](0037-groups-capabilities-guests.md) (restricted folders, `files.delete`), [ADR 67](0067-file-contents-per-instance.md), [ADR 80](0080-unique-names-in-tiny-files.md) (names are unique in a folder, rename, moving folders), [ADR 81](0081-folder-trash-times-sha1.md) (folders go to the trash with their content)

## Context

Contracts, offers, delivery notes and photos lived in mail attachments
and personal drives. The suite needed one place for them that the other
apps can later point at (attachments on contacts, tasks, orders; plan
files.md step 2). SQLite on the VPS (ADR 27) is the wrong place for
gigabytes of binary data: it bloats the backups and the disk.

## Decision

A sixth app, **tiny-files** (port 3006, icon `folder`, signal teal),
with the usual layout: `tiny-files-api` (contract), `tiny-files-client`,
`tiny-files` (web UI, REST at `/api/v1`, MCP at `/mcp`, own SQLite for
the metadata).

- **Contents on S3 from the start**, through `object_store`: any
  S3-compatible bucket (`TINY_FILES_S3_*`), RustFS in Docker Compose.
  Without a bucket the same code
  writes to a local folder (`TINY_FILES_DIR`); `scripts/dev.sh` and the
  tests use that.
- **Content-addressed blobs**: a file's content is stored once, under
  `sha256/ab/cd/<hash>`. An upload streams to a temp file while it is
  hashed and size-checked (on the data volume, `TINY_FILES_TMP_DIR`,
  not the container's root disk), then goes to the store in 8 MiB parts. The
  same content uploaded twice is two files and one blob. A blob is
  deleted with the last file that uses it.
- **Limits**: a size limit per file (`TINY_FILES_MAX_MB`, default 5000:
  5 GB, so video and other media fit), enforced while streaming, and a quota for the instance
  (`TINY_FILES_QUOTA_GB`, empty for none) over the distinct blobs, so
  a duplicate costs nothing and is always allowed. *Amended by ADR 76*:
  the defaults are 1000 MB and 50 GB (`0` for none), and guests upload
  only with `TINY_FILES_GUEST_UPLOADS=1`.
- **Folders** are a tree in the database (no paths in the store); a
  folder is deleted only when empty. No permissions per folder: every
  member sees every file, like the other apps, until suite-wide
  permissions arrive (backlog). ADR 37 later restricted folders to
  groups.
- **Nothing uploaded runs in the browser.** The type is sniffed from the
  content, not taken from the name or the browser; SVG and HTML are
  served as `text/plain`. Only images and PDFs open inline, everything
  else is a download; every response has `nosniff` and a CSP with
  `sandbox`.
- **Deleting is permanent and for admins** until the trash exists
  (step 3; ADR 45 added it, ADR 37 the `files.delete` capability).
  Every upload and delete is audited (`file.uploaded`,
  `file.deleted`, `folder.created`, `folder.deleted`).
- **Search** covers file and folder names (ADR 35); MCP has
  `list_files`, `search_files` and `get_file_text` (text files up to
  1 MB), no uploads.
- **Backups**: the database like every app; the bucket is mirrored
  with rclone (`deploy/backup.sh`). Blobs never change, so each run only
  copies new ones, and blobs of deleted files stay in the mirror, so an
  older database snapshot can be restored with its contents. A sample
  of blobs is checked against the hash they are named by.

## Considered

- **File contents in SQLite**: gigabytes of binary data would bloat the
  backups and the disk.
- **A local folder in production, S3 later**: production would have to
  migrate. Moving instances between hosts needs S3 too, since Litestream
  only replicates SQLite.
- **MinIO** in Docker Compose: it no longer publishes images.

## Consequences

- One more service and one more external dependency in production: the
  bucket and its keys (`deploy/env.example`).
- A file is only as safe as the bucket and the mirror; the database
  alone restores names, not contents.
- Text inside files (PDF, Office) is not searched yet; names only.
- Attachments from other apps, the trash, versions and previews are
  later steps of the plan.
