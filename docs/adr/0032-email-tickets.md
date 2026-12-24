# 32. Email tickets: mailboxes, the mail pipeline, the outbox, mailbox access

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md), [ADR 27](0027-production-on-a-vps.md)
- Amended by: [ADR 37](0037-groups-capabilities-guests.md), [ADR 65](0065-raw-mail-in-the-database.md), [ADR 68](0068-secrets-tokens-and-who-may-use-them.md), [ADR 70](0070-job-leases.md)

## Context

tiny-crm tickets were entered by hand. Support happens by email, from
addresses the org already has, often several (`support@`, `billing@`),
some on Google Workspace or Microsoft 365. The plan, its options and
its five steps are in [`docs/plans/email-tickets.md`](../plans/email-tickets.md).

## Decision

**Mailboxes**
- tiny-crm connects to the org's **own mailboxes**: IMAP in, SMTP out.
  Each mailbox is a row with
  its servers, login and settings, managed on the admin-only
  `/mailboxes` page (ADR 24) and the REST API `/api/v1/mailboxes`.
- Logins: `password` (IMAP/SMTP), or OAuth2 (XOAUTH2) with
  `oauth_google` / `oauth_microsoft`. **Each org registers its own
  OAuth app** (guide: [`docs/guides/mailbox-oauth.md`](../guides/mailbox-oauth.md)).
  Connect/Reconnect runs the authorization-code flow with PKCE, a
  single-use `state` bound to the admin who started it, 10 minutes TTL.
  Only the refresh token is stored; access tokens live in memory.
- Plaintext (`tls = none`) is allowed only for stack-local hosts
  (loopback, dotless compose names), the rule ADR 27 set for SMTP.
- After import, mail is left in place (`track`, default: the mailbox
  is shared with people), moved to a folder, or flagged as read.

**Shared code**: the crate `tiny-mail` holds SMTP sending (moved from
tiny-auth), IMAP, MIME parsing, the noise filter and the threading
rules. tiny-crm stays about tickets. A `MailBackend` trait sits in
front of the network, with an in-memory `FakeBackend` for tests.

**Inbound** (`ingest_mail`, one function for every source):
1. Parse; drop noise without a ticket: auto-replies (`Auto-Submitted`,
   `X-Autoreply`), bulk/list mail (`Precedence`), bounces
   (`multipart/report`, mailer-daemon), mail from our own mailbox
   addresses (loops).
2. Dedup on `(mailbox, Message-ID)`, or a SHA-256 of the raw mail when
   there is no Message-ID. Re-fetching is safe: the poller also
   remembers `UIDVALIDITY` and the last UID, resets them when the
   server renumbers, and limits each poll (200 mails, 25 MB each).
3. Thread: `In-Reply-To`/`References` against every stored Message-ID
   (ours included), else the `[#id]` subject tag, but only when the
   sender is that ticket's requester or contact. A reply reopens a
   closed ticket.
4. New ticket: the sender is matched to a contact by email, or a
   contact is created (per-mailbox switch, on by default, marked
   `source = email`). When a staff member forwards a mail by hand, the
   requester is the forwarded sender, not the forwarder.
5. The text part is stored with quotes stripped (full text kept
   alongside), and the raw `.eml` in the table
   `raw_mails` (ADR 65; before, a file under `TINY_MAIL_DIR`). Attachments are counted, not
   imported yet.

**Outbound (the outbox)**
- An outbound message on a ticket that came in by email (web form,
  REST, MCP) is written first with `delivery_status = queued`. A
  worker sends it from the ticket's mailbox to the requester:
  `Re: <subject> [#id]`, a new Message-ID in the mailbox's domain,
  `In-Reply-To`/`References` from the thread. It records `sent`, or
  retries with backoff (1 min, 5, 15, 60) and gives up after 5
  attempts (`failed`, with a Retry button). Permanent rejections (5xx,
  bad address) fail at once. Optionally the sent mail is copied to the
  mailbox's Sent folder.
- Tickets without a mailbox keep notes: nothing is sent, and the reply
  form says which one will happen.
- The author (user id and label) comes from the caller (ADR 24).

**Login failures**: an IMAP or SMTP login the server refuses marks the
mailbox `needs_reconnect`. Polling and sending for it stop (no lockout
at the provider), the queue is kept, and the mailbox row shows the
error until an admin saves new credentials or reconnects.

**Who sees which tickets**
- A mailbox's `visibility` is `everyone` (default) or `members`, with a
  member list of tiny-auth user ids (`mailbox_members`).
- Admins, the stack secret and dev mode see every ticket; users see
  tickets without a mailbox, of `everyone` mailboxes, and of `members`
  mailboxes they belong to.
- One rule decides it: `db::Viewer::ticket_visible`, a SQL condition
  every ticket read takes, so the compiler finds every read path. That
  covers lists, detail, the contact page, the dashboard and counts,
  REST, MCP (via the request's `Caller`), raw mail, retry and deletes.
  A hidden ticket is a 404, not a 403.
- A `members` mailbox that still has tickets can't be deleted: its
  tickets would become visible to everyone.
- Members are picked from tiny-auth's user directory
  `GET /api/v1/users` (id, email, name). It accepts an admin session
  **or the stack secret**, because background mail fetching has no
  session. tiny-crm refreshes a cached copy every 5 minutes. The same
  list tells ingest which senders are staff (the forward rule).

## Considered

- **A dedicated mailbox only tiny-crm reads** (`tickets@`) and **reading
  the existing support mailbox** were options A and B. They are the same
  code: whether a mailbox is shared with people is the per-mailbox
  after-import setting, not a different architecture.
- **A forwarding inbox of our own** (`tickets@tiny.example`): replies have
  to come from the org's address, so its SMTP login is stored anyway.
  Storing the IMAP login next to it adds little risk and saves every org
  the forwarding setup.
- **Our own MX / inbound SMTP**: it would bring spam filtering, port 25
  and delivery reputation with it.
- **An inbound webhook from a mail provider** (Postmark, Mailgun,
  Cloudflare Email Workers): ties us to a provider, and the address's MX
  must point there. Out of scope; ingest takes a parsed mail from any
  source, so a webhook can be added later as one more source type.
- **One central tiny OAuth app for all orgs**: `mail.google.com` is a
  restricted scope, so a public app needs Google's verification and a
  yearly third-party security assessment. Per-org apps avoid that and
  work today. Revisit once there are enough orgs to justify the
  assessment.

## Consequences

- Mail credentials live in the database, encrypted (ADR 24). Losing `TINY_CRM_SECRET_KEY` means re-entering every
  mailbox password and reconnecting OAuth mailboxes.
- Polling (default 60 s, `TINY_MAIL_POLL_SECS`) means mail shows up
  within a minute, not instantly. IMAP IDLE is on the backlog.
- The stack secret can now read names and emails of all users. It
  still can't change anything in tiny-auth.
- The raw mail and the outbox need backups and disk (ADR 27).
- Later (plan step 6): attachments, HTML rendering through a sanitizer,
  IMAP IDLE, auto-acknowledgement mails with loop guards, a central
  tiny OAuth app, MCP tools for replying.
