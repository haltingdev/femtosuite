# 67. tiny-files: a storage prefix per instance, and no start without a place for contents

- Status: accepted
- Date: 2026-12-24
- Amends: [ADR 36](0036-tiny-files.md), [ADR 21](0021-explicit-dev-mode.md)

## Context

The review of 2026-12-21 found two ways to lose file contents:

- **A missing bucket was not noticed.** Without `TINY_FILES_S3_BUCKET`
  tiny-files stored contents in a local folder. On a server that is a
  disk nobody backs up, and on a platform that only keeps the databases
  and the bucket the files are gone after the next move.
- **Two instances on one bucket shared their keys.** Contents are named
  by their SHA-256 alone. When the last version with a content is
  purged, the blob goes, and with it the content of every other
  instance that had stored the same file.

## Decision

- **No bucket, no start.** tiny-files starts with a bucket
  (`TINY_FILES_S3_BUCKET`), with a folder named on purpose
  (`TINY_FILES_DIR`), or in dev mode (`TINY_DEV=1`, folder
  `tiny-files-data`). Otherwise it refuses, and says which variables
  would do. An empty value counts as unset.
- **Every instance has a prefix**, kept in its database (table
  `blob_store`, migration 0004) and not in the environment: it can't be
  forgotten or changed by a deployment, and it moves with the database.
  New instances get `i/<random>`; keys are
  `i/<random>/sha256/ab/cd/<sha256>`.
- **An instance that already has files keeps its keys** (empty prefix).
  Nothing is copied or renamed.
- **Reading falls back to the key without a prefix**, because the old
  version may still store an upload there while an update runs. Such a
  key is never written or deleted by an instance with a prefix: in a
  shared bucket it may be somebody else's.

## Consequences

- An installation that relied on the silent local folder must name it in
  `TINY_FILES_DIR` before it updates.
- Two instances that **both** had files before this release and already
  share a bucket still collide. Give one of them its own bucket (copy
  the contents over). An instance without a prefix next to any number
  with one is fine.
- A copy of a database (a restore next to the original, a staging clone)
  has the original's prefix. Give it another bucket or folder, otherwise
  a purge in one removes contents of the other.
- Going back to the release before this one: an instance that started
  empty with this release has its contents under the prefix, which the
  old version doesn't know. Those files can't be opened until the newer
  version runs again; nothing is lost. Instances from before are not
  affected.
- `deploy/backup.sh` copies the whole bucket as before; its check of
  the hashes finds the blobs below any prefix.
