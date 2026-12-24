---
title: One suite process per org — what the apps need for hosted instances
status: proposed
created: 2026-12-19
started:
done:
adrs: [70, 73]
notes: Split from the multi-org hosting plan on 2026-12-21. This part is what the apps need; the hosting itself (servers, domains, replicas, the control plane) is planned with the platform that runs it.
---

# One suite process per org

## Goal

Each org gets its own copy of the suite at `<app>.<org>.<domain>`.
Whoever hosts it, a single VPS (ADR 27) or a platform with many orgs
per server, must be able to start a new release next to the old one,
switch over and roll back without downtime or manual work. This plan
is what the apps need for that.

## Where we are

- ADR 27: one VPS runs the whole stack with Docker Compose and Caddy,
  one subdomain per app (`crm.<domain>`, …). The session cookie is set
  for the shared domain (ADR 23).
- State lives in SQLite files, one per app (ADR 1).
- Every per-deployment setting is already an environment variable:
  public URLs, peer URLs, stack secret, cookie domain, SMTP, admin
  email, timezone. **The apps don't need a tenant concept to run once
  per org.** What they lack is what a zero-downtime swap needs (see
  "What the apps need").
- Periodic jobs run in only one process at a time: they hold a lease
  or claim their rows (ADR 70, 60).

## Decisions (proposed)

| # | Decision | Why |
|---|---|---|
| H1 | **One instance per org**, no `org_id` in any table. | The apps are built for one org (four SQLite files). Separation is strong: separate auth database, users, cookies and backups. Deleting or exporting an org means handling its files. A bug only ever affects one org. |
| H2 | **Decided (2026-12-19): one container per org, a new `tiny-suite` binary** that runs all the apps in one process. Inside the container each app keeps its usual port on loopback, and peers call each other there. From outside there is one public port: every app hostname is routed to it, and tiny-suite dispatches by the `Host` header. The four separate images remain for local dev and self-hosting (ADR 14, 27). | A host then runs one container plus one data directory per org and needs no "multi-service instance" concept. There is one blue/green swap per org instead of four, and one process uses less memory than four. Each app crate already exposes its router, so the binary is mostly wiring. Trade-offs: see "Why one process". |
| H3 | **Addresses `<app>.<org>.<domain>`**. The cookie domain is `<org>.<domain>`. The bare `<org>.<domain>` redirects to CRM (a launcher page later). | No app code changes: ADR 23 already works this way with a different cookie domain. Cookies of one org never reach another. Path prefixes (`<org>.…/crm/`) would mean rewriting every link, redirect and HTMX target. |
| H6 | **Blue/green updates on the same data directory**, migrations only add things, rollback means starting the old image. | Daytime releases without downtime. SQLite allows several processes on one file on one machine. |

## Why one process (H2)

Updating one app means swapping the whole suite for that org. In
practice that costs little:

- **No downtime.** The new container starts next to the old one and
  takes over, so users don't notice whether one app or all four
  restarted.
- **Little extra work.** Rust starts in milliseconds, and only
  databases with new migrations change. The image is downloaded once
  per host for all its orgs.
- **No version matrix.** The apps always ship as a set that was tested
  together. Their calls to each other (contacts on orders, tasks on
  companies) never have to work across mismatched versions. With
  separate containers they would have to, in both directions.

What we accept:

1. **Releases are coupled.** A fix in one app ships with whatever the
   others have on `main`. Shipping it alone needs a release branch and
   a cherry-pick. A risky change in one app holds the whole suite in
   the test ring.
2. **Larger blast radius.**
   - A panic in a handler only fails that request.
   - An out-of-memory kill, a deadlock or a failed start takes down
     all four apps of that org.
   - The memory limit covers the suite as a whole, so one app growing
     squeezes the others.
3. **Every release restarts all four apps of every org.** That is
   harmless with blue/green, just noisier in monitoring.

The apps already share `tiny-core`, `tiny-ui` and the client crates in
one workspace, so their releases are coupled in practice anyway.
**Splitting stays possible:** the four separate images remain
buildable, so one app can become its own container later if it needs
to move faster.

## One hostname per app (H3)

