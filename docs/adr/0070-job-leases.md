# 70. Background jobs hold a lease in the database

- Status: accepted
- Date: 2026-12-24
- Amends: [ADR 27](0027-production-on-a-vps.md), [ADR 32](0032-email-tickets.md)
- Amended by: [ADR 73](0073-more-of-fundament.md)
- Plan: [instance-readiness.md](../plans/instance-readiness.md), item 3

## Context

The IMAP poller and the purgers of tiny-files and tiny-wiki assumed they
were the only process on their database. During an update without
downtime there are two. Two pollers fetch the same mail and move it on
the server under each other's feet.

## Decision

- `tiny_core::lease`: a row in the app's `job_leases` table (name,
  holder, expiry), taken with one atomic statement, renewed every 15
  seconds, removed at the end, and free for others 60 seconds after its
  holder died. Each app that needs it creates the table in a migration.
- Leases are held **per run**, not for the life of a process, so nothing
  has to be handed over at a swap.
- Who holds which:

| App | Lease | Covers |
|---|---|---|
| tiny-crm | `mail.fetch:<mailbox id>` | one round for one mailbox, by the poller or by "Fetch now" (which answers that a fetch is running) |
| tiny-crm | `mail.housekeeping` | the hourly import of raw mail files and the clean-up of dismissed mail |
| tiny-files, tiny-wiki | `trash.purge` | emptying the trash |

- Jobs that already claim their rows (the outbox, ADR 60; the Brevo
  sync, ADR 58; recurring invoices and reminders, ADR 57) need no lease.
- A lease saves double work. It is no guarantee: a process that hung for
  over a minute may go on next to the new holder. Jobs stay safe to run
  twice (a mail is stored once per mailbox, by its Message-ID).

## Consequences

- The release before this one knows no leases: in the first update to
  it, old and new poll side by side, as before.
- After a crash in the middle of a fetch, that mailbox pauses for up to
  a minute.
