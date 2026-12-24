# 62. A file uploaded to a record is visible to those who may read the record

- Status: accepted
- Date: 2026-12-22
- Amends: [ADR 45](0045-files-attachments-versions-trash.md); closes the open question of [ADR 60](0060-review-fixes-2026-12.md)
- Builds on: [ADR 37](0037-groups-capabilities-guests.md)

## Context

ADR 45 gave files uploaded to a record (`attachment_only`) tiny-files'
own rule: every member sees them. So a member could list, download,
change and trash the files of a ticket in a mailbox restricted to a
group, of a task in a restricted project or of a restricted wiki page,
by guessing a target (`crm:ticket:12`) or a file id. ADR 60 took these
files out of the search and left the rest open, with three options: ask
the record's app, a signed grant from the page showing the panel, or
the record's groups copied onto the link.

## Decision

**tiny-files asks the record's app, as the signed-in user**

- The question is a read of the record (`GET /api/v1/tickets/12`, …)
  with the user's own session token. 2xx is yes; 401, 403 and 404 are
  no. The app's rule stays in the app, and no app needed a new endpoint.
- The token is the one the auth middleware resolved the caller from
  (bearer, then cookie), so a request with two tokens can't be one user
  in tiny-files and another in the record's app.
- **Anything else is not a yes.** If the app is down, times out (2 s),
  fails or redirects, the file is refused with 503 and the code
  `record-unavailable`; lists leave it out.
- A yes is remembered for 30 seconds per user and record, a no never:
  new access works at once, withdrawn access can last half a minute
  longer (group changes take up to a minute anyway, ADR 37).
- Admins, the stack secret and dev mode see everything, as before, and
  no app is asked. Guests still have no attachments.

**What the answer decides**

- A file uploaded to records is visible to a member who may read **at
  least one** of them. This holds for every path: details, content,
  versions, thumbnail, move, delete, trash, restore, web UI, REST, MCP.
- The list of a record's files, the picker, attaching, uploading to a
  record and detaching need the record itself to be readable (404
  otherwise). Before, anyone could also put files on a hidden record.
- A document from a folder that is attached to a record keeps its
  folder's rule (ADR 45).

**Taking a file off its last record**

- The file goes to the trash as before, but now keeps the link: the
  record still says who may see the file there, and restoring puts it
  back on the record. Before, it came back without any record, and
  under the new rule only an admin could have reached it.
- The audit log has one `file.trashed` with the record as `target` for
  this, no longer `file.detached` and `file.trashed`.

## Considered

- **A signed grant** in the panel's links: no calls between apps, but
  every link to a file would carry a token and stop working when it
  runs out, and MCP and REST clients would need one too.
- **The record's groups copied onto the link**: wrong as soon as the
  record's access changes, and mailbox access is not only groups.
- **A dedicated "may read" endpoint per app**, answering many records at
  once: cheaper for a long trash, but a second place for each app's
  access rule. Worth it only if the trash gets slow.
- **Showing the file when the app is down**: an outage would open what
  the rule closes.

## Consequences

- Opening an uploaded file needs the record's app to be up. tiny-files
  needs the other apps' `TINY_<APP>_URL`, which it already uses for the
  search bar.
- **Files of a deleted record are visible to admins only**, and so are
  files that were taken off their last record before this change. They
  are still stored and count against the quota; the cleanup of links to
  deleted records is still open (ADR 45). A wiki page in the trash hides
  its files until it is restored.
- The trash asks about each distinct record in it, eight at a time.
- A file's details list all records it is attached to, as loose ids
  (`crm:ticket:12`), also those the reader can't open.
- A new kind of record needs a path in `access::record_api_path`; a test
  fails without one.
