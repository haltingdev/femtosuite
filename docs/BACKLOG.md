# Backlog

Open work that has been decided but not done yet. Remove an item when
it ships (and mention the ADR that records it, if any).

## Next up (priority)

Nothing at the moment. The last items shipped as ADR 66 (triage inbox)
and ADR 71 (tags on tickets and deals).

## Review findings (2026-12-21)

From a security, architecture and bug review done by reading code
only; nothing was run. "(checked)" means the code was read a second
time after the first finding; everything else comes from one pass and
should be confirmed before fixing.

- [x] (ADR 60) **High: guests in tiny-projects can read the whole CRM**
  (checked). `CrmLink` uses the stack secret
  (`tiny-projects/src/crm.rs:60`), and `crm_pickers`
  (`web/mod.rs:107-125`, called from `web/modals.rs:47`) loads all
  contacts and deals for the task form with no guest check. A guest
  can also set any `crm_contact_id` / `crm_deal_id` over REST and MCP
  and read the names back (`api.rs:162-194`). ADR 37 says the CRM is
  closed to guests and cross-app reads act as the signed-in user, as
  tiny-crm does for linked tasks.
- [x] (ADR 59: unsafe requests with the session cookie must be same-origin; not tried in a browser yet) **High once hosted, medium on one VPS: no CSRF defence beyond
  `SameSite=Lax`** (checked: no token and no `Origin` /
  `Sec-Fetch-Site` check in any crate). The session cookie carries
  `Domain=<TINY_COOKIE_DOMAIN>` (`tiny-auth/src/lib.rs:105-115`), so
  every host under that domain receives it and can forge form posts
  such as `/admin/users/{id}/role`. With `<app>.<org>.<domain>` all
  orgs are same-site unless the domain is on the Public Suffix List.
  Login CSRF on `POST /redeem` remains too (`web.rs:234-268`), which
  ADR 22 says is closed.
- [x] (ADR 65: raw mail is in tiny-crm's database; ADR 67: tiny-files
  refuses to start without a bucket or a folder named on purpose) **High once hosted: files on the volume.** Only the SQLite
  files and the bucket survive a move on the hosting
  platform. tiny-files falls back to local `tiny-files-data`
  when `TINY_FILES_S3_BUCKET` is unset (`store.rs:51-60`): refuse to
  start that way when hosted.
- [x] (ADR 59: an invitation carries its role) Invited users always start as members (checked,
  `tiny-auth/src/service.rs:205`): an invite carries no role, so a
  guest has member access until an admin demotes them.
