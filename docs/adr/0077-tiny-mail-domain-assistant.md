# 77. tiny-mail: an app of its own, starting with the domain assistant

- Status: accepted
- Date: 2026-12-26
- Plan: [mail.md](../plans/mail.md), step 5
- Extends: [ADR 32](0032-email-tickets.md), [ADR 72](0072-public-repository.md)
- Deviates from: [ADR 10](0010-mcp-surface-read-create-first.md) (no mail over MCP)

## Context

The suite gets email for each person (plan mail.md). The first part
needs no mail program: an org that wants addresses on its own domain has
to set DNS records for its mail provider, and that is where most people
get stuck or break what works. We have no access to anyone's registrar
and don't want it.

## Decision

- **A new app, `tiny-mail`** (port 3007, icon `mail`), with contract and
  client crates like the others. The shared library of that name is
  `tiny-mail-core`. The app holds the domain assistant now and the mail
  program later.
- **Setting up domains needs `mail.domains.manage`** (admins have it).
  The page is listed as the app's settings page. Everyone else sees that
  there is nothing for them yet; guests don't get in.
- **DNS is checked, never changed.** For each purpose (receiving, SPF,
  DKIM, DMARC) the page shows whether the record is right, missing or
  wrong, what to add and what to remove first. Receiving comes last,
  with a warning when mail arrives elsewhere today. SPF is one merged
  record that keeps the senders already there. A failed lookup is
  "not checked", never "missing".
- **Presets are data** (`presets.rs`): a provider is listed when it
  offers IMAP and SMTP on the org's own domain and its own help pages
  state the records. What differs per domain is asked for, never
  guessed. None is preselected (ADR 72), and "another provider" takes
  every record by hand. Adding one is a data change with a source.
- **When we look:** every half hour while a domain is being set up (for a
  week after the last change), once a day after that, and again after
  half an hour when a lookup failed. One process at a time (ADR 70).
- **Telling the admins:** a record that was right once on a connected
  domain, and is missing or wrong in two checks about half an hour
  apart, is worth a mail; each record once, until it was right again.
  The page shows it at once.
- **The mail goes through tiny-auth:** `POST /api/v1/admin-notice`, only
  with the stack secret, sends a plain text in several languages to all
  admins, each in their own. tiny-auth knows who is an admin and has the
  operator's SMTP, which works when the org's own domain doesn't. Other
  apps can use it for things admins must hear of when they aren't looking.
- **MCP** offers the state of the domains, to look at only. Mail itself
  won't be offered at first: it is text from strangers, the easiest way
  to give an assistant false instructions.

## Considered

- **In tiny-auth's org settings:** it would put DNS lookups and provider
  data into the app that guards sign-in.
- **In tiny-crm, next to the mailboxes:** orgs may want addresses without
  using the CRM, and personal mail has other access rules.
- **Sending the notice through a tiny-crm mailbox** (as invoices, ADR
  43): that mailbox is often on the very domain that broke.
- **Changing records through registrars' APIs:** a key to someone's whole
  domain, for a change made once.

## Consequences

- One more container, volume and DNS name (`mail.<domain>`) per stack,
  and one more database in the backup.
- Preset values can go out of date. Then a domain shows as wrong
  although it works, and the org can switch to "another provider".
- SPF's limit of ten lookups isn't checked yet; a merged record can go
  over it (plan, step 5).
