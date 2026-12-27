---
title: Folder sync for tiny-files (DriveCraft as the client)
status: done
created: 2026-12-26
started: 2026-12-26
done: 2026-12-27
adrs: [80, 81, 83, 84]
notes: >-
  Decided with the user on 2026-12-26: no sync engine of our own, and
  DriveCraft is the reference client, which we link to for download (S1,
  S2). S5 is settled in ADR 80, and folders in the trash (S6) in ADR 81;
  S4 in ADR 83 and the rest in ADR 84. All steps are done: DriveCraft
  0.34.1 was tried on macOS on 2026-12-27 and works (see "What the trial
  showed" and "Checked after step 4"). Windows and Linux have not been
  tried, and the page says so. The protocol below was read from its
  source and from rclone 1.76.0.
---

# Plan: folder sync for tiny-files

## Goal

A person has a folder on their computer that holds their tiny-files
documents and stays in sync both ways, as with Dropbox or OneDrive. They
can work offline and choose which folders to sync.

Not planned: a sync engine or desktop app of our own, editing one
document together, sync of record attachments (they are in no folder),
and phones.

## The client

[DriveCraft](https://github.com/fballiano/drivecraft) is a free desktop
app for macOS, Windows and Linux (Rust, MIT or Apache-2.0). It bundles
rclone and uses `rclone bisync` for the sync. As of 2026-12-26:

- It has selective sync, placeholders for files that stay online, and
  conflict copies. It syncs every 10 minutes by default, or on "Sync now".
- It has **no generic WebDAV account**. It does have "Nextcloud", with a
  sign-in in the browser. So tiny-files has to answer the few Nextcloud
  calls that DriveCraft and rclone make.
- It is young: first published in November 2026, almost all commits by
  one person, several releases a day. The Windows app is not signed yet.

## Options

| Option | For | Against |
|---|---|---|
| **A. The Nextcloud calls DriveCraft needs** | A finished app; sign-in through our own login page; small, known set of calls | We follow an interface we don't control |
| B. Plain WebDAV | Standard | DriveCraft can't use it; other clients are paid, or command-line |
| C. An S3 endpoint (`s3s`) | DriveCraft supports S3 | No rename: a renamed file loses its versions and attachments. The server must be able to read the secret keys |
| D. SFTP (`russh-sftp`) | DriveCraft supports SFTP | A port of its own; DriveCraft also expects `authorized_keys` and hashes through a shell |
| E. Syncthing, iroh | Mature sync, or content by hash | Syncthing needs real files on disk; with iroh we would write the sync and the apps |

**Proposal: A.**

## Decisions (settled; S8 may change later)

| # | Decision | Why |
|---|---|---|
| S1 | **DriveCraft is the reference client** (decided 2026-12-26). We build and test for it. The official Nextcloud apps are not promised. | They need more: ETags that change up the whole tree, stable ids, capabilities. Can be added later. |
| S2 | **We link to its download, and don't ship it** (decided 2026-12-26). The link goes to the project's releases page. | Updates and signatures stay with the project. |
| S3 | **Our own handlers for the whole file protocol.** The proposal was `dav-server` for `GET`, `PUT`, `MKCOL`, `MOVE`, `COPY` and `DELETE`. | Listings, times and parts had to be ours, since `dav-server` answers a folder it can't read with an empty list (against S7) and refuses the time property rclone sets. S9 to S12 also need the change and its reason in one transaction. The rest was smaller than an adapter (ADR 84). |
| S4 | **Device passwords live in tiny-auth**, named per device, stored as a hash, revocable, and good for one purpose only (here: files). Shared with tiny-calendar (K10 in [calendar.md](calendar.md)). | One mechanism, whichever plan comes first. A password for the whole suite would undo ADR 17 and 59. |
| S5 | **Names are unique in a folder**, across files and folders, ignoring upper and lower case and Unicode form. | A path must mean one thing. macOS and Windows can't hold `a.txt` next to `A.txt`. |
| S6 | **Overwriting adds a version; deleting goes to the trash**, folders included. | A sync that goes wrong must be reversible. |
| S7 | **An error is never an empty list.** If a folder can't be read completely, the request fails. | The client takes a missing file for a deleted one and removes the local copy. Seen in the trial. |
| S8 | **Members only at first**, no guests. | Guests have narrower rules and no uploads by default. |
| S9 | **A delete right after an upload of the same content is a rename:** the old file takes the new name and place and keeps its id, versions and attachments. Only for the same device, within a short time, and if the new file has no versions or attachments of its own. | DriveCraft sends a renamed or moved file as upload and delete. Without this, it would lose its history and its records. |
| S10 | **A delete after a failed upload to the same path is ignored.** | rclone cleans up that way. With a full quota, editing a document would put the original in the trash. |
| S11 | **A name that differs only in upper and lower case renames** the file, if the content is the same, or the folder. The delete of the old spelling then succeeds without doing anything. Other content is refused (409), as in S5. | A new letter case also arrives as upload and delete. |
| S12 | **An upload with unchanged content makes no version**, it only sets the time. | Otherwise renaming a folder adds a version to every file in it. |

## What the client calls

Host: the public address of tiny-files. DriveCraft accepts `https` only,
and plain `http` for `localhost` and `127.0.0.1`.

**Sign-in** (Nextcloud's "Login Flow v2"):

| Call | Answer |
|---|---|
| `POST /index.php/login/v2` | `login` (page for the browser), `poll.endpoint`, `poll.token` |
| `POST <poll.endpoint>` with `token` | 404 while waiting; then once `server`, `loginName`, `appPassword` |
| `GET /ocs/v2.php/cloud/user?format=json` (Basic) | `ocs.data.id`, used in the paths below |

**Files**, under `/remote.php/dav/files/<id>/`, with Basic auth:

| Call | Notes |
|---|---|
| `PROPFIND` | `getlastmodified`, `getcontentlength`, `resourcetype`, `oc:checksums` (`SHA1:…`), `oc:permissions`; quota for the storage display |
| `GET`, `MKCOL`, `MOVE`, `COPY`, `DELETE` | as in WebDAV |
| `PUT` | with `X-OC-Mtime` and `OC-Checksum: SHA1:…`; we check the checksum |
| `PROPPATCH` | sets the modification time |
| `PATCH` with `X-Recalculate-Hash: sha1` | rclone sends it after setting a time; the answer carries `OC-Checksum` |

**Files over 10 MiB**, under `/remote.php/dav/uploads/<id>/`: `DELETE`
and `MKCOL` of an upload folder, one `PUT` per 10 MiB part named by its
byte range, then `MOVE …/.file` to the destination, with the time and the
checksum in the headers.

## What the trial showed

2026-12-27, macOS, against a throwaway server in memory with Tiny's rules
(unique names, versions, trash). DriveCraft 0.34.1 and its rclone 1.76.0,
built from source.

- **DriveCraft's own tests for Nextcloud:** 9 of 10 scenarios pass. The
  tenth needs `a.txt` and `A.txt` in one folder, which S5 forbids. With
  case-sensitive names, all 10 pass.
- **Cases of our own**, run with DriveCraft's engine, all pass with S9 to
  S12: renaming files and folders, saving the way Office does (a new file
  takes the place of the old one; this gives one version), 25 MiB in
  parts, a failed upload, an unreadable folder, access that ends, and a
  removed device that signs in again with its offline changes.
- **The desktop app** downloads, uploads and adds versions.
- **With `dav-server`'s own listing**, one unreadable folder made
  DriveCraft delete the local copies in it and report success. With an
  error (500) it stops, changes nothing and recovers by itself.
- **Local deletes are not always recoverable:** files deleted online go to
  the computer's trash only from folders "on demand". In folders that are
  always synced, the local copy is just gone.
- **When access ends** while someone has unsent changes in that folder,
  the local file stays and every sync reports an error ("409 Conflict")
  until they move it away. Other files still sync.
- **Error messages are thin:** after a device is removed, the sync only
  said "bisync aborted". Our help page has to explain this.
- DriveCraft leaves out `.DS_Store`, `._*`, `Thumbs.db`, `desktop.ini` and
  Office lock files itself.
- **A deleted folder arrives file by file**, then the empty folder. The
  trash then has many entries instead of one, and restoring needs the
  folder first. Step 4 has to group them.

Not tried: Windows, the released app package, a real Office program, and
clicking through "Add account" (the sign-in ran through DriveCraft's code,
with the approval sent by the test).

## Checked after step 4

2026-12-27, macOS, the same DriveCraft and rclone, against the real
tiny-auth and tiny-files with a device that was allowed in the browser:

- DriveCraft's own tests: 9 of 10 pass, and the tenth is the one that
  needs `a.txt` next to `A.txt` (S5).
- Our own cases give the same results as in the trial. The edit made
  offline arrives after a removed device has signed in again.
- `scripts/ci.sh sync` runs rclone against tiny-files with two computers.

Not tried: everything listed above as not tried in the trial.

## Access and safety

- The sync paths take a device password and nothing else. The session
  cookie is ignored there, so no other page can act through it. A device
  password opens nothing outside these paths.
- **The approval page** names the device and says what it will be able to
  do. It needs a click by the signed-in person. Someone could start a
  sign-in and send the link to a colleague, so the page also says to
  approve only what you just started yourself, and a request expires
  after 20 minutes.
- The poll token is stored as a hash and gives the password out once.
  Wrong passwords and new sign-in requests are limited per client.
- Folder access (ADR 37) is checked in every call. A folder the person
  can't see is not listed. Creating one of the same name fails, which
  reveals that the name is taken; we accept that.
- **When access ends**, the folder disappears from the list, and
  DriveCraft removes the local copy (from folders "on demand" into the
  computer's trash). We can't take
  back what someone has copied. Removing a person ends their devices.
- Every change is written to the audit log with the person and the device.
- Quota and file size limits apply to parts as well. Unfinished uploads
  are removed after a day.

## Steps

0. **Try it** (done on macOS, 2026-12-27; results above). Windows was
   meant to come before step 5; on 2026-12-27 the user decided not to
   wait, and the page says that it has not been tested there.
1. **tiny-files gets ready** (done): unique names, rename, moving
   folders (ADR 80); folders in the trash, modification time, SHA-1
   (ADR 81).
2. **Device passwords** in tiny-auth, with a list of devices in the
   person's settings and a button to remove each (done, ADR 83).
3. **Reading:** sign-in and `PROPFIND`/`GET`, enough to list and download
   (done, ADR 84).
4. **Writing:** the remaining calls and large files (done, ADR 84).
5. **The page "Sync with your computer"** in tiny-files (done, `/sync`): the download
   link, the server address to copy, and the steps, in German and
   English. It explains that DriveCraft is an independent open source
   app, that one picks "Nextcloud" there although this is not a Nextcloud
   server, and that Windows may warn at the first start.

After each step: UI review where there is one, translations, an ADR for
what was settled.

## Tests

- In CI (`scripts/ci.sh sync`): the pinned rclone (the version DriveCraft bundles) runs
  `bisync` with the `nextcloud` vendor against tiny-files, with changes
  on both sides, renames, deletes, a conflict and a large file.
- A failing database or store in the middle of a listing gives an error,
  never a short list (S7).
- Renames keep id, versions and attachments (S9, S11), and a failed or
  broken upload never costs the original (S10).
- By hand before a release: DriveCraft itself on macOS and Windows. We
  note the version we tested.

## Risks

- **DriveCraft depends on one person.** What we build also works with
  rclone alone, and is most of the way to the official Nextcloud apps.
- **DriveCraft or rclone may start to use more of Nextcloud.** The CI
  test notices rclone's part; DriveCraft's sign-in is checked by hand.
- **People see the name "Nextcloud"** while adding the account. A
  provider entry of our own could be proposed to the project later.
- **Many versions.** A document saved all day adds up to one version per
  sync, and all count against the quota. Thinning out old versions may
  become necessary.

## Open questions

1. **Do guests get sync later (S8)?** Proposal: when someone asks.
2. ~~Which comes first, this or the calendar's step 4?~~ This one: the
   device passwords are there (ADR 83).
