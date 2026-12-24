---
title: Tickets from email (IMAP in, SMTP out, multiple mailboxes)
status: done
created: 2026-12-19
started: 2026-12-19
done: 2026-12-19
adrs: [32, 24, 27]
notes: >-
  Steps 1-5 shipped; step 6 ("later") is on the backlog. Decided while
  building: background ingest learns staff addresses from tiny-auth's
  new GET /api/v1/users, which accepts the stack secret (read-only:
  id, email, name); a members-only mailbox with tickets can't be
  deleted; plaintext IMAP/SMTP only for stack-local hosts. The ADR is
  32 because 31 is taken on the visual-style branch.
---

# Plan: tickets from email

Customers write to a support address; the mail becomes a ticket in
tiny-crm, replies from the ticket page go out as real mail, and the
customer's answers land back in the same ticket. Several mailboxes
(e.g. `support@`, `billing@`, a second brand) can feed tiny-crm.

## Where we are

- Tickets (`subject`, `status`, optional `contact_id`) and messages
  (`direction` inbound/outbound, plain `body`) exist in tiny-crm; all
  messages are typed in by hand. The README lists "Mail ingestion
  (IMAP/SMTP)" as not done.
- tiny-auth already sends mail with `lettre` (SMTP, rustls,
  `TINY_SMTP_TLS`: `none` / `starttls` / `tls`, ADR 27), configured
  through env for one sender.
- tiny-orders has the pattern for admin-managed external connections:
  *order sources* (ADR 18) with a list page, Add/Edit modal, "Sync now"
  and per-source credentials; matching customers by email (ADR 25).
- Production is one tiny-crm instance on the VPS (ADR 27), so a single
  background poller per mailbox is safe without cross-instance locking.

## How mail can get in

| Option | How it works | For | Against |
|---|---|---|---|
| **A. Dedicated mailbox, IMAP** | Customers write to (or the existing address *redirects* to) a mailbox only tiny-crm reads, e.g. `tickets@`. tiny-crm polls it via IMAP. | Works with any provider; tiny-crm may move/flag mail freely; nobody's personal inbox is touched. | One more mailbox; manual *forwards* (vs. server-side redirects) change the sender, see below. |
| **B. Existing support mailbox, IMAP** | tiny-crm reads `support@` directly, the mailbox people also use in their mail client. | No new address, no forwarding. | People and tiny-crm act on the same mail; "seen" flags and folder moves collide; harder to reason about what was imported. |
| **C. Inbound webhook** | A mail provider (Postmark, Mailgun, Cloudflare Email Workers …) parses mail and POSTs JSON to an ingest endpoint, like order push sources. | Instant, no polling, no IMAP credentials. | Ties us to a provider; the address's MX must point there. |

**Decision (2026-12-19): tiny-crm is a mail client of the org's own
mailboxes.** It logs into each support mailbox directly over IMAP and
sends through its SMTP. Replies have to come from the org's address
(`support@example.com`), so we store that mailbox's SMTP login anyway;
storing the IMAP login next to it adds little risk and saves every org
the forwarding setup. A and B are the same code: whether the mailbox is
dedicated or shared with people is a per-mailbox setting (`after_import`
below), not a different architecture.

Not doing: a forwarding inbox of our own (`tickets@tiny.example`), and
running our own MX / inbound SMTP (spam filtering, port 25, delivery
reputation). Option C stays out of scope; the ingest pipeline takes a
parsed mail regardless of source, so a webhook could be added later as
one more source type, like push vs. fetch in ADR 18.

**Hosting outlook.** Orgs will get their own instance at
`<org>.tiny.example`, apps at `<app>.<org>.tiny.example`
([instance-readiness plan](instance-readiness.md)). Mailboxes,
credentials and the encryption key are per instance, so nothing here is shared between orgs.