- [x] (ADR 62: tiny-files asks the record's app as the signed-in user) Attachments ignore the owning record's access rule: a file
  attached to a record is `attachment_only` with no folder
  (`tiny-files/src/service.rs:157`), so every member can list,
  download, find in search and trash it
  (`api.rs:324-334, 449-461`). Documented in ADR 45, contradicts
  ADR 37.
- [x] (ADR 59, 68: counted per email and client address, others' requests no longer end a person's link; 20 mails per email in all remain a bound) Sign-in lockout: link requests are capped per email regardless
  of requester and each retires the previous token
  (`tiny-auth/src/service.rs:108-114`); no per-IP limit.
- [x] (ADR 68: refused on requests through a reverse proxy, at least 32 characters, rotation with `TINY_STACK_SECRET_PREVIOUS`. Decided 2026-12-24: no scope per app, because one process per org would hold every app's secret anyway) The stack secret is one credential for everything, accepted on
  every public listener (`tiny-auth-client/src/middleware.rs:76-79`),
  with no per-app scope, rotation or minimum length.
- [x] Invoices:
  - (fixed, ADR 60; since 2026-12-24 also in tiny-projects-api, tiny-time-api and for wiki share links) `is_valid_date` accepts `2027-02-30` (checked,
    `tiny-orders-api/src/types.rs:586-597`): such an invoice drops out
    of the overdue list (`invoices.rs:384`) and yields invalid
    XRechnung XML (`einvoice.rs:91`) after it is locked.
  - (fixed, ADR 60: drafts only, and triggers guard issued invoices) `delete_invoice` is `DELETE … WHERE id = ?1` with no status
    condition (checked, `tiny-orders/src/db.rs:440`); `delete_draft`
    (`billing.rs:236`) and the error paths at `invoices.rs:77-82,
    188-193` can delete an invoice issued in between. No trigger
    guards the header columns.
  - (fixed, ADR 60: expected level, seven days between levels, a claim before sending) A repeated reminder request sends the next dunning level: no
    expected level and no minimum gap (`invoices.rs:406-470`).
  - (fixed, ADR 60) Cancelling a draft never unbills its time entries
    (`invoices.rs:215-217`); the hours stay billed on a non-invoice
    and an order-based draft blocks its order.
  - (fixed, ADR 60: the stack only) tiny-time's `unbill` / `mark-billed` accept any holder of
    `orders.invoices.issue` with any invoice id
    (`tiny-time/src/access.rs:50`, `service.rs:460-480`); they only
    need to accept the stack.
  - (fixed, ADR 69: a credit note's tax is what is still missing) Partial credit notes are limited by net per tax group while tax is
    rounded per document, so they can credit a cent more or less than
    the invoice gross (`tiny-orders-api/src/invoice.rs:578`).
- [x] (ADR 60: skipped after three polls, 100 ids, one task per mailbox; ADR 68: across mailboxes only participants and the team thread. That skipped mails show only in the log is an entry of its own below) Mail ingest: any error aborts the round before `advance()`
  (`tiny-crm/src/mail/fetch.rs:156-157`), so one mail that always
  fails blocks its mailbox for good; `find_thread` / `find_waiting`
  bind every referenced id uncapped (`ingest.rs:255-316`); the poller
  runs all mailboxes in one task. Threading trusts `In-Reply-To` /
  `References` across mailboxes with no sender check.
- [x] (ADR 60: the outbox claims a mail before sending and the inbox insert is guarded; ADR 70: leases for the poller and the purgers) Jobs without a lease, which the instance-readiness plan says
  don't exist: the IMAP poller (`fetch.rs:208-215`), the outbox
  (`outbox.rs:182-205`, sends twice with two processes or after a
  crash before the update), the files and wiki purgers.
  `inbox_mails(mailbox_id, message_id)` is not unique.
- [x] (ADR 60: WAL, busy timeout, `begin_write`) SQLite: no `journal_mode` or `busy_timeout` set
  (`tiny-core/src/db.rs:28-29`) and deferred read-then-write
  transactions; the only-add lint is syntactic (misses unique indexes,
  data rewrites, new enum values).
- [ ] (Fixed: the logo's full URL everywhere; ADR 68: the auth client is closed without `TINY_AUTH_URL`; ADR 67: a blob prefix per instance. Open: `TINY_DB` / `TINY_ADDR`, which matter only once one process runs several apps, so they belong to `tiny-suite` in the [instance-readiness plan](plans/instance-readiness.md), item 1) One process per org: `tiny_core::org::CURRENT` is written with a
  relative path by tiny-auth and an absolute URL by the others;
  `TINY_DB` / `TINY_ADDR` are single names; `AuthClient::from_env()`
  fails open when `TINY_AUTH_URL` is unset. Blob keys have no
  per-instance prefix, so two orgs on one bucket delete each other's
  content on purge (`tiny-files/src/store.rs:87, 132`).
- [x] (fixed: billable hours are 503 while an app they need is down; ADR 69: so are reports by customer and the hours panels) Billing run with tiny-projects unreachable bills a partial set
  or the wrong customer (`tiny-time/src/names.rs:29-70`). The reports
  by customer and the hours panels guessed too.
- [x] (ADR 68) Order sources: sync endpoints have no capability check; a
  changed `base_url` keeps the stored token; the ingest token cannot
  be rotated.
- [x] (ADR 60) Build and CI: `.dockerignore` lets `deploy/.env` and
  `tiny-files-data/` into the build context; `ci.yml` has no
  `permissions:` block and pins actions by tag; `rclone:latest`,
  `rustfs:latest`.
- [x] (ADR 68: hashed, shown once, listed to members only) Wiki share tokens are stored in plaintext and listed to guests
  who see the page.
- [ ] Mails skipped after three failed imports are only in the log and
  the table `mail_ingest_failures`: list them on the mailbox's page,
  with a way to try again. Left out of the fixes of 2026-12-24 because
  it is a new screen, not a bug.
- [ ] tiny-files: `purge` deletes blobs after its transaction. An upload
  of the same content that is stored and checked (`ensure_blob`) just
  before that loses its blob. A narrow window (found by reading,
  2026-12-24).

## Security review (2026-12-25)

Done by reading the code of all apps before the repository opens
(ADR 72); nothing was run against a live instance. Eight findings were
fixed at once and are in
[ADR 74](adr/0074-security-review-before-opening.md). Open:

- [x] **Look at the apps in a browser with the content policy on**
  (ADR 74), 2026-12-25, signed in through tiny-auth: sign-in by code
  (a wrong one, then the right one), uploads and a new version in
  tiny-files, the attachments panel on a CRM ticket (upload, pick from
  documents, detach), a ticket note, modals in the CRM and projects,
  order sources with their confirm dialogs, tiny-time's week grid and
  timer, the wiki editor with its block menu. No policy violation.
  Found and fixed: `Referrer-Policy: same-origin` made the browser send
  `Origin: null` with the panel's uploads, so tiny-files refused them.
  Not tried: tiny-auth's admin dialogs with users in them, sending
  mail, invoices and quotes beyond loading their lists.
- [ ] **Existing wikis:** subpages that a trash before ADR 74 moved out
  of a restricted page stay unrestricted. Nothing can find them
  afterwards; say so in the release notes.
- [x] (ADR 75) Fixed in a second round on 2026-12-25: formulas in
  tiny-time's CSV exports; the billing preview reading as the person;
  order sources (reads need the capability, ingest tokens as hashes,
  one answer for unknown source and wrong token); `deploy/backup.sh`;
  raw mail deleted with its ticket, IMAP timeouts, a daily limit per
  mailbox; tiny-auth's shared routes behind a session and the command
  cache's cap; `class` in wiki pages and MCP edits under the person's
  name; MCP error texts and allowed hosts (confirmed: `/mcp` answered
  403 under a public host name before); capabilities dropped in the
  containers, dependabot for the editor, checksums in `scripts/kosit.sh`
  and `scripts/pdfa-check.sh`.
- [ ] Left from that round:
  - order sources' fetch tokens are stored as they are; sealing them
    needs a key for tiny-orders (ADR 75, "Considered");
  - `read_only` for the app containers, and the compose images pinned
    by digest (`rustfs`, `curl`, `caddy`, `python`): needs a Docker host
    to try;
  - the REST answer of a mailbox fetch doesn't say "paused"; old rows
    of `mailbox_daily_usage` are never pruned;
  - hours on a quote's project and the rates pages still read tiny-time
    with the stack secret;
  - the command cache still keeps an entry for a request without a
    valid session (capped now).
- [x] (ADR 76) Decided and done on 2026-12-25: a domain of the suite's
  own (docs); staff rights by mail only with the receiving server's
  `dmarc=pass`; no internal addresses for mailboxes and order sources;
  tiny-files with a 50 GB quota, 1 GB a file and no guest uploads by
  default; nobody approves their own week and booking needs sight of
  the project; a refused wiki trash names the subpages in the way.
- [ ] Left from that:
  - try staff mail against live Google and Microsoft mailboxes (the
    header forms are from their documentation), and mail inside one
    Microsoft tenant;
  - a field for the authserv-id on the mailbox form, and a warning at
    startup for mailboxes and sources that point at internal addresses;
  - tiny-auth's own SMTP host isn't checked for internal addresses (the
    operator sets it);
  - a task of a hidden project without a project can still be booked;
  - trashing a blocking subpage first doesn't unblock its parent.

## New apps

- [ ] tiny-files: see [plans/files.md](plans/files.md). Steps 1–3 are
  done (ADR 36, 45: documents, attachments on records with the shared
  panel in CRM, projects, wiki and on tiny-orders invoices, versions,
  trash, thumbnails). Next:
  - step 4, email attachments in tickets; step 5, locked invoice files;
  - moving several files at once from the listing (files move since ADR
    45, folders since ADR 80);
  - links of deleted records stay, and their uploads are visible to
    admins only (ADR 62) while they count against the quota; a cleanup
    needs the record apps to report deletions.
- [ ] tiny-files document viewer, **goal: v2**: see
  [plans/document-viewer.md](plans/document-viewer.md) (proposed).
  - v1: PDF, images, text, media, `.eml` and Range requests; needs no
    new service.
  - v2: Office files through one Gotenberg sidecar per host.
- [ ] Try DriveCraft with tiny-files on Windows and Linux. Folder sync is
  done ([plans/files-sync.md](plans/files-sync.md), ADR 80, 81, 83, 84),
  but was only tried on macOS, and the page `/sync` says so
  (`sync-untested`). Also not tried: the released app package, "Add
  account" in its window, and a real Office program. When it works,
  remove or change that sentence.
- [ ] tiny-time follow-ups (the plan is done, ADR 38):
  - a service type per row in the week grid, if people book many
    hours there that need one (the entry form and the timer have the
    picker, ADR 55);
  - time entries in the suite-wide search;
  - CRM company/contact pickers on entries (the fields exist in the
    API).
- [x] (ADR 99, ADR 101) **Shift rosters in tiny-time**
  ([plans/shift-roster.md](plans/shift-roster.md)): planning, publishing,
  the usual week, warnings, and taking and swapping shifts.
- [ ] tiny-crm company page (ADR 49 follow-ups): it shows contacts,
  tickets, deals and hours; orders and invoices per company are still
  missing (tiny-orders needs a lookup by CRM company).
- [ ] Customer billing in tiny-orders: see
  [plans/customer-billing.md](plans/customer-billing.md). Steps 1–6
  (lines, tax cases, seller and billing details, XRechnung, ZUGFeRD PDF,
  sending by email, credit notes and payments, service types, rates,
  rounding and billing runs; ADR 39–43, 54–56) are done. Next:
  - step 7 (later): dunning by email, recurring invoices, DATEV export,
    the EC Sales List export;
  - for the tax adviser: the title "Rechnungskorrektur" and the credit
    note's payment text (ADR 54), with the tax notes' wording;
  - open from step 3: tiny-time statements as a server-side PDF (today
    they print through the browser).
- [ ] **Hours to invoice** (billing runs, customer-billing plan step 6,
  B9): done in ADR 56 (preview, draft, entries marked billed and given
  back, MCP `billing_preview`). Still open: start a run from a project
  or a contact with the filters set.
- [ ] **Quotes** (Angebote) in tiny-orders: see
  [plans/quotes.md](plans/quotes.md). The first version is done
  (ADR 64), including its UI review. Open: send one with a real mailbox,
  and attach a file with tiny-files running. It has:
  - the invoice's line editor, tax cases, PDF and sending by email,
    with an own number range and a "valid until" date;
  - status draft, sent, accepted, declined, expired; a sent quote is
    locked, and a change makes a new version;
  - an accepted quote becomes an invoice draft in one step, and
    optionally a project; it links to its CRM deal.
  - Later: accepting online through a link; part and down-payment
    invoices need a plan of their own.
- [ ] **Receipts** (Belege) in tiny-books, files in tiny-files: see
  [plans/receipts.md](plans/receipts.md). All steps are done (ADR 85
  to 88, 98, 102 to 104): handing in, typing in, checking, locked originals,
  reading e-invoices, the monthly ZIP, read access for the tax adviser,
  outgoing bank payments with the list "paid, but no receipt", billing a
  receipt on to a customer, reading photos and plain PDFs with the
  organisation's own key, and a mailbox that
  brings receipts in. Still to try: the public XRechnung samples in both syntaxes,
  e-invoices of real suppliers, whether a tax adviser can work with the
  ZIP's columns, how well payments find their receipts with a real
  statement, and photos of restaurant and fuel receipts and in foreign
  currency, plain PDF invoices with the real provider, and a real mailbox. Before billing on is advertised,
  a tax adviser has to say how costs that are passed on are taxed. Photos from
  an iPhone's camera arrive as JPEG (tried 2026-12-28); ones picked from its
  library are still to try, and Android. The tax figures and the DATEV
  export below go into tiny-books too. First version:
  - get them in: upload, phone photo, or mail to a receipts mailbox;
  - read supplier, date, amounts and tax from XRechnung and ZUGFeRD
    files; for photos and plain PDFs a model suggests them and a person
    confirms. That is an optional module like Brevo: without it they are
    typed in, and the provider can be changed. The app checks that net
    and tax add up to the total;
  - a category, the tax case (reverse charge for foreign services is
    common), open or paid with the payment date and amount, and an
    optional project link;
  - keep the original file unchanged and locked, in the format it
    arrived in (tiny-files step 5, extended to receipts);
  - hand over a month as a ZIP with a list (CSV).
  - Before a customer switches reading on: a data processing
    agreement with Mistral (storage, retention, training), and a guide for
    getting a key.
  - Later for mail (ADR 104): signing in with Google or Microsoft, which
    Microsoft 365 needs; invoices that are only in the text of a mail; giving
    a receipt to the member who forwarded it, once the sender is verified.
  - Later for reading: a key that comes with a hosted version
    (ADR 103), and other candidates. Looked up 2026-12-22: open image
    models at Infomaniak (its FAQ still doubts image input).
    `scripts/receipt-spike` compares them with Mistral OCR, which costs $5
    per 1,000 pages with the fields read out (2026-12-28).
  - For the tax adviser: whether the photo may replace the paper.
  - Not planned: approvals, travel expenses. Bank matching has its own
    entry under "Winning small teams and freelancers".
  - Later: a list of receipts of customer projects that are not billed on
    yet. tiny-orders alone knows what is billed (ADR 102), so it needs a
    call there for many receipts at once.
  - Check the archiving rules (GoBD,
    retention) with them before advertising them.
- [ ] **Tax figures for freelancers** in tiny-books, as reports. Needs a
  plan first, and payments (customer-billing plan step 4) and receipts.
  Single-entry only; companies that need a balance sheet use the DATEV
  export. First version:
  - a company profile in the seller settings: small business (§ 19
    UStG), EÜR with VAT, or balance sheet (no tax figures, DATEV only);
  - the EÜR (income minus expenses) for a year, by payment date, laid
    out like the official form, with every figure traceable to its
    invoices and receipts;
  - the figures for the VAT return (UStVA) per month or quarter, by
    payment or by invoice date as the tax office agreed, including
    reverse charge on received services;
  - a warning near the small-business limits;
  - a simple equipment list with depreciation; home office, private use
    and other special cases as manual entries.
  - Not planned: double-entry bookkeeping, income and trade tax returns,
    payroll.
  - To decide in the plan: how figures reach ELSTER. Typing them in
    comes first; then an XML file to upload, or sending directly
    through ERiC (needs a developer registration and a manufacturer
    ID).
  - The forms and limits change every year, so keep them as data per
    tax year and plan the yearly update. Have a tax adviser review the
    figures before release.
- [ ] **DATEV export** in tiny-books, brought forward from the
  customer-billing plan's step 7; needs credit notes (step 4). For the
  tax adviser, no double-entry bookkeeping of our own:
  - a booking batch (Buchungsstapel, CSV) of issued invoices and credit
    notes for a period, plus their PDFs as a ZIP;
  - settings: adviser and client number, chart of accounts (SKR03 or
    SKR04), a revenue account per tax case and rate, customer accounts;
  - warn when a period is exported twice or has invoices without an
    account.
  - receipts too, once they exist, so it covers income and expenses.
  - To decide: whether payments are included. Check the format and the
    account mapping with a tax adviser, with a real test import.
- [ ] tiny-wiki after v1 (ADR 34): images inline in pages, uploaded to
  tiny-files from the editor (pages have the attachments panel, ADR 45);
  detail pages for deals and tasks so wiki links and search hits have a
  page to open (they open the edit form or list now; invoices have
  theirs since ADR 39, companies since the ADR 49 follow-ups).
- [ ] Wiki editor follow-ups (ADR 34): paste a suite URL to get a link
  chip (the rendered page already does this), open a chip's record on
  click. Check the slash menu and picker with a screen reader. Page
  tree: a drawer for it on phones (today narrow screens use "Pages").
  Editing in place: the cursor lands a few characters early on task
  list lines (the editor's checkboxes are wider than the page's).
- [ ] Reminders and recurring invoices, later (ADR 57): mail texts
  editable per language (for invoices too), optional fees and default
  interest, the overdue list and series in the MCP tools.
- [ ] Wiki comments and conversations: comment on a page or on a
  selected passage (anchored in the text, Notion/Google Docs style),
  reply in threads, resolve and reopen, @-mention suite users with a
  notification, and a "Discussions" panel per page. Open questions
  first: where comments live when the passage is edited or deleted,
  whether share-link readers see them (probably not), notifications
  without a notification service yet (email? in-app?), and MCP tools
  so agents can read and answer threads.

## Going open source

Prepared on 2026-12-24 (ADR 72): `AGPL-3.0-only`, `LICENSE`,
`CONTRIBUTING.md`, `SECURITY.md`, `NOTICE.md`, the source link on every
page, the website in its own repository, a repository with one commit.

- [ ] **Before the repository is opened**: an independent security
  review of the code that becomes visible; a build and a start from an
  empty machine without any of our keys; a last look for secrets,
  names and private data in every file; then an explicit yes.
- [x] A file with the full licence texts of everything an app ships
  (Rust crates, the wiki editor's packages, fonts, vendored assets):
  `crates/tiny-ui/assets/licences.txt`, written by
  `scripts/licences.mjs`, checked by `scripts/ci.sh licences`, served at
  `/static/licences.txt` and linked at the foot of every page. Not in
  it: the Debian packages of the image's base layer, which keep their
  texts in the image under `/usr/share/doc`.
- [x] (ADR 74) htmx is vendored in tiny-ui: an instance loads no
  script from elsewhere.
- [x] **More of fundament** (2026-12-25, ADR 73): `serve` with a drain
  on shutdown and a health check that turns 503, `telemetry` (audit
  lines carry `log="audit"`), `config::Env` (an empty variable counts
  as unset) and `upload::stage` are in.
- [ ] **What ADR 73 left open**:
  - SMTP from `fundament-mail` once it no longer fixes lettre's crypto
    provider and roots (0.7.0 switches on `ring` next to our
    aws-lc-rs, and rustls then picks no default provider);
  - until then, our own rule for "needs reconnect" could go by the
    reply code (530, 534, 535, 538) instead of the error's text;
  - fundament's content sniffing (HTML and XML as `text/plain`) in
    tiny-files, or not;
  - the health check's 503 during a drain is logged as an error by the
    request trace: leave health checks out of it;
  - tell the hosting platform about the drain (503 `draining`, up to
    25 s per stop) and the log format before the next release.
- [ ] **Dependabot after opening**: `.github/dependabot.yml` is left out
  until the repository is public, because pull requests on the private
  repository keep earlier snapshots reachable. Add it again then:
  weekly for `github-actions`, `cargo` (limit 3) and `npm` in
  `/crates/tiny-wiki/editor` (limit 3), as ADR 61 and ADR 75 describe.
- [ ] **Drop the `katex` override** in `crates/tiny-wiki/editor/package.json`
  once `micromark-extension-math` allows katex 0.18.2 or later itself: its
  3.1.0 asks for `^0.16.0`, which has an open advisory
  (GHSA-238p-pmpm-9mq7). The wiki's bundle contains no KaTeX.
- [ ] **Name** (ADR 53, accepted: FemtoSuite): trademark check (DPMA,
  EUIPO) before public use; a plan for the rename (crates, images, `TINY_*`, cookies,
  databases, volumes, running instances, the default of
  `TINY_SOURCE_URL`), agreed before anything changes.

## Winning small teams and freelancers

From a market review (2026-12-21). The first rival is "no tool,
just Excel and mail", so the first day has to pay off. The items marked
**before launch** are needed before launch (the contact import in
tiny-crm, and payment reminders with recurring invoices in tiny-orders,
ADR 57, have shipped).

- [ ] **Bank matching** in tiny-orders (**before launch**; ADR 63, plan
  [plans/bank-matching.md](plans/bank-matching.md); CAMT and CSV
  files, refunds, splitting by hand and the REST API work, and the
  page had its UI review; real statement files from three banks are
  needed for testing): import a statement file
  (CAMT.053 or the bank's CSV), suggest the matching invoice by number,
  amount and name, and record the payment once a person confirms.
  Importing the same file twice adds nothing. Receipts match the same
  way once they exist. No live bank connection for now.
- [ ] **Try calendar programs against a tiny-calendar that is off** (ADR
  97, [plans/switch-apps.md](plans/switch-apps.md) step 5): Apple,
  Thunderbird and DAVx⁵ in sync, and subscribed calendars, must keep their
  copy and carry on afterwards. Folder sync with rclone does.
- [ ] **Phone use**: make the suite installable as a web app (manifest,
  icons), and check the main phone tasks: photograph a receipt, start
  and stop the timer, answer a ticket. No native apps for now. Planned in
  [plans/installable-apps.md](plans/installable-apps.md); the button that
  opens the camera in tiny-books works on an iPhone, and every app has an
  icon and a manifest (ADR 105), its own back button and a dialog for
  files (ADR 106); the three tasks have a layout for phones. The
  personal settings explain how to install. Tried on an iPhone on
  2026-12-28. Left, both with an instance that has HTTPS: sharing files
  and PDFs on an iPhone, and everything on Android.
- [ ] **Email notifications**: when a task or ticket is assigned to
  someone, and when their task is due; each person can turn them off.
  Wiki mentions can use the same service later. tiny-auth has the call
  that mails a person by id (ADR 90).
- [ ] **Full data export** for admins: one ZIP with every app's records
  (CSV and JSON), the wiki as Markdown, and all files and invoices.
- [ ] **Contact form** in tiny-crm: a public form to link or embed that
  lands in the triage inbox (ADR 50), with spam protection and a
  privacy notice.
- [ ] **tiny-mail**, a new app: each person's own email, a domain
  assistant for DNS, and addresses created in the suite where the
  operator offers them. In progress: [plans/mail.md](plans/mail.md).
  The domain assistant (ADR 77) and the pages for addresses (ADR 82) are
  built, the addresses against a fake service only; the mail program
  follows. Smaller things that are open:
  - Try the contract with a real service, then fix it as version 1. The
    tests in `tiny-mail-provisioner-client` run against the fake; make
    them usable against any service, so its author can check it.
  - SPF's limit of ten lookups isn't checked, and a merged record can go
    over it.
  - A UI review of the domain pages against generic AI looks (unslop,
    impeccable), together with the pages for addresses.
- [ ] **tiny-calendar**, a new app: appointments and team calendars, the
  suite's due dates and absences in one view, a feed, phones in sync,
  invitations, and a public booking page that creates the contact.
  In progress: [plans/calendar.md](plans/calendar.md). The library
  `tiny-ical` (ADR 78) and the app with its pages and reminders by mail
  (ADR 79, 89, 90) are built, as are the suite's dates, links with records
  and the search (ADR 94), a feed to subscribe to (ADR 91), phones in
  sync, both ways (ADR 92), invitations with free times side by side
  (ADR 93), calendars kept elsewhere as busy time (ADR 95), and booking
  pages (ADR 96). All steps of the plan are built; what is left:
  - Booking pages: try them with real mail programs, ask for a click in a
    mail before a time is taken if made-up bookings turn up, and offer
    several kinds of appointment or pages of teams once someone asks.
  - How long the names and messages of visitors are kept: at present as
    long as the event.
  - Connect real calendars: one each at Google and Microsoft 365 with an
    app of our own ([guide](guides/calendar-oauth.md)), and the secret
    addresses of Google, Outlook and iCloud. Only stand-ins have been
    tried. Check there that Google takes `primary` with the permission
    for hours alone, and how far apart start and end of a question may be.
  - An account's main calendar is the only one that counts; let people
    choose others (needs a wider permission at Google).
  - Send invitations to Gmail, Outlook and Apple Mail, and answer them
    there, for a series and for one date of it. Only fakes have been tried.
  - Recognise invitations from others in tiny-mail (step 5 of the plan
    covers only our own), and send ours from a person's own account.
  - Try the sync with real devices: an iPhone that signs in with an app
    password, a Mac, DAVx⁵ on Android and Thunderbird. Only the iOS
    simulator has been tried, against a calendar without sign-in. Compare
    the steps on `/devices` with what these programs show.
  - A profile (`.mobileconfig`) could set up iPhones and Macs with one
    tap instead of typing server, name and password.
  - Find contacts by the name of their company too when linking an event;
    the search of tiny-crm doesn't know it.
  - Tasks have no person they are assigned to, so everyone sees all due
    tasks they may read. Give tasks an assignee in tiny-projects, then let
    the switch for due tasks offer "mine" (ADR 94).
  - Replace the hand-written `.ics` files in its tests by real exports
    from Apple, Google, Outlook and Thunderbird.

- [ ] **Integrations** (in progress:
  [plans/integrations.md](plans/integrations.md); the overview,
  meeting links, marketing consent, the Brevo setup and the Brevo sync
  are built (ADR 58); a test with a real Brevo account is next):
  connect to good tools instead of rebuilding them. Each one is
  optional and off by default. It gets a setup wizard where the other
  tool has a usable API, otherwise a step-by-step guide.
  One page in the org settings lists them all, with their status.
  - **Brevo** (newsletters), wizard: enter the API key, pick a list, map
    the fields, preview, then sync contacts from tiny-crm. Only contacts
    marked as having agreed to marketing are sent, and
    unsubscribes in Brevo come back to the CRM.
  - **Zoom, Teams and Google Meet**, later: a wizard to sign in and
    create a meeting per call (today everyone uses their own fixed
    link).
  - **Guides** for tools without a wizard, starting with what early
    customers ask for.
- [ ] **Idea: plugins as WASM modules**, so that others can write
  integrations without changing tiny. Today's integrations are modules
  compiled into the app ([plans/integrations.md](plans/integrations.md));
  that stays right for our own.
  - A plugin would run in a sandbox and get only what an admin allows:
    which data it reads, which hosts it calls, its own small storage.
    It never sees API keys of others, and the consent rules stay in the
    app.
  - **Possibly something that makes hosting special:** the hosting
    platform could offer a checked selection, install and update plugins
    with one click, and watch their limits. Open: whether self-hosted
    instances get plugins too, and who checks them.
  - Before starting: a real case that built-in modules and webhooks
    (n8n, Make, Zapier) don't cover, and at least two or three built-in
    integrations, so the interface is known. Then a small trial with one
    plugin, including what it costs in memory and maintenance.
- [ ] **Research: which other tools to integrate tightly.** The result is
  a ranked shortlist, each with a wizard, guide or "no" verdict; the
  chosen ones become their own items.
  - Candidates to start from: calendars (Google, Microsoft 365, CalDAV),
    files (Nextcloud, Google Drive, OneDrive), chat notifications
    (Slack, Teams), accounting (Lexware Office, sevdesk, DATEV),
    payments (Stripe, PayPal), e-signatures, shops (Shopify,
    WooCommerce), phone systems, and automation tools (Zapier, Make,
    n8n), which could cover many tools at once.
  - For each: how many freelancers and small teams use it, what the
    integration saves them, the API's quality, cost and approval steps,
    data protection (where the data goes, processing agreement), and the
    effort to build and maintain it.
  - Ask the first test customers which tools they already use.

Not planned as apps of our own: team chat, video calls, newsletters,
office documents, payroll.

## UI

- [ ] Command bar follow-ups (ADR 48): a `kind` filter for
  `/api/v1/search` (the pick step filters afterwards); recent commands
  shared across app hosts.
- [ ] UI review gaps ([ui-review.md](ui-review.md), sixth review):
  the CRM fields once they ship.
- [ ] Original mails of deleted tickets and messages stay in
  `raw_mails` (ADR 65), as their files did before: delete them with the
  ticket, or after a period?
- [ ] Email tickets, later steps (ADR 32, plan step 6): import
  attachments, render HTML mail through a sanitizer, IMAP IDLE instead
  of polling, auto-acknowledgement mail per mailbox (with loop guards),
  MCP tools for replying, a central tiny OAuth app if per-org
  registration proves too cumbersome. Also: wake the outbox when an
  admin fixes a paused mailbox (today the queue resumes within 30 s).

- [ ] Export for (nearly) everything: every list and table as CSV (and
  maybe XLSX), keeping the current filters and sort; a whole app's data
  as one archive (e.g. ZIP of CSV/JSON plus files), and a suite-wide
  export per org for leaving or backing up. tiny-time already exports
  statements and reports as CSV; reuse that shape. Open questions:
  formats, which roles may export, audit events for exports. The
  org-wide export is the app's own feature for users who leave or want
  a copy, in the app's own formats; host moves and backups don't use it
  (a hosting platform copies the SQLite files).
- [ ] **Homespace**: one start page for the suite with overviews from all
  apps, which people adapt to their needs. CRM and projects have fixed
  dashboard pages today, and there is no page across apps. Needs a plan
  first.
  - People pick, order and size widgets: open tickets, due tasks, today's
    appointments, hours this week, unpaid invoices, …
  - A widget shows only what the person may see, and those of apps or
    areas that are switched off are gone (ADR 97). The page itself can be
    switched off as well.
  - Open questions: per user or per org (perhaps a default from the org
    that each person changes), which widgets come first, how apps provide
    them (an API per app?), where the page lives, and whether it replaces
    the dashboards in CRM and projects.

## Operations

- [ ] One suite process per org, so a host can swap releases without
  downtime: `tiny-suite`, graceful shutdown, job leases, migrations
  that only add things ([plan](plans/instance-readiness.md)). The
  hosting itself is planned with the platform that runs it.
- [ ] Off-site backup shipping (restic or rclone) as a script or a
  systemd timer next to `deploy/backup.sh` (ADR 27). Hosted
  instances get replicas from the platform; this is for self-hosted
  single-VPS setups.
- [ ] Ship the `audit` log events to durable storage (ADR 24).
- [ ] Short paths as redirects only: Caddy sends `<org>.<domain>/crm`,
  `/projects`, … to `https://<app>.<org>.<domain>/…`. The apps stay
  on their own subdomains and need no path-prefix support (decision in
  the [instance-readiness plan](plans/instance-readiness.md)).

## Interop

- [ ] MCP update/delete tools for invoices and sources (ADR 10), now
  that the lifecycle rules live in one place (`Invoice::validate_update`).
- [ ] Search over MCP in CRM, projects and orders (`search` tool on the
  same `search_records` the REST endpoint uses; ADR 35). tiny-files and
  tiny-wiki have it.
