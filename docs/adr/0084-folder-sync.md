# 84. tiny-files: folder sync through Nextcloud's interface

- Status: accepted
- Date: 2026-12-27
- Plan: [files-sync.md](../plans/files-sync.md), steps 0, 3 and 4 (S1 to S12)
- Uses: [ADR 37](0037-groups-capabilities-guests.md), [ADR 80](0080-unique-names-in-tiny-files.md), [ADR 81](0081-folder-trash-times-sha1.md), [ADR 83](0083-device-passwords.md)

## Context

People want their documents in a folder on their computer. We don't want
to write a sync engine or a desktop app. DriveCraft is a free one that
uses rclone and can talk to a Nextcloud server. A trial (in the plan)
showed that it works with the few calls it makes, and where a careless
server loses files.

## Decision

**What we speak.** The part of Nextcloud's interface that rclone's
`webdav` with the vendor `nextcloud` uses, in `crates/tiny-files/src/sync`:
sign-in (Login Flow v2), files as WebDAV, large files in parts. DriveCraft
0.34.1 with rclone 1.76.0 is what we test with. The official Nextcloud
apps are not promised.

**Our own handlers, no `dav-server`.** The plan wanted it for part of the
calls. By then listings, times, checksums and parts were ours anyway, and
the rules below need to know why a call comes, in one transaction with
the change. What was left for it was less than the adapter around it.

**An error is never a shorter list.** A listing is read in one
transaction and sent when it is complete. Anything unreadable makes the
whole request fail. A client deletes the local copy of what is missing.

**A device password and nothing else** opens these paths (ADR 83). The
session cookie means nothing there, so no other website can use it.
Folder access is checked in every call, from finding the path to the
last change in one transaction. What is hidden answers like what is not
there. Only its name is known to be in use, as on the pages.

**Overwriting adds a version, deleting goes to the trash.** Content that
is unchanged makes no version. Size and checksum are compared before
anything changes.

**Renames.** The client sends a renamed file as a new upload and a
delete. Seen from the server, that loses the versions, the attachments
and all links. So:

- **A delete right after an upload of the same content is a rename.** The
  old file goes to the new place and keeps its number; the new one
  disappears. This needs the same device, within an hour, and a new file
  with one version and no attachments. Of several that fit, the one with
  the best matching name and folder counts.
- **A folder follows its files.** When the old folder is deleted last,
  empty, and its content went to a folder that this device just made, the
  old folder takes that one's place, with its number, its groups and its
  part of the trash. So a restricted folder stays restricted. A
  restriction set on the new folder in the meantime counts more, and then
  the old one goes to the trash.
- **Upper and lower case only:** the upload of the same content, or
  making the folder, renames. The delete of the old spelling that follows
  does nothing. Other content is refused (409).

**A delete after a failed upload does nothing.** rclone clears the place
of an upload that failed. That would trash the document one was editing,
for instance when the storage is full. An upload is noted before its
first byte is read, and the note goes when it succeeds; a delete within
a minute of a failure uses it up.

**A folder deleted file by file is one entry in the trash.** When the
empty folder is deleted, what the same device deleted from it within the
last hour joins it.

**Large files** wait in parts on the staging disk
(`TINY_FILES_TMP_DIR`), below the size limit and the quota, and are put
together when all are there. What nobody finished goes after a day.

**CI runs the real rclone** (`scripts/ci.sh sync`), at the version
DriveCraft bundles, with two computers, renames, conflicts and errors.

## Consequences

- **While a restricted folder is renamed on a computer, its files are in
  a new folder for a moment**, which has only the restrictions of the
  folders above it. This lasts from the first upload to the delete of the
  old folder, usually seconds. If the sync stops in between, it lasts
  until the next one. Renaming on the page has no such gap.
- An upload meant as a copy, whose original the same device deletes
  within the hour, is taken for a rename. That is what it amounts to.
- Someone whose access ends while they have unsent changes in that folder
  gets "409 Conflict" at every sync until they move the file away.
- Two people with files that differ only in upper and lower case can't
  both sync them; the second is told that the name is in use.
- Each save that is synced adds a version, and versions count against the
  quota.
- Files can be read in ranges on these paths; the pages
  still can't (see [document-viewer.md](../plans/document-viewer.md)).
- **The page "Sync with your computer"** (`/sync`, linked below the file
  list and in the search bar) links to DriveCraft's latest release and
  names its buttons. When DriveCraft renames them, the page is wrong
  until we follow. Members see it, and only where tiny-auth is on.
- DriveCraft has been tried on macOS only. The page says so, by the
  user's decision of 2026-12-27 not to wait for Windows; the sentence
  goes when Windows and Linux have been tried.
