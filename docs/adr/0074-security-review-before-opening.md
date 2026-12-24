# 74. Security review before opening: no script from elsewhere, a content policy, and limits that hold under load

- Status: accepted
- Date: 2026-12-25
- Extends: [ADR 72](0072-public-repository.md)
- Amends: [ADR 2](0002-server-rendered-ui-no-js-build-step.md), [ADR 22](0022-auth-and-ingest-hardening.md), [ADR 32](0032-email-tickets.md), [ADR 34](0034-tiny-wiki.md), [ADR 36](0036-tiny-files.md), [ADR 45](0045-files-attachments-versions-trash.md), [ADR 59](0059-sign-in-hardening.md), [ADR 68](0068-secrets-tokens-and-who-may-use-them.md)

## Context

ADR 72 asks for a security review of the code before the repository
becomes public. It was done on 2026-12-25 by reading all seven apps,
the shared crates and the deployment files; nothing was run against a
live instance. It found no way around sign-in, no SQL injection and no
secrets in the tree, and eight weaknesses to fix before opening. What
was found and left for later is in the [backlog](../BACKLOG.md).

## Decision

### 1. No script from elsewhere

htmx 2.0.4 is vendored in tiny-ui (`assets/htmx.min.js`, 0BSD, licence
text next to it) and served by every app at `/static/htmx.js`. Before,
every page, the sign-in and admin pages among them, loaded it from a
CDN without an integrity hash: whoever controlled that answer could act
as any signed-in user. An instance now loads nothing from another host
except pictures a wiki page points to.

### 2. No inline script

Templates carry no script: no `on…` attributes, no `hx-on`. They ask
for behaviour with data attributes, which `nav.js` handles for all
apps:

- `<form data-confirm="…">` asks before submitting;
- `<input data-submit-on-change>` submits its form (file pickers);
- `<form data-reset-on-success>` is cleared after htmx sent it.

A name inside `onsubmit="return confirm('…')"` was only HTML-escaped,
so an apostrophe in a mailbox, source or group name or an email address
ended the string and the rest ran as script when someone pressed
delete.

### 3. A content policy from the apps themselves

`tiny_core::serve` adds to every response that has none of its own
(`tiny_core::headers`):

- `Content-Security-Policy`: script only from the app itself (no
  inline script, no `eval`); styles from the app and inline (the editor
  and htmx set some); pictures from anywhere (the organisation's logo
  and thumbnails come from neighbouring apps, a wiki page may show a
  picture from elsewhere); no plugins, no `<base>` elsewhere, no
  framing;
- `X-Content-Type-Options: nosniff`;
- `Referrer-Policy: strict-origin-when-cross-origin`: another host
  learns the app's origin, never the path. `same-origin` would be
  tighter, but a browser then sends `Origin: null` on a form posted to
  another origin, and the attachments panel posts uploads straight to
  the files app, which accepts them by their `Origin` (ADR 59). The
  browser check found this: the sample Caddyfile had set `same-origin`
  all along, so uploads from the panel failed behind it. Links in wiki
  pages and the source link carry `rel="noreferrer"` as before.

File contents and the organisation's logo keep their stricter policy
(`sandbox`), the wiki's share pages their `no-referrer`. The headers no
longer depend on the proxy; the sample Caddyfile sets its referrer
policy only where the app set none.

### 4. The sign-in code limits are counted one by one

Checking a code (`db::redeem_code`) and issuing a link
(`db::issue_magic_token`) are each one write transaction: count, then
decide, then write. Before, these were separate statements, so a burst
of parallel requests was judged before the first wrong guess was
stored: fifty guesses at once counted against a limit of ten, and
parallel link requests left several live codes. Wrong codes and
refusals are audit events now (`sign_in.code_wrong`,
`sign_in.code_locked`), without the code.

### 5. tiny-files: large bodies only where files arrive

- The large body limit (20 files of the per-file limit) applies to the
  five upload routes only. Every other route has axum's 2 MB again;
  before, any form or JSON body of up to about 100 GB was read into
  memory.
- A text field of an upload is at most 8 KiB.
- Thumbnails: at most two are decoded at a time and one per content;
  the budget is 40 megapixels and 192 MiB (was 512 MB with no limit on
  how many at once). A larger picture gets no thumbnail.

### 6. tiny-wiki: the trash never widens who can read

- A page that goes to the trash hands its own restriction to its
  subpages before they move up: a subpage without one gets the page's
  groups, one with its own keeps the groups both name. When they share
  none, the page is not trashed (`trash-subpage-access`): no restriction
  on the subpage alone could keep both rules.
- A page in the trash is no parent: creating, saving or moving a page
  below one answers 404 instead of putting the page at the top level,
  outside every restriction.

Subpages that an earlier trash already moved out of a restriction are
not found by this; see the backlog.

### 7. tiny-crm: a stored mailbox login stays with its server

As for order sources (ADR 68), a stored secret is kept on an update
only when every server it would go to afterwards already got it
before. A server is host, port and TLS mode; a new secret in the same
update is always kept.

- The IMAP password goes to the IMAP server, and to the SMTP server
  while there is no SMTP password. The SMTP password goes to the SMTP
  server.
- An OAuth connection belongs to one provider, tenant, client id and
  pair of servers; the client secret to one provider.
- Passwords of a mailbox that signs in with OAuth count as sent
  nowhere: switching back to a password needs it typed again.

A secret that may not stay is cleared (audit event
`mailbox.secret_cleared`, `reason = "server_changed"`), and the mailbox
waits as "needs reconnect". Before, whoever may edit mailboxes could
point one at a server of their own and receive the password or token.
The user name is not part of the rule: another user at the same server
shows the password to nobody new.

### 8. Redirect targets

`safe_next` in tiny-crm, tiny-orders and tiny-projects uses
`tiny_core::security::is_safe_relative_path`, as the other apps do. The
local checks let `/\host` through, which browsers read as `//host`. A
value that can't be a header no longer panics.

## What an operator or user can notice

- Pages load `/static/htmx.js` from the app; nothing else changes on
  screen.
- A browser extension or a proxy that injects script into the pages is
  blocked by the policy.
- Editing a mailbox's server without typing the password removes the
  stored login.
- Trashing a restricted wiki page shows its restriction on the former
  subpages; rarely it is refused.
- Pictures over 40 megapixels show an icon instead of a thumbnail.

## Considered

- **An integrity hash on the CDN link** instead of vendoring: the
  instance would still depend on another host and tell it about every
  visitor.
- **`style-src` without `'unsafe-inline'`:** the wiki editor and htmx
  set inline styles; injected styles can't run script.
- **Limiting pictures to the suite's own hosts:** would end pictures
  from elsewhere in wiki pages. That is a decision of its own (it tells
  the other host who reads a page).
- **Refusing a mailbox update that changes the server without a new
  password** (as order sources do): clearing gets the same safety and
  lets the other fields be saved.
- **Keeping subpages below a trashed page, hidden:** restoring would be
  simpler, but pages nobody can reach or move for 30 days are worse than
  an explicit restriction.

## Consequences

- A template that needs behaviour gets a data attribute and a handler
  in a script file; inline script does not run.
- An app served without `tiny_core::serve` (tests) has no policy
  header.
- htmx is updated by replacing the file, like Bulma.