Decided on 2026-12-20: **one hostname per app** (H3 stays). Path prefixes
   (`<org>.<domain>/crm/…`) would touch about 150 `format!("/…")`
   calls in 31 files, about 320 other root-relative literals and about
   54 redirects. They would also touch the wiki editor's `fetch('/web/…')`,
   the `/static/…` assets, the auth middleware's path exemptions, and
   wiki links and search hit paths. Worse, every app would share one
   origin: an XSS in the wiki (user content, public share links) would
   run on the same origin as the CRM. The DNS and certificate count is
   solved at the hostname level instead: a wildcard record
   `*.<org>.<domain>` and a wildcard certificate (DNS-01) or Caddy's
   on-demand TLS. Short addresses to type come from redirect-only
   paths ("What the apps need", item 6).

## What the apps need

These changes also make the single VPS from ADR 27 safer:

1. **`tiny-suite` binary**:
   - starts the four routers in one process;
   - peer URLs default to loopback;
   - one public listener that dispatches to the apps by `Host` header
     (`crm.<org>.<domain>` → CRM, …); the apps' own ports stay on
     loopback for peer calls;
   - one `/api/v1/health` per app as today, plus a combined suite health
     check on the public listener: 200 only when every app can serve;
   - `TINY_DATA_DIR` sets the location of all databases, because the
     apps share one environment there and `TINY_DB` and `TINY_ADDR`
     are single names (each app's `main.rs` reads them; the libraries
     don't);
   - process-wide state is shared by the apps:
     `tiny_core::org::CURRENT` holds the same values whoever writes it
     (since 2026-12-24 also the logo's full URL).
2. **Graceful shutdown: done (2026-12-25, ADR 73)**, with fundament's
   `serve` instead of axum's `with_graceful_shutdown`
   (`tiny_core::serve`). On SIGTERM an app
   - answers its health check with 503 (`status: "draining"`) at once
     and keeps serving for `TINY_SHUTDOWN_DELAY_SECS` (5), so the proxy
     can switch;
   - then stops accepting and finishes running requests, for at most
     `TINY_SHUTDOWN_GRACE_SECS` (15);
   - waits up to 5 s for a mail on its way and gives back its job
     leases.

   That makes about 5 s for a usual stop and 25 s at most; whoever
   stops the process must wait that long before killing it (the
   production overlay: 30 s). Differences from what this plan said
   first: two variables instead of `TINY_SHUTDOWN_TIMEOUT_SECS`, and the
   pools are not closed explicitly (SQLite recovers its write-ahead log
   on the next open). The combined suite health check of item 1 has to
   turn 503 the same way.
3. **Job leases: done (2026-12-24, ADR 70).** `tiny_core::lease` with a
   `job_leases` table per app: the IMAP poller (per mailbox) and its
   hourly housekeeping, and the trash purgers of tiny-files and
   tiny-wiki. The outbox, the Brevo sync and recurring invoices claim
   their rows instead. A new periodic job must do one or the other.
4. **Migrations only add things**:
   - **done (2026-12-21):** a lint in the tests
     (`crates/tiny-core/tests/migrations_only_add.rs`) rejects dropping
     or renaming columns and tables, and adding a required column
     without a default, unless the migration carries the line
     `-- only-add: exempt, <reason>`. Four older table rebuilds predate
     the rule and are listed in the test;
   - **done (2026-12-21):** the migrator runs with
     `set_ignore_missing(true)` (`tiny_core::db::init_pool`, for every
     app), so an older image (rollback) starts against a database that
     has newer migrations instead of refusing. A migration it knows with
     changed contents is still refused.
5. **Version in health**: report the build version or git hash in
   `/api/v1/health`, so whoever runs the instance can see what's
   running.
6. **Root redirect**: auth (or Caddy) sends `<org>.<domain>` to CRM, and
   `<org>.<domain>/<app>/…` to `<app>.<org>.<domain>/…` (redirects only; the
   apps keep serving at `/`; see "One hostname per app").

## Capacity (to measure)

Rust apps idle at tens of MB, not hundreds. Measure `tiny-suite`
under realistic data, plan with that number plus room for one extra container during a
swap, and keep each host at most 80 % full. Expect many dozens of orgs
on an 8 GB instance. There is no virus scanner until attachments
arrive (email plan, later).

## ADRs to write

- amendments to ADR 14 (`tiny-suite` binary) and ADR 23 (cookie domain
  per org);
- one for migrations that only add things (job leases have theirs: ADR 70).