**Forwarding still works** (an org may point several addresses at one
mailbox). A *server-side redirect* (alias / "Weiterleitung" rule)
keeps the original `From`, which is what we want. A *manual forward*
from someone's mail client makes the forwarder the sender. We handle
that case explicitly: if the sender is a stack user (tiny-auth) and the
mail contains a forwarded message (`message/rfc822` part, or a
recognisable "Forwarded message" header block), the ticket's requester
is taken from the forwarded part; otherwise the forwarder is the
requester. Documented: prefer redirect rules.

## Design

### Mailboxes (multiple, admin-managed)

New table `mailboxes` in tiny-crm, managed on an admin-only
`/mailboxes` page (ADR 24) with the list/Add-modal pattern (ADR 7):

- `name`, `address` (the From for replies), `enabled`
- IMAP: `imap_host`, `imap_port`, `imap_tls` (`tls` | `starttls`;
  no plaintext), `imap_user`, `imap_password`, `imap_folder`
  (default `INBOX`), `after_import`: `track` (default: leave mail
  untouched, remember UIDs — right for a mailbox people also read),
  `move` (to a folder, e.g. `Tickets/Imported`, for a dedicated
  mailbox) or `flag` (mark `\Seen`)
- SMTP: `smtp_host`, `smtp_port`, `smtp_tls`, `smtp_user`,
  `smtp_password` (defaulting to the IMAP login, as most providers use
  one account for both)
- sync state: `uidvalidity`, `last_uid`, `last_polled_at`,
  `last_error`
- `auto_create_contacts` (bool, **default on**): unknown senders
  become contacts; switched off, the ticket keeps only the requester's
  email until someone links it.

Page actions: **Test connection** (IMAP login + SMTP EHLO/auth),
**Fetch now**, last error shown on the row. Tickets list gets a mailbox
filter (filter tabs in the panel head, ADR 29).

**Credentials at rest (decided).** Passwords are needed in clear to
log in, so they can't be hashed. They are encrypted in the DB with
ChaCha20-Poly1305 under a key from `TINY_CRM_SECRET_KEY` (per
instance; required as soon as a mailbox exists, startup fails loudly
otherwise, like ADR 21). Write-only in the UI and API, never returned
(as fetch tokens, ADR 18); changing a mailbox keeps the stored password
unless a new one is entered or the server changes (ADR 74). Losing the key means re-entering the
passwords, not losing mail. App passwords are recommended where the
provider offers them.

### Provider logins: password or OAuth2

Some of the first orgs use Google Workspace or Microsoft 365, so OAuth2
is part of the first IMAP step, not a later add-on. Each mailbox gets an
`auth` kind:

- **`password`** — most hosted mail (Infomaniak, for example): username plus
  password or app password for IMAP and SMTP (as above).
- **`oauth_google`** / **`oauth_microsoft`** — the admin clicks
  "Connect with Google/Microsoft" on the mailbox, signs in as the
  mailbox account (or a user with access to it) and consents. tiny-crm
  stores the **refresh token** (encrypted like passwords), gets
  short-lived access tokens from it, and logs into IMAP and SMTP with
  SASL `XOAUTH2` (supported by `async-imap` and `lettre`). Hosts and
  ports are preset per provider.
  - Google: scope `https://mail.google.com/` (full mail access; Gmail
    has no narrower scope that covers IMAP and SMTP).
  - Microsoft: scopes `IMAP.AccessAsUser.All`, `SMTP.Send`,
    `offline_access`; the tenant must allow SMTP AUTH for the mailbox.
    Shared mailboxes are reached by signing in as a user with
    access to them and naming the shared mailbox as the IMAP user.
  - A token that stops working (password change, revoked consent) puts
    the mailbox into an error state with a "Reconnect" button; polling
    and sending stop until then, and the outbox keeps its queue.
  - The OAuth redirect goes to the instance itself,
    `https://crm.<org>.tiny.example/mailboxes/oauth/callback`, with `state`
    bound to the admin's session (CSRF) and PKCE.

