# Architecture Decision Records

Design decisions for the Tiny suite, recorded so they are remembered
and not re-litigated.

Each file starts with a short list: **Status** (proposed, accepted,
superseded), **Date**, and where it applies **Plan**, **Amends**,
**Extends**, **Uses**, **Amended by** and a **Note**. Then come
**Context** (why), **Decision** (what), **Considered** (the options not
taken, and why), **Consequences** (trade-offs) and, once it has changed,
**History** (what changed when, and why).

New decisions get the next free number: check the main branch on the
server too, not only your own. When a later ADR changes an earlier one,
the later one says "Amends" and the earlier one gets "Amended by".
Superseded decisions are marked, not deleted.

Larger changes start as a plan in [`../plans/`](../plans/README.md);
the ADR is written once the work settles the decisions, and the plan
is then marked done.

| # | Decision | Status |
|---|----------|--------|
| 1 | [Workspace & per-app crate triplets](0001-workspace-and-crate-structure.md) | accepted · amended by 28 |
| 2 | [Server-rendered UI, no JS build step](0002-server-rendered-ui-no-js-build-step.md) | accepted · amended by 74 |
| 3 | [Shared design language in `tiny-ui` (vendored Bulma)](0003-shared-design-language-in-tiny-ui.md) | accepted · amended by 28, 29, 31 |
| 4 | [Validation lives in the contract crates](0004-validation-in-contract-crates.md) | accepted · amended by 30 |
| 5 | [Interop: loose ids, read-time resolution via typed clients](0005-interop-loose-ids-read-time-resolution.md) | accepted |
| 6 | [Graceful degradation: hide dependent UI, preserve links](0006-graceful-degradation-hide-dependent-ui.md) | accepted |
| 7 | [CRUD UX: inline cells → modals → full page](0007-crud-ux-inline-cells-modals-pages.md) | accepted · amended by 29 |
| 8 | [Shared components served by `tiny-ui` (app picker, icons)](0008-shared-components-app-picker-and-icons.md) | accepted |
| 9 | [Mobile-friendly conventions](0009-mobile-friendly-conventions.md) | accepted · amended by 12, 29 |
| 10 | [MCP surface: read/create first, update/delete later](0010-mcp-surface-read-create-first.md) | accepted |
| 11 | [App picker lists only available apps](0011-app-picker-lists-only-available-apps.md) | accepted |
| 12 | [Mobile nav: burger menu with no-JS fallback](0012-mobile-nav-burger-menu.md) | accepted |
| 13 | [External orders sync: generic contract, read-only orders](0013-external-orders-sync.md) | accepted · amended by 18, 25 |
| 14 | [Local deployment: one parameterized Dockerfile + docker compose](0014-docker-compose-deployment.md) | accepted · amended by 22 |
| 15 | [Invoice integrity: per-year counters, draft-only deletion, currency-grouped totals](0015-invoice-integrity.md) | accepted · amended by 26, 39 |
| 16 | [Targeted interop fetches instead of full-collection scans](0016-targeted-interop-fetches.md) | accepted · amended by 25 |
| 17 | [Stack auth: dedicated tiny-auth app, magic links + codes, fail closed](0017-stack-auth.md) | accepted · amended by 21, 22, 23, 24, 68 |
| 18 | [Order sources: UI-configured fetch + push ingest](0018-order-sources.md) | accepted · amended by 22, 24, 25, 68, 75, 76 |
| 19 | [Dev toolbar: suite-wide dev-mode indicator with the latest sign-in link](0019-dev-toolbar.md) | accepted · amended by 21 |
| 20 | [App icons: one Feather glyph per app, registered in SUITE_APPS](0020-app-icons.md) | accepted |
| 21 | [Explicit dev mode: TINY_DEV is the only dev indicator](0021-explicit-dev-mode.md) | accepted · amended by 24, 30, 67, 68 |
| 22 | [Auth and ingest hardening: bounded code guessing, POST redeem, exact redirect origins, no credential spread](0022-auth-and-ingest-hardening.md) | accepted · amended by 68, 74 |
| 23 | [Single sign-on across hostnames: shared cookie domain, Secure by default, forwarded headers](0023-sso-across-hostnames.md) | accepted · amended by 30, 76 |
| 24 | [Caller identity in apps, admin-only configuration, audit log, user lifecycle](0024-caller-identity-roles-and-user-lifecycle.md) | accepted · amended by 30, 32, 37, 51, 73 |
| 25 | [Order provenance, keeping CRM links when the CRM is down, batched lookups, paginated fetch](0025-order-provenance-and-link-keeping.md) | accepted |
| 26 | [Invoice lifecycle: numbers on issue, one-way status, locked issued fields, business calendar, exact money](0026-invoice-lifecycle.md) | accepted · amended by 39, 54 |
| 27 | [Production: one VPS with Docker Compose and Caddy](0027-production-on-a-vps.md) | accepted · amended by 32, 65, 70, 73, 75 |
| 28 | [Shared web helpers in `tiny-core` / `tiny-ui`, web UI split into modules](0028-shared-web-helpers-and-module-layout.md) | accepted |
| 29 | [Shared UI baseline: visible errors, keyboard access, contrast, panels, a calmer look](0029-shared-ui-accessibility-and-panels.md) | accepted · amended by 31 |
| 30 | [Internationalization: Fluent messages, per-user language, coded errors](0030-internationalization.md) | accepted |
| 31 | [Visual style "Daylight": a light bar, a signal colour per app, lamps, figures in monospace](0031-visual-style-daylight.md) | accepted |
| 32 | [Email tickets: mailboxes, the mail pipeline, the outbox, mailbox access](0032-email-tickets.md) | accepted · amended by 37, 65, 68, 70, 76 |
| 33 | [Wizard for long forms](0033-wizard-for-long-forms.md) | accepted |
| 34 | [tiny-wiki: team wiki with links into the suite](0034-tiny-wiki.md) | accepted · amended by 37, 68, 74, 75 |
| 35 | [Suite-wide search](0035-suite-search.md) | accepted |
| 36 | [tiny-files: documents in folders, contents on S3](0036-tiny-files.md) | accepted · amended by 37, 67, 74, 76, 80, 81 |
| 37 | [Permissions: groups, capabilities, guests](0037-groups-capabilities-guests.md) | accepted |
| 38 | [tiny-time: time entries, timer, weekly submission](0038-tiny-time.md) | accepted · amended by 69, 75, 76, 82 |
| 39 | [Invoices with line items, recipients and tax cases](0039-invoices-with-lines-and-tax.md) | accepted · amended by 54, 69 |
| 40 | [Seller settings and billing details](0040-seller-settings-and-billing-details.md) | accepted · amended by 51 |
| 41 | [XRechnung as CII, written from the snapshot](0041-xrechnung-cii.md) | accepted |
| 42 | [Invoice PDF with Typst, as ZUGFeRD](0042-invoice-pdf-zugferd.md) | accepted |
| 43 | [Invoices by email, through a tiny-crm mailbox](0043-invoices-by-email-via-crm-mailbox.md) | accepted |
| 44 | [Nav groups, row controls and shared chrome keys](0044-nav-groups-and-row-controls.md) | accepted |
| 45 | [tiny-files: attachments on records, versions, trash, thumbnails](0045-files-attachments-versions-trash.md) | accepted · amended by 74, 80, 81 |
| 46 | [Record lists as cards on phones](0046-tables-as-cards-on-phones.md) | accepted |
| 47 | [Amounts typed in either language's notation](0047-amount-input-in-either-language.md) | accepted |
| 48 | [Slash commands in the search bar](0048-slash-commands-in-the-search-bar.md) | accepted |
| 49 | [Tags, ticket category and priority, ticket history](0049-crm-tags-ticket-category-priority-history.md) | accepted · amended by 71 |
| 50 | [Triage inbox for shared mailboxes](0050-triage-inbox-for-shared-mailboxes.md) | accepted · amended by 65, 66 |
| 51 | [Org settings in tiny-auth, one settings page per app](0051-org-settings-and-app-settings.md) | accepted |
| 52 | [The suite is licensed under the AGPL](0052-agpl-license.md) | accepted · applied by 72 |
| 53 | [The suite's public name: FemtoSuite](0053-name-femtosuite.md) | accepted |
| 54 | [Credit notes and payments; the status follows the balance](0054-credit-notes-and-payments.md) | accepted · amended by 69 |
| 55 | [Service types, bill rates and rounding in tiny-orders](0055-service-types-rates-rounding.md) | accepted |
| 56 | [Billing runs: hours from tiny-time become a draft invoice](0056-billing-runs.md) | accepted · amended by 75 |
| 57 | [Payment reminders and recurring invoices](0057-payment-reminders-and-recurring-invoices.md) | accepted |
| 58 | [Integrations: optional modules, marketing consent, Brevo sync](0058-integrations-modules-consent-brevo.md) | accepted |
| 59 | [Sign-in hardening: same-origin writes, invitations with a role, link requests per client address](0059-sign-in-hardening.md) | accepted · amended by 68, 73, 74 |
| 60 | [Review fixes, December 2026: guests and the CRM, invoice guards, reminders, mail that can't block or double](0060-review-fixes-2026-12.md) | accepted |
| 61 | [The same checks for people, agents and CI](0061-same-checks-for-people-agents-and-ci.md) | accepted |
| 62 | [A file uploaded to a record is visible to those who may read the record](0062-attachments-follow-the-record.md) | accepted |
| 63 | [Bank statements are imported and matched to invoices](0063-bank-matching.md) | accepted |
| 64 | [Quotes are documents of their own, locked and versioned](0064-quotes.md) | accepted |
| 65 | [Original mails are kept in tiny-crm's database](0065-raw-mail-in-the-database.md) | accepted · amended by 75 |
| 66 | [Triage inbox: blocked senders, bulk decisions, search](0066-blocked-senders-bulk-triage-inbox-search.md) | accepted |
| 67 | [tiny-files: a storage prefix per instance, and no start without a place for contents](0067-file-contents-per-instance.md) | accepted |
| 68 | [Secrets, tokens and who may use them](0068-secrets-tokens-and-who-may-use-them.md) | accepted · amended by 74 |
| 69 | [Credit notes add up to the invoice; hours are never guessed onto a customer](0069-exact-credits-and-no-guessed-customers.md) | accepted |
| 70 | [Background jobs hold a lease in the database](0070-job-leases.md) | accepted · amended by 73 |
| 71 | [Tags on tickets and deals](0071-tags-on-tickets-and-deals.md) | accepted |
| 72 | [A public repository: AGPL applied, website split off, built on fundament](0072-public-repository.md) | accepted |
| 73 | [More of fundament: drain on shutdown, logging, environment, upload staging; SMTP stays ours](0073-more-of-fundament.md) | accepted |
| 74 | [Security review before opening: no script from elsewhere, a content policy, and limits that hold under load](0074-security-review-before-opening.md) | accepted · amended by 76 |
| 75 | [Security review, second round: tokens kept as hashes, reads as the person, deleted mail gone, MCP behind a proxy](0075-security-fixes-second-round.md) | accepted |
| 76 | [Security review, the decisions: a domain of the suite's own, staff mail confirmed by the server, no internal addresses, tighter defaults](0076-security-decisions-before-opening.md) | accepted |
| 77 | [tiny-mail: an app of its own, starting with the domain assistant](0077-tiny-mail-domain-assistant.md) | accepted |
| 78 | [The suite keeps appointments itself, as iCalendar, through tiny-ical](0078-calendar-events-and-tiny-ical.md) | accepted |
| 79 | [tiny-calendar: who sees what, and how events are stored](0079-tiny-calendar-access-and-storage.md) | accepted |
| 80 | [tiny-files: a name is there once per folder](0080-unique-names-in-tiny-files.md) | accepted |
| 81 | [tiny-files: folders in the trash, modification time, SHA-1](0081-folder-trash-times-sha1.md) | accepted |
| 82 | [Email addresses are created through a contract, not through provider code](0082-addresses-through-a-contract.md) | accepted |
| 83 | [tiny-auth: device passwords](0083-device-passwords.md) | accepted |
| 84 | [tiny-files: folder sync through Nextcloud's interface](0084-folder-sync.md) | accepted |
| 85 | [tiny-books: an app of its own for receipts, seen by who handed them in](0085-tiny-books-receipts.md) | accepted |
| 86 | [A record's app can lock a file in tiny-files for good](0086-locked-files.md) | accepted |
| 87 | [E-invoices are read without a model and fill in a receipt's details](0087-reading-e-invoices.md) | accepted |
| 88 | [A month is handed over as a snapshot, and the tax adviser may read checked receipts](0088-monthly-handover-tax-adviser.md) | accepted |
| 89 | [The calendar's pages: one markup for grid and list, changes to a series, import](0089-calendar-pages.md) | accepted |
| 90 | [Reminders by mail: tiny-calendar decides, tiny-auth sends](0090-calendar-reminders.md) | accepted |
| 91 | [Subscribing to a calendar at a secret address](0091-calendar-feeds.md) | accepted |
| 92 | [Calendars on phones: CalDAV with a password per device](0092-calendar-on-phones-caldav.md) | accepted |
| 93 | [Invitations: guests beside the event, a copy with their yes](0093-calendar-invitations.md) | accepted |
| 94 | [The suite's dates in the calendar, events linked with records, events in the search](0094-suite-dates-and-links.md) | accepted |
| 95 | [Calendars kept elsewhere are taken time, and only their hours are stored](0095-calendars-kept-elsewhere.md) | accepted |
| 96 | [Booking pages: free times and nothing else, in the person's own calendar](0096-booking-pages.md) | accepted |
| 97 | [An admin switches off the apps the org doesn't use](0097-switching-apps-off.md) | accepted |
| 98 | [Outgoing payments go to tiny-books and find their receipts there](0098-outgoing-payments-find-their-receipts.md) | accepted |
| 99 | [Shift rosters: a draft for planners, a published week for the others](0099-shift-rosters.md) | accepted |
| 100 | [Page intros and empty lists: one look, whole sentences, a way on](0100-page-intros-and-empty-lists.md) | accepted |
| 101 | [Taking and swapping shifts: offered by people, decided by planners](0101-taking-and-swapping-shifts.md) | accepted |
| 102 | [A receipt is billed on as an invoice line, and only that line says so](0102-receipts-billed-on.md) | accepted |
| 103 | [A model reads receipts only when a person asks, with the organisation's own key and within limits](0103-reading-receipts-with-a-model.md) | accepted |
| 104 | [One mailbox brings receipts in, and nothing in a mail is trusted](0104-receipts-by-mail.md) | accepted |
| 105 | [Every app can be put on the home screen, each by itself](0105-installable-per-app.md) | accepted |
| 106 | [An installed app brings its own back button and a way out of files](0106-without-the-browsers-buttons.md) | accepted |
| 107 | [Optional fields of a form are folded](0107-folds-for-optional-fields.md) | accepted |
