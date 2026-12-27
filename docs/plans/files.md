---
title: tiny-files — documents and files, attachable to any record
status: in-progress
created: 2026-12-19
started: 2026-12-19
done:
adrs: [36, 45, 62]
notes: steps 1–3 done (ADR 36, 45, 62); steps 4 (email attachments) and 5 (locked invoice files) open
---

# Plan: tiny-files

## Goal

One place for the team's documents (contracts, offers, scans,
templates). Any record in the suite can have files attached: a contact,
a deal, a ticket, a task, an invoice, a wiki page. Other apps don't
store files themselves; they ask tiny-files.

## The app

| | |
|---|---|
| Crates | `tiny-files`, `tiny-files-api`, `tiny-files-client` (ADR 1) |
| Port / icon | 3006, Feather `folder` |
| Database | `files.db` (metadata); the content lives in a blob store |

### Data

- **File:** name, type (sniffed, not trusted from the upload), size,
  SHA-256, uploader, time, folder.
- **Versions:** uploading again under the same file adds a version, and
  older versions stay downloadable.
- **Folders:** a simple tree for the document area.
- **Attachments:** a file can be linked to any number of records. A
  link is `(app, kind, id)`, e.g. `crm:deal:4`, using the same loose ids
  as ADR 5. A file attached to a record doesn't have to sit in a
  folder.
- **Deleting:** a deleted file goes to a trash for 30 days, then its
  blob is removed once no version refers to it any more.

### Blob storage

The content is stored by its hash: `sha256/ab/cd/…`. Identical
uploads share one blob. There are two backends behind one trait:

| Backend | Where | Notes |
|---|---|---|
| S3-compatible | any S3-compatible object storage in production; RustFS in docker compose | production from the start (decided 2026-12-19); also what moving instances between hosts needs, since Litestream only replicates SQLite |
| Local folder | `TINY_FILES_DIR` | tests and `scripts/dev.sh` without S3; same code path (`object_store`) |

**Backups:**
- `deploy/backup.sh` has to cover `/data/files` as well, not only the
  databases;
- the restore check has to verify a sample of hashes.

### Upload and download

- **Upload:** a multipart form, with drag-and-drop as an enhancement
  (no JS build, ADR 2). The upload streams to disk while it is hashed.
  The size limit is `TINY_FILES_MAX_MB`, default 5000 (5 GB, media included).
- **Download:**
  - only for signed-in users, through the app itself (no public bucket
    URLs);
  - `Content-Disposition: attachment` for anything that isn't an image
    or a PDF;
  - `X-Content-Type-Options: nosniff`;
  - a strict CSP on previews.
- **Previews:**
  - images get a server-made thumbnail;
  - PDFs open in the browser's viewer;
  - everything else shows an icon.
- **Virus scanning:** not in the first version. It could come later
  with ClamAV as a sidecar, flagging files instead of deleting them.

### Interfaces

- **REST:**
  - upload, list, metadata, download, versions, attach, detach;
  - `GET /api/v1/attachments?target=crm:deal:4` for the other apps.
- **Client crate:** other apps embed an "Attachments" panel with
  `tiny-files-client`. Uploads from there go straight to tiny-files
  (HTMX form with the target), so files never pass through the other
  app.
- **MCP:** `list_files` and `get_file_text` (text and PDF text only,
  for agents), plus `attach_file`. No upload over MCP in the first
  version.

### Retention (GoBD)

Invoices and business letters have to be kept for 8–10 years and must
not be changed. If invoices are stored as files (a PDF per issued
invoice, see the time-tracking plan), those files need:
- `locked` set by the issuing app;
- no delete;
- no new versions.

## Who uses it

- **tiny-crm:**
  - attachments on contacts, companies, deals and tickets;
  - email attachments from the email-tickets plan, which currently
    keeps them only in the raw `.eml`.
- **tiny-projects:** attachments on projects and tasks.
- **tiny-orders:** the PDF of each issued invoice, locked.
- **tiny-wiki:** images and attachments on pages.

## Steps

1. ~~Crates, migrations, the blob store (S3 and local folder), upload and
   download, folders, quota, i18n (ADR 30), compose with RustFS, and
   backups for the bucket in the same step.~~ Done (2026-12-19, ADR 36).
2. ~~Attachments API and the embeddable panel; used first in tiny-crm.~~
   Done (2026-12-20, ADR 45): `/api/v1/attachments`, typed client
   methods, MCP `list_attachments` / `attach_file`, and the panel as a
   shared tiny-ui route (`/web/attachments?target=…`) on CRM contacts,
   companies, deals and tickets; then on tiny-projects projects and tasks
   and wiki pages, with a "From documents" picker. Deviation: the panel's forms post
   straight to tiny-files as plain forms (not HTMX), which redirects back
   to the record; files uploaded there are "attachment only" and don't
   show in the folders.
3. ~~Versions, trash, thumbnails.~~ Done (2026-12-20, ADR 45): versions
   per file, a trash with `TINY_FILES_TRASH_DAYS` (default 30) and an
   hourly purge, JPEG thumbnails made on first view and kept next to
   the blob, "make an old version current" (as a new version), and
   moving files between folders.
4. Email attachments in tickets (email-tickets plan).
5. Locked files for invoices (with the tiny-orders PDF work). The lock
   itself exists since ADR 86, for receipts.

## Open questions

1. ~~Storage in production~~ — decided (2026-12-19): **S3 from the
   start** (S3-compatible object storage in production, RustFS in docker
   compose), so production never has to migrate. The same code also
   writes to a local folder (the `object_store` crate has both), used
   by tests and by `scripts/dev.sh` when no S3 is configured.
2. ~~Quota~~ — decided (2026-12-19): **one quota for the instance**,
   `TINY_FILES_QUOTA_GB` (unset = no limit). Uploads that would go over
   it are refused with a clear message; the files page shows the use.
   A quota per org follows with multi-org hosting.
3. ~~Folder permissions~~ — decided (2026-12-19): **none in the first
   version**; every signed-in user sees every file, as in the rest of
   the suite. Folder permissions come with groups, together with wiki
   page permissions.