**Who registers the OAuth app** is the one real choice here:

| | Each org registers its own app | tiny registers one app for all orgs |
|---|---|---|
| Setup per org | Org admin creates an OAuth client in Google Cloud / Microsoft Entra, enters client ID and secret in tiny-crm. ~15 minutes with our guide. | Just "Connect"; Microsoft tenants may need an admin to consent once. |
| Google review | None: an *internal* app in the org's own Workspace needs no verification. | `mail.google.com` is a restricted scope: a public app needs Google's verification **and a yearly third-party security assessment**. Weeks, and recurring cost. |
| Microsoft | Single-tenant app in the org's tenant. | Multi-tenant app; publisher verification recommended. |
| Redirect URIs | One per org, the org's own host. | One central callback (e.g. `auth.tiny.example`) handing over to the org instance, or every org host registered on the app. |
| Secrets | Client secret per instance (encrypted in the DB). | One client secret, held centrally. |

**Decided (2026-12-19): start with per-org apps** (client ID/secret per
mailbox provider stored on the instance, a step-by-step setup guide
in the docs), because it avoids Google's restricted-scope review
entirely and works today. Revisit a central tiny app once there are
enough orgs to justify the Google assessment; the token handling is the
same either way, only where client ID/secret come from changes.

Provider rules here change often (basic-auth phase-outs, app-password
policies, consent requirements); each provider's current state is to be
checked when step 3 starts and the setup guide written against it.

### Who sees which tickets (per mailbox)

Decided (2026-12-19): a mailbox can limit who sees its tickets.

- Each mailbox has `visibility`: `everyone` (default, today's
  behaviour) or `members`, plus a member list (`mailbox_members`:
  mailbox id + tiny-auth user id, a loose id as in ADR 5). Admins pick
  members on the mailbox's Edit form.
- Rules, by `Caller` (ADR 24):
  - **admins** see every ticket (they manage the mailboxes anyway);
  - **users** see tickets without a mailbox (entered by hand), tickets
    of `everyone` mailboxes, and tickets of `members` mailboxes they
    belong to;
  - **stack** callers (other apps) see everything, as they are trusted
    for data access today; no other app reads tickets yet;
  - dev mode without auth (`AuthDisabled`) sees everything.
- **One query helper decides it** (`visible_tickets(caller)`, a SQL
  condition every ticket read uses), not checks spread over handlers.
  It must cover every path: tickets list, ticket detail and its
  messages, the Tickets panel on a contact, recent tickets and ticket
  counts on the dashboard, REST (`/api/v1/tickets…`, messages), MCP
  tools. A ticket the caller may not see is a 404, not a 403 (no
  confirming that it exists).
- Replying, changing status, editing and deleting require being able to
  see the ticket. Moving a ticket to another mailbox requires seeing
  both.
- The mailbox's mail itself (raw `.eml`, attachments later) follows the
  ticket's visibility.
- Picking members needs the user list from tiny-auth: add an
  admin-only `GET /api/v1/users` (email, name, id) and a client call,
  since only tiny-auth's own admin page lists users today.
- Removing a member, or switching a mailbox to `members`, takes effect
  on the next request; sessions don't need to be revoked.

### Inbound pipeline

One function, independent of where the mail came from:
`ingest_mail(pool, mailbox, raw: &[u8]) -> Ingested`.

1. **Parse** with `mail-parser` (MIME, encodings, charsets). Take the
   text/plain part; if only HTML, convert to text. HTML is never
   rendered as HTML in the UI.
2. **Drop noise** without creating tickets: auto-replies
   (`Auto-Submitted` ≠ `no`, `X-Autoreply`, `Precedence: bulk|list|junk`),
   bounces (`multipart/report`, `MAILER-DAEMON`), mail from our own
   mailbox addresses (loop guard). Logged with reason.
