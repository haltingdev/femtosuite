# 45. tiny-files: attachments on records, versions, trash, thumbnails

- Status: accepted
- Date: 2026-12-20
- Plan: [files.md](../plans/files.md), steps 2 and 3
- Extends: [ADR 5](0005-interop-loose-ids-read-time-resolution.md), [ADR 34](0034-tiny-wiki.md), [ADR 36](0036-tiny-files.md), [ADR 37](0037-groups-capabilities-guests.md)
- Amended by: [ADR 62](0062-attachments-follow-the-record.md) (who sees a file uploaded to a record; taking it off its last record), [ADR 80](0080-unique-names-in-tiny-files.md) (a restored file may get a number), [ADR 81](0081-folder-trash-times-sha1.md) (folders in the trash, modification time, SHA-1)
- Note: Numbered 42 on its branch, renumbered at the merge.

## Context

ADR 36 gave the suite a place for documents, but the other apps still
couldn't hold files: a contract belongs on its deal, a scan on its
ticket. Deleting was permanent and for admins only, a new copy of a
contract was a second file, and images showed as an icon. Step 2 of the
plan asks for attachments on any record with a panel the other apps
embed; step 3 for versions, a trash and thumbnails.

## Decision

**Attachments**

- A link is `(app, kind, record_id, file_id)` in tiny-files' own
  database: the loose `app:kind:id` references of ADR 5, written as in
  wiki links (ADR 34). The kinds are fixed in `tiny-files-api`
  (`ATTACH_KINDS`: CRM contact, company, deal, ticket; projects project,
  task; orders order, invoice, quote; wiki page) and parsed by `Target`. No
  record app stores anything; deleting a record leaves its links
  (harmless, like every loose link in the suite).
- A file can be on any number of records. A document from a folder is
  attached as it is. A file **uploaded to a record** gets
  `attachment_only`: it does not show in the folders, is seen like a
  top-level file (members, not guests), and goes to the trash when it
  is taken off its last record, so no file stays behind that no page
  shows.
- Who sees an attachment is tiny-files' rule, not the record's: the
  list for a record holds only the files whose folder the caller may
  see (ADR 37). Listing, attaching, detaching and trashing need a member
  (or the stack); guests get 403, so the panel isn't shown to them even
  in apps open to guests (the wiki).
- REST: `GET/POST/DELETE /api/v1/attachments?target=…`,
  `GET /api/v1/files/{id}/attachments`; an upload to `/api/v1/files`
  takes a `target` field. `tiny-files-client` has typed methods for all
  of it; MCP adds `list_attachments` and `attach_file` (still no upload).

**The panel**

- One component for every app: `GET /web/attachments?target=…` in
  `tiny-ui`'s `suite_routes`, loaded lazily on record pages like "In the
  wiki" and "Hours". It asks tiny-files through `tiny-files-client`
  with the user's session (1.5 s timeout) and renders nothing when
  tiny-files isn't deployed, is down (the cached availability check of
  ADR 6/11), or turns the user away.
- Uploads and "remove" are **plain forms posted to tiny-files' public
  URL**, so the bytes never pass through the app showing the panel and
  no app needs upload code. The session cookie is `SameSite=Lax` on
  the suite's cookie domain, so the form post carries it within the
  suite and not from other sites. tiny-files sends the browser back to
  `return_to` only when it is a path of its own or on a suite app's
  public origin, with `#attachments`, and on a refusal with
  `files_error=<code>`, which the panel (reading htmx's
  `HX-Current-URL`) turns into a message.
- "From documents" in the panel opens tiny-files' picker
  (`/attach/pick?target=…&return_to=…`): the newest documents the user
  may see, or those whose name matches, each with an "Attach" form that
  sends the browser back. Files uploaded to records are not offered.
- The panel is on CRM contacts, companies, deals and tickets, tiny-projects
  projects and tasks, wiki pages, and tiny-orders invoices (drafts and
  issued ones). On the invoice page it sits after the editor's form, so
  its upload form never nests inside it.

**Versions**

- Every content of a file is a row in `file_versions` (number 1, 2, …);
  the `files` row mirrors the current one, so listings stay one table.
  A new version keeps the name; uploading the same content as the
  current version is refused (`version-unchanged`, 409). Old versions
  stay downloadable at `/versions/{n}/content` and count against the
  quota. "Make current again" (`POST …/versions/{n}/restore`, members)
  adds a new version with that content (no new blob), so the history
  only grows.
- A blob is in use while any version refers to it, the trash included;
  the quota counts distinct contents over all versions.

**Moving**

- A file moves to another folder (or the top level) from its page or
  with `POST /api/v1/files/{id}/move {"folder_id": …}`: members only,
  into folders they see. The file then follows its new folder's access,
  which can widen who sees it; that is the mover's call, as with an
  upload, and audited (`file.moved`). A file uploaded to a record that
  is moved into a folder becomes a document there (no longer
  attachment-only) and stays attached. Folders themselves don't move
  yet.

**Trash**

- Deleting sets `deleted_at`: the file leaves listings, search,
  attachment lists and single reads, and keeps its versions, links and
  blobs. Members restore it (with its attachments).
- After `TINY_FILES_TRASH_DAYS` (default 30) an hourly task removes it
  for good; so does "delete for good", which now is what the
  `files.delete` capability means. Then its rows go and every blob no
  version uses any more, with its thumbnail. Audit: `file.trashed`,
  `file.restored`, `file.purged`, `file.version_added`,
  `file.version_restored`,
  `file.attached`, `file.detached`.
- A file in the trash still keeps its folder from being deleted: moving
  it elsewhere could widen who sees it. (ADR 81: folders go to the trash
  with their files.)

**Thumbnails**

- PNG, JPEG, GIF, WebP and BMP get a 256 px JPEG (flattened on white),
  made on first request with the `image` crate off the async threads,
  with limits (16 000 px a side, 40 megapixels, 192 MiB, sources up to
  50 MB, two at a time; [ADR 74](0074-security-review-before-opening.md))
  against decompression bombs. It is stored next to the blob
  (`thumb/ab/cd/<hash>.jpg`), shared by all files with that content,
  not counted in the quota, and removed with the blob. A picture that
  can't be decoded gets none, and the icon shows.

## Consequences

- Any app gets attachments with one template line; the panel's look is
  in `suite.css` like everything else.
- The panel needs tiny-files on the suite's cookie domain (as every app
  already is, ADR 23); a deployment on unrelated domains would not send
  the session with the upload form.
- Links outlive deleted records. A cleanup needs the record apps to
  report deletions and is not done.
- Email attachments in tickets (step 4) and locked files for invoices
  (step 5) build on these tables.

## History

- 2026-12-20: accepted, with the panel in tiny-crm, tiny-projects and
  the wiki; tiny-orders invoices were to follow.
- 2026-12-20: the panel was added to tiny-orders invoices with the
  same `<div hx-get>` line.
