# 80. tiny-files: a name is there once per folder

- Status: accepted
- Date: 2026-12-26
- Plan: [files-sync.md](../plans/files-sync.md), part of step 1 (S5)
- Amends: [ADR 36](0036-tiny-files.md), [ADR 45](0045-files-attachments-versions-trash.md)
- Note: 78 and 79 are taken by the calendar's branch.

## Context

A folder could hold two files, or a file and a folder, with the same
name. In the browser that is confusing; for a folder on someone's
computer it is impossible, since there a path means one thing, and macOS
and Windows don't tell `a.txt` from `A.txt`. Renaming didn't exist, and
folders couldn't be moved.

## Decision

- **A name is there once per folder**, across files and folders. Upper
  and lower case and the Unicode form make no difference (macOS writes
  "ü" as two characters). Files in the trash and files uploaded to a
  record only (ADR 45) are in no folder's list, so they take no name.
- **Where nobody is there to ask, the newcomer gets a number:** uploads,
  and files restored from the trash (`offer (2).pdf`). The answer holds
  the name it got, and the page says what happened. Nothing is ever
  replaced; new content for a file is a version.
- **Everything else is refused** with 409 and the code `name-taken`:
  creating and renaming, and moving a file or folder.
- **Rename** files and folders, **move folders** with everything in them:
  members only, on what they see, into what they see. Not into itself or
  a folder below (409, `folder-into-itself`). A folder keeps its own
  restriction; those of the folders above are the new place's, so a move
  can change who sees it, as with files. Both are in the audit log.
- **A hidden folder's name counts too.** Who tries it learns that the
  name is taken, but nothing else. Otherwise the folder would hold the
  name twice for those who see both.
- **Existing duplicates get a number** at the start of the app: folders
  keep their name before files, older ones before newer ones. The audit
  log lists each (`file.renamed`, `folder.renamed`, by `system`).

## How it is enforced

In the code, not by a `UNIQUE` index: every write that puts a name into
a folder compares it inside a transaction that holds the write lock
(`tiny_core::db::begin_write`), so two can't take the same name.

An index would have to span two tables, and SQLite's own `NOCASE` knows
only ASCII letters. It would also break an update without downtime (ADR
70): the previous release still writes duplicates while both run. The
numbering therefore runs again every hour and cleans up after it.

## Consequences

- Clients that upload must read the name from the answer.
- Each such write reads the names of its folder. That is fine for
  thousands of entries.
- MCP offers neither renaming nor moving; it still only reads and
  attaches.