3. **Deduplicate** on (`mailbox_id`, `Message-ID`); mails without a
   Message-ID get a hash of the raw bytes.
4. **Thread**: find the ticket by, in order,
   - `In-Reply-To` / `References` matching a stored `Message-ID` of any
     message on that ticket (our outbound ones included),
   - a ticket tag in the subject, `[#123]`, if the sender matches the
     ticket's requester (stops guessing tags from opening others'
     tickets),
   - otherwise → **new ticket** (`subject` from the mail, status
     `open`). A reply to a `closed` ticket reopens it.
5. **Requester / contact**: match `From` (or the forwarded sender, see
   above) to a contact by email (case-insensitive, like ADR 25);
   unknown → create a contact (default; name from the `From` display
   name, else the email), marked `source = email` with the mailbox, so
   auto-created contacts can be listed and cleaned up (spam that got
   past the filter). With `auto_create_contacts` off, store only
   `requester_email` / `requester_name` on the ticket. Mail dropped as
   noise (step 2) never creates a contact.
6. **Store** the message: `direction = inbound`, cleaned body (quoted
   history stripped: `>` lines, "On … wrote:" / "Am … schrieb …"
   blocks — the full text stays available), plus mail metadata.
7. **Raw mail** kept for audit and re-parsing: stored as `.eml` on the
   data volume (`/data/mail/<mailbox>/<yyyy>/<id>.eml`), path in the
   message row; included in `deploy/backup.sh`.

### Fetching (IMAP)

- Background task in tiny-crm per enabled mailbox, polling every
  `TINY_MAIL_POLL_SECS` (default 60); "Fetch now" triggers it
  immediately. IMAP IDLE is a later improvement (phase 5).
- Incremental by UID: `UID FETCH last_uid+1:*`. If `UIDVALIDITY`
  changes, resync from scratch (dedup on Message-ID prevents doubles).
- `last_uid` advances only after a mail is stored or deliberately
  dropped, then the mail is moved/flagged — so a crash re-imports
  rather than loses.
- Limits: max message size (default 25 MB, larger ones logged and
  skipped), max messages per poll (200) so one huge backlog doesn't
  block everything.
- Library: `async-imap` on tokio + rustls.

### Outbound (SMTP)

- A reply on the ticket page (and `POST .../messages` with
  `direction: outbound`, REST/MCP) sends mail **from the ticket's
  mailbox** to the requester, with
  `Subject: Re: <subject> [#<ticket id>]`, a generated `Message-ID`,
  and `In-Reply-To` / `References` built from the thread.
- **Outbox**: the message row is written first with
  `delivery_status = queued`; a worker sends it and sets `sent` or
  `failed` (+ error, retries with backoff, max 5). The UI shows the
  status on each outbound message and a "Retry" on failures. Nothing is
  lost when SMTP is briefly down.
- Optionally append the sent mail to the mailbox's `Sent` folder via
  IMAP so it appears in the provider's webmail (setting per mailbox,
  phase 4).
- Tickets without a mailbox (created by hand) keep today's behaviour:
  outbound messages are notes only, nothing is sent. The reply form
  says which one will happen.
- Who replied: `author_user_id` from the `Caller` (ADR 24), shown in
  the thread.
- **Shared mail code**: move SMTP sending (`SmtpTls`, transport
  building) from tiny-auth into a small shared crate `tiny-mail`, used
  by tiny-auth and tiny-crm (ADR 28 style). IMAP and parsing live there
  too, so tiny-crm stays about tickets.

### Schema changes (tiny-crm)

- `mailboxes` (above), plus `auth_kind` (`password` |
  `oauth_google` | `oauth_microsoft`), `oauth_client_id`,
  `oauth_client_secret` and `oauth_refresh_token` (secrets encrypted),
  `oauth_account` (the signed-in account, shown on the page).
- `mailbox_members` (`mailbox_id`, `user_id`); `mailboxes.visibility`
  (`everyone` | `members`).
