# Plans

A plan is how a larger change starts: what we want, the options, the
steps. It is written **before** the work and kept afterwards, so the
reasoning behind a change can be found next to the ADR it led to.

Small fixes don't need a plan. Write one when a change spans several
crates or apps, needs a decision between options, or takes more than
one session.

## Lifecycle

```
proposed ──▶ in-progress ──▶ done
    │              │
    └──────────────┴──▶ dropped
```

1. **Plan** — create `docs/plans/<slug>.md` with `status: proposed`.
   Describe the goal, where we are, the options and the steps. Discuss
   and adjust it until it is agreed.
2. **Implement** — set `status: in-progress` and `started:` when work
   begins. Keep the plan current if the steps change; note deviations
   instead of silently rewriting history.
3. **ADR** — record the decisions the work settled in `docs/adr/`
   (new ADR or an amendment of an existing one) and list them under
   `adrs:` in the plan. The ADR is the lasting record; the plan explains
   how we got there. Link back from the ADR's Context to the plan.
4. **Done** — when the work is merged and the ADR is written, set
   `status: done` and `done:`. Leave the file where it is; don't delete
   finished plans.

A plan that is abandoned gets `status: dropped` and a one-line reason
in `notes:`. A plan that grows into its own project moves to that
repository: the file here keeps its frontmatter with `status: moved`
and a pointer to the new place. Steps deliberately left for later go into
[`../BACKLOG.md`](../BACKLOG.md).

## Frontmatter

Every plan starts with YAML frontmatter:

```yaml
---
title: Internationalization (English + German)
status: proposed        # proposed | in-progress | done | dropped | moved
created: 2026-12-18
started:                # date work began (in-progress)
done:                   # date finished (done)
adrs: []                # ADR numbers this plan produced, e.g. [30, 7]
notes:                  # optional: why dropped, what was deferred
---
```

Dates are `YYYY-MM-DD`. Field names and status values stay English
(they're machine-readable keys).

A plan is **done** only when `status: done`, `done:` is set **and**
`adrs:` names at least one ADR — or `notes:` says why no decision
needed recording.

## Index

Keep this table in step with the frontmatter.

| Plan | Status | ADRs |
|------|--------|------|
| [Internationalization (English + German)](i18n.md) | done | 30 (amends 4, 21, 23, 24) |
| [Tickets from email (IMAP in, SMTP out, multiple mailboxes)](email-tickets.md) | done | 32 (amends 24, 27) |
| [One suite process per org](instance-readiness.md) | proposed | — |
| [tiny-files: documents and files, attachable to any record](files.md) | in-progress | 36, 45, 62 |
| [Document viewer in tiny-files (preview in the browser instead of downloading)](document-viewer.md) | proposed | — |
| [Folder sync for tiny-files (DriveCraft as the client)](files-sync.md) | done | 80, 81, 83, 84 |
| [Permissions and roles across the suite (groups, capabilities, guests)](permissions.md) | in-progress | 37 (amends 24, 32) |
| [tiny-wiki: team wiki with links into the suite](wiki.md) | done | 34, 35 |
| [Suite-wide search (one search bar across all apps)](search.md) | done | 35 |
| [tiny-time: time tracking, employee pay models, hours for customer billing](time-tracking.md) | done | 38 |
| [Customer billing in tiny-orders (line items, rates, billing runs)](customer-billing.md) | in-progress | 39–43, 52–54 |
| [Command bar (slash commands in the search bar)](command-bar.md) | done | 35, 48 |
| [Small decision models for CRM flows (Laya and alternatives)](decision-models.md) | proposed | — |
| [CRM fields for sorting and deciding (tags, ticket category and priority, primary contact)](crm-fields.md) | done | 49 |
| [Settings per app and for the whole org](settings.md) | done | 51 |
| [Triage inbox for shared mailboxes (ticket or not, contact or not)](mail-triage.md) | done | 50 |
| [Payment reminders and recurring invoices in tiny-orders](reminders-recurring.md) | done | 57 |
| [Integrations, starting with meeting links and Brevo](integrations.md) | in-progress | 58 |
| [Bank matching in tiny-orders (import a statement, match payments to invoices)](bank-matching.md) | in-progress | 63 |
| [Quotes in tiny-orders (write, send, accept, turn into an invoice)](quotes.md) | done | [64](../adr/0064-quotes.md) |
| [tiny-mail: email for each person, with any provider behind it](mail.md) | in-progress | 77, 82 |
| [tiny-calendar: appointments, the team's dates, and phones in sync](calendar.md) | in-progress | 78, 79, 89, 90, 91, 92, 93, 94 |
| [Receipts, in a bookkeeping app of their own (tiny-books)](receipts.md) | done | 85, 86, 87, 88, 98, 102, 103, 104 |
| [Switch apps and areas on and off (per org)](switch-apps.md) | in-progress | 97 (amends 11) |
| [Shift rosters in tiny-time (who works when)](shift-roster.md) | in-progress | 99 |
| [The suite on the home screen: installable apps](installable-apps.md) | in-progress | 105 (extends 20), 106 |
