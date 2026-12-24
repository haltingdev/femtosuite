# 27. Production: one VPS with Docker Compose and Caddy

- Status: accepted
- Date: 2026-12-19
- Extends: [ADR 14](0014-docker-compose-deployment.md)
- Amended by: [ADR 32](0032-email-tickets.md), [ADR 65](0065-raw-mail-in-the-database.md), [ADR 70](0070-job-leases.md), [ADR 73](0073-more-of-fundament.md)

## Context

ADR 14 covers running the stack locally. For production we need TLS,
real mail, backups, and a host that keeps the data. The
Tiny suite keeps all its state in SQLite files, one per app, that each app
writes to directly (ADR 1), so it needs a machine with a local,
persistent disk, not a platform built around stateless containers.

## Decision

- **Host**: one VPS, running the existing compose
  stack.
- **Production overlay** `deploy/compose.prod.yml` on top of
  `docker-compose.yml`:
  - **Caddy** is the only service with published ports (80/443) and
    gets certificates automatically; each app is served on its own
    subdomain of `TINY_DOMAIN` (`deploy/Caddyfile`, with HSTS and a few
    standard security headers);
  - public URLs are `https://<app>.<domain>` and the session cookie is
    set for `TINY_DOMAIN` (ADR 23);
  - dev mode is forced off; the stack secret, admin email and SMTP
    settings are required (compose refuses to start without them);
  - the mock external API only starts with `--profile demo`;
  - containers restart unless stopped; logs are size-capped.
- **Mail over TLS**: `TINY_SMTP_TLS` = `starttls` (587), `tls` (465) or
  `none`. Without the variable, a stack-local host (loopback or a
  dotless compose service name) gets `none` and any other host gets
  `starttls`, so SMTP credentials don't travel in plaintext by default.
- **Container hardening**: the image runs as uid/gid 10001, not root,
  and ships `tzdata` (ADR 26) and the `sqlite3` CLI (backups).
- **Backups**: `deploy/backup.sh` snapshots every database with
  `VACUUM INTO` while the apps run, checks the copy, keeps 14 days
  locally. Shipping the snapshots off the VPS is required and
  documented (`docs/deployment.md`); automating it is on the backlog.
- **Raw mail** (ADR 32) is in tiny-crm's database, so its snapshot
  covers it (ADR 65; before, `.eml` files on the crm volume with an
  archive of their own).
- **Settings needed once a mailbox exists**: `TINY_CRM_SECRET_KEY`
  (back it up separately from the data; without it the stored
  passwords and tokens can't be decrypted) and `TINY_CRM_PUBLIC_URL`
  (the OAuth redirect URI). The VPS firewall must allow outgoing
  connections to the mail providers (IMAP 993/143, SMTP 587/465).

## Considered

- **A container platform with object storage and a CDN**: built
  around stateless containers, while the suite
  needs a local, persistent disk for its SQLite files.
- **A remote database (libSQL)**: would change every app's data layer
  for no other gain at this size.

## Consequences

- One machine is a single point of failure. That's acceptable for an
  internal tool at this size; restoring is "new VPS, restore the
  SQLite files, start". `docs/deployment.md` has the
  steps.
- Support mail is mostly text, a few KB to a few hundred KB per message; mails
  over 25 MB are skipped. Attachments aren't imported yet, so the crm
  database grows slowly. Watch the disk when attachment import lands.
- Volumes created by older, root-running images must be chowned to
  10001 once (documented).
- Scaling means a bigger VPS. If the suite ever needs more than one
  machine, the data layer has to move first (libSQL or Postgres), and
  the hosting decision should be revisited then.

## History

- 2026-12-19: accepted.
- 2026-12-19 (ADR 32): raw mail on the crm volume joined the backups;
  the secret key, the public CRM URL and outgoing mail ports became
  deployment requirements.
- 2026-12-22 (ADR 65): raw mail moved from the volume into the database.
- 2026-12-24: provider names removed for publication.