- `contacts`: `source` (`manual` | `email`), `source_mailbox_id`.
- `tickets`: `mailbox_id` (nullable, `ON DELETE SET NULL`),
  `requester_email`, `requester_name`.
- `messages`: `mailbox_id`, `message_id` (header, unique per
  mailbox), `in_reply_to`, `references`, `from_email`, `from_name`,
  `to_emails`, `cc_emails`, `subject`, `raw_path`, `author_user_id`,
  `delivery_status` (`none` | `queued` | `sent` | `failed`),
  `delivery_error`, `attempts`.
- Contract types (`tiny-crm-api`) grow the same fields as optional, so
  existing API clients keep working.

### Attachments

Phase 5: stored next to the raw mail, listed on the message, download
via an authenticated route; size/type limits. Until then the message
notes "N attachments (not imported yet)" and the raw `.eml` has them.

### Dev and tests

- Parsing, noise filter, threading and quote stripping are pure
  functions → unit tests with `.eml` fixtures (German and English
  mail clients, forwards, auto-replies, bounces).
- Compose dev/demo profile: **GreenMail** (IMAP + SMTP test server) so
  the whole loop runs locally; a seeded demo mailbox.
- Dev toolbar (ADR 19): "Simulate inbound mail" posts a fixture
  through `ingest_mail` without any server.
- Integration test: GreenMail-less, by feeding raw mails to the
  pipeline and asserting tickets/messages; one ignored-by-default test
  against GreenMail for IMAP/SMTP.

## Steps

1. **`tiny-mail` crate**: move SMTP from tiny-auth; add parse +
   noise filter + threading helpers with fixtures. tiny-auth unchanged
   in behaviour.
2. **Schema + pipeline**: migrations, `ingest_mail`, raw-mail storage,
   requester/contact matching; dev toolbar "simulate inbound". Tickets
   show sender, mailbox, quoted-history toggle.
3. **IMAP fetching + logins**: mailbox table + secrets encryption,
   poller, "Fetch now", errors on the mailbox row; admin `/mailboxes`
   page with Add/Edit/Test connection; `password` and OAuth2
   (`oauth_google`, `oauth_microsoft`) logins with Connect/Reconnect,
   token refresh, and a setup guide for registering the OAuth app in
   Google Cloud and Microsoft Entra.
4. **SMTP replies**: outbox worker, threading headers, delivery status
   and retry in the thread; optional append to Sent.
5. **Mailbox access**: `visibility` + members, the `visible_tickets`
   helper on every ticket read path (web, REST, MCP, dashboard,
   contact page), tiny-auth user list API; a test per read path that a
   non-member gets 404 / doesn't see the ticket.
6. **Later**: a central tiny OAuth app (if per-org registration turns
   out too cumbersome), attachments, IMAP IDLE, auto-acknowledgement mail per
   mailbox (with loop guards), HTML rendering via sanitizer, inbound
   webhook source (option C), MCP tools for replying.

Each step ships on its own and leaves the app working. ADRs: one for
the mail pipeline and mailbox model (steps 1–4), amendments to ADR 24
(credentials, per-mailbox ticket visibility) and ADR 27 (mail volume,
backup) as they land.

## Open questions

1. ~~Credentials~~ — decided: encrypted in the DB (see above).
2. ~~Unknown senders~~ — decided: auto-create contacts by default
   (per-mailbox switch), marked as created from email.
3. ~~Shared or dedicated mailbox~~ — decided: both, per mailbox
   (`after_import`), default `track`.
4. ~~OAuth2~~ — decided: yes, in step 3, because some first orgs use
   Google Workspace or Microsoft 365; each org registers its own OAuth
   app first, a central tiny app may follow later.
5. ~~Who sees what~~ — decided: per mailbox (`everyone` or
   `members`), admins see all (see "Who sees which tickets").

All open questions are settled; the plan is ready to start.
