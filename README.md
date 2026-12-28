# Tiny Suite

A suite of small, connected apps that help small teams do their work.
Everything is written in **Rust** — one binary per app, SQLite storage,
no JavaScript build step, no external services.

Apps in the suite are **connected through their REST APIs**: each app
ships a contract crate (the API types) and a client crate (a typed HTTP
client), so other apps — and future mobile clients — integrate with
typed, compile-time-checked calls instead of hand-rolled JSON.

Architecture and design decisions are recorded as ADRs in
[docs/adr/](docs/adr/README.md) — read them before changing
established patterns.
Larger changes start as a plan in [docs/plans/](docs/plans/README.md)
(plan → implement → ADR → mark the plan done in its frontmatter).

## Apps

| App | Icon (Feather) | Port | What it does |
|-----|-----------------|------|--------------|
| **tiny-crm** | users | 3000 | CRM + support/mail: contacts, companies, deals, tickets with message threads; shows tasks linked from tiny-projects and buying history from tiny-orders |
| **tiny-projects** | trello | 3001 | Projects & tasks; tasks can link to CRM contacts/deals, resolved live via tiny-crm's API |
| **tiny-orders** | shopping-cart | 3002 | Orders ingested from configured sources (fetch from external APIs or push by external systems) + local invoicing; customers are CRM contacts matched by email |
| **tiny-wiki** | book-open | 3005 | Team wiki in Markdown with revisions, templates and public share links; `[[crm:contact:12]]` links into the suite, and records show the pages that mention them (ADR 34) |
| **tiny-files** | folder | 3006 | Documents in folders; contents on S3 (any S3-compatible storage, RustFS locally) or a local folder, stored once per content, with a size limit and a quota (ADR 36); versions, trash, thumbnails, and attachments on any suite record (ADR 45) |
| **tiny-time** | clock | 3004 | Time tracking: a week grid per person, a timer, entries on tiny-projects projects and tasks, weekly submission with optional approval, reports, shift rosters (ADR 38, 99, 101) |
| **tiny-mail** | mail | 3007 | Mail domains: which DNS records a domain needs for its mail provider, what is missing, and a daily check that tells the admins when one disappears (ADR 77). Where the operator offers it, email addresses for people and the team (ADR 82). The mail program follows |
| **tiny-calendar** | calendar | 3008 | Appointments of people and teams: week and month, repeating events, sharing by calendar and group, import of `.ics` files, due dates and absences from the other apps, addresses to subscribe to, phones in sync, invitations and free times, calendars kept elsewhere as busy time, pages where people outside book a time (ADR 79, 89 to 96) |
| **tiny-books** | archive | 3009 | Bookkeeping, so far receipts and suppliers' invoices: handed in as a photo, PDF or e-invoice, read or typed in beside the original, checked by a person, handed over to the tax adviser by the month; members see their own (ADR 85) |
| **tiny-auth** | lock | 3003 | Stack auth (ADR 17): magic links + 6-digit codes, sessions, invite-only accounts; every other app validates against it |

## Workspace layout

```
crates/
├── tiny-core            # Shared infrastructure for all suite apps
├── tiny-ui              # Shared design language + components (Bulma, app picker), served by every app
├── tiny-ical            # Calendar events: iCalendar files, repeating events and changes to them
├── tiny-mail-core       # Shared mail code: SMTP sending, IMAP fetching, MIME parsing, threading, DNS checks for a mail domain
├── tiny-crm-api         # tiny-crm's REST contract types
├── tiny-crm-client      # Typed HTTP client for tiny-crm (interop library)
├── tiny-crm             # App 1: CRM + support/mail (web UI, REST API, MCP)
├── tiny-projects-api    # tiny-projects' REST contract types
├── tiny-projects-client # Typed HTTP client for tiny-projects
├── tiny-projects        # App 2: projects & tasks, connected to tiny-crm
├── tiny-orders-api      # tiny-orders' REST contract types (+ external orders contract)
├── tiny-orders-client   # Typed HTTP client for tiny-orders
├── tiny-orders          # App 3: orders (synced) + invoicing, connected to tiny-crm
├── tiny-wiki-api        # tiny-wiki's REST contract types, suite link syntax
├── tiny-wiki-client     # Typed HTTP client for tiny-wiki
├── tiny-wiki            # App 5: team wiki with links into the suite
├── tiny-mail-api        # tiny-mail's REST contract types
├── tiny-mail-client     # Typed HTTP client for tiny-mail
├── tiny-mail            # Mail: the domain assistant and email addresses (web UI, REST API, MCP)
├── tiny-mail-provisioner-api    # Contract with a service that creates email addresses (types)
├── tiny-mail-provisioner-client # Its client, and a fake service for development
├── tiny-calendar-api    # tiny-calendar's REST contract types
├── tiny-calendar-client # Typed HTTP client for tiny-calendar
├── tiny-calendar        # Calendar: appointments of people and teams
├── tiny-books-api       # tiny-books' REST contract types and the arithmetic of a receipt
├── tiny-books-client    # Typed HTTP client for tiny-books
├── tiny-books           # Bookkeeping: receipts (web UI, REST API, MCP)
├── tiny-auth-api        # tiny-auth's REST contract types
├── tiny-auth-client     # Session validation client + axum auth middleware
└── tiny-auth            # App 4: stack auth (web UI, REST API)
```

| Crate | Kind | Purpose |
|-------|------|---------|
| `tiny-core` | library | Shared infra: `AppError`, `HealthResponse`, `TINY_*` env config, SQLite pool setup, tracing init, `ApiError` for API clients |
| `tiny-ui` | library | The suite's design language: vendored Bulma + thin theme layer, embedded and served by every app — one stylesheet, zero drift |
| `tiny-ical` | library | Calendar events as iCalendar: reading files, when a repeating event takes place, changes to one, some or all occurrences (ADR 78). Used by tiny-calendar |
| `tiny-mail-core` | library | Mail plumbing shared by tiny-auth and tiny-crm: SMTP sending (TLS rules of ADR 27), IMAP fetching, MIME parsing, noise filter, threading and quote stripping, DNS checks for a mail domain |
| `tiny-<app>-api` | library | The app's request/response types + input validation. Used by the server **and** all clients, so the contract cannot drift |
| `tiny-<app>-client` | library | Typed reqwest client for the app's REST API. How other suite apps interop with it |
| `tiny-<app>` | app (lib + bin) | The application itself; the lib target allows in-process embedding in tests |

## Suite conventions

Every app in the suite follows the same pattern:

1. **One binary, three interfaces** — server-rendered web UI at `/`,
   REST API at `/api/v1`, MCP server at `/mcp`.
2. **Configuration via `TINY_*` env vars** — `TINY_DB`, `TINY_ADDR`,
   `RUST_LOG`; helpers in `tiny_core::config`.
3. **Service discovery via `TINY_<APP>_URL`** — e.g. `TINY_CRM_URL`
   points at another app's REST API. Clients read it with
   `TinyCrmClient::from_env()`.
4. **Contract-first APIs** — request/response types *and input
   validation* (`validate()`) live in a `tiny-<app>-api` crate shared by
   server and clients; a `tiny-<app>-client` crate wraps the API in a
   typed client. All interfaces (REST, web forms, MCP) apply identical
   validation.
5. **SQLite via `tiny_core::db`** — each app owns its migrations and
   passes its migrator to `tiny_core::db::init_pool`.
6. **Lib + bin split** — application logic in the lib target
   (`app(...) -> Router`, `migrator()`, `spawn_ephemeral()`), so
   integration tests can boot real servers in-process.
7. **Graceful interop** — calls to other apps use short timeouts and
   degrade (empty/None + logged warning) instead of failing the
   caller's request. Link ids are always preserved. The web UI goes
   further: each app checks the peer's availability (cached for a few
   seconds, so a down peer never stalls page renders) and **hides**
   dependent UI — see below.
8. **One design language** — every app serves the same stylesheet from
   `tiny-ui` (see below); there is no per-app CSS.

### Interop example: tiny-projects → tiny-crm (forward links)

tiny-projects stores loose references to CRM records
(`crm_contact_id`, `crm_deal_id` — no cross-database foreign keys) and
resolves their display names at read time by calling tiny-crm's REST
API through `tiny-crm-client`:

```rust
// crates/tiny-projects/src/crm.rs (simplified)
pub async fn enrich(&self, tasks: Vec<Task>) -> Vec<TaskWithCrm> {
    let contacts = self.client.list_contacts().await.unwrap_or_default();
    // ... map crm_contact_id -> contact name, batched: one HTTP call
    // per entity type per request, not per task
}
```

### Interop example: tiny-crm → tiny-projects (reverse links)

The same pattern in the other direction: tiny-crm asks tiny-projects
for tasks linked to a CRM record (`ListTasksParams` supports
`crm_contact_id` / `crm_deal_id` filters) via `tiny-projects-client`
([projects.rs](crates/tiny-crm/src/projects.rs)).
This powers:

- `GET /api/v1/contacts/{id}/tasks` and `GET /api/v1/deals/{id}/tasks`
- the **contact detail page** (`/contacts/{id}`) — CRM info, the
  contact's tickets, and a "Linked tasks · from tiny-projects" section
- the MCP tool `list_linked_tasks`

Both directions degrade gracefully: when the other app is down, linked
names/lists come back empty (with a logged warning), link ids are
preserved, and everything else keeps working.

The web UI hides dependent UI instead of showing empty fields:

- **tiny-projects with tiny-crm down**: the CRM contact/deal columns
  disappear from all task tables (tasks, dashboard, project detail),
  and the CRM pickers disappear from the create/edit forms. Editing a
  task while the CRM is down renders hidden inputs carrying the
  existing link ids, so saving never silently clears a link.
- **tiny-crm with tiny-projects down**: the "Linked tasks" section on
  the contact detail page is hidden entirely.

Availability is checked via the peer's `/api/v1/health` and cached for
5 seconds (`is_available()` on each app's link wrapper), so a down peer
costs one fast failed check per cache window, not a timeout per page.
When the peer comes back, the UI reappears within one cache window.

The web UI's task forms are populated live from the CRM (contact/deal
pickers) whenever the CRM is reachable.

Another suite app talks to tiny-crm like this:

```rust
use tiny_crm_client::TinyCrmClient;
use tiny_crm_client::api::CreateTicket;

#[tokio::main]
async fn main() -> Result<(), tiny_core::http::ApiError> {
    // Reads TINY_CRM_URL (default http://127.0.0.1:3000)
    let crm = TinyCrmClient::from_env();

    let ticket = crm
        .create_ticket(&CreateTicket {
            subject: "Invoice question".into(),
            contact_id: Some(42),
        })
        .await?;

    crm.add_message(ticket.id, "outbound", "Thanks, checking now.").await?;
    Ok(())
}
```

Errors are uniform across the suite via `tiny_core::http::ApiError`
(`Transport` / `Status { status, body }` / `Decode`).

### Interop tests

Both directions of the foundation are verified by tests that boot real
servers in-process and talk over real HTTP:

```bash
cargo test --workspace
# crates/tiny-crm-client/tests/interop.rs      — drive tiny-crm via its client
# crates/tiny-projects/tests/interop.rs        — boot tiny-crm + tiny-projects
#                                                 together; linked task resolves
#                                                 CRM names over HTTP; degradation
#                                                 when the CRM is down
# crates/tiny-crm/tests/reverse_links.rs       — both apps wired to each other;
#                                                 CRM shows tasks linked from
#                                                 projects; degradation when
#                                                 projects is down
```

### CI

`scripts/ci.sh` runs what CI runs:
- `cargo fmt --check`, with the widths in `rustfmt.toml` (run
  `cargo fmt` before committing);
- `cargo clippy`, where any warning fails the run;
- build and `cargo test`;
- `sync`: rclone keeps two folders in sync with tiny-files (ADR 84);
- `deny`, `unused`: advisories, licences and sources of dependencies
  (`deny.toml`), and dependencies no code uses;
- `licences`: the licence texts every app serves at
  `/static/licences.txt` match the dependencies (after changing one:
  `node scripts/licences.mjs`);
- `secrets`: gitleaks over the whole history;
- `workflows`, `shell`: actionlint, zizmor and ShellCheck;
- a `docker compose config` check of the base file and the production
  overlay (with `deploy/env.example` plus placeholders for the required
  values);
- the wiki editor's link round trip, and a check that its vendored
  bundle matches the source (needs Node).

`.github/workflows/ci.yml` calls the same script on every push to
`main` and on pull requests. The Rust version is pinned in
`rust-toolchain.toml` (and the Dockerfile's base image), so a new Rust
release can't fail CI by itself; moving to one is a deliberate change.

```bash
scripts/ci.sh            # everything
scripts/ci.sh compose    # one step: fmt | clippy | build | test | sync | compose | editor
                         # | deny | unused | secrets | workflows | shell
```

Once per clone, `scripts/setup.sh` turns on the git hooks (staged secrets
and formatting before a commit, Clippy before a push) and installs the
check tools; Claude Code runs it by itself.
Why these: [ADR 61](docs/adr/0061-same-checks-for-people-agents-and-ci.md).

The e-invoice checks (`scripts/kosit.sh`, `scripts/pdfa-check.sh`)
download validators and run them in Docker, so they stay out of CI.
When Docker can't see the checkout (colima shares only the home
folder), they check a copy under `~/.cache/tiny-docker-work`.

## Shared design language (`tiny-ui`)

All apps look identical by construction: the stylesheet is embedded in
the `tiny-ui` crate and served by every app at `/static/suite.css`
(both apps currently serve byte-identical files).

`tiny-ui` also serves shared interactive components, so they cannot
drift between apps:

- **App picker** — the grid-icon button in the right corner of every
  navbar switches between suite apps. Each app mounts
  `tiny_ui::app_picker` + `tiny_ui::app_picker_close` (at
  `/web/app-picker`) and adds the button markup to its base template;
  the menu itself is rendered by `tiny-ui` from the suite-app registry
  in `tiny_core::config::suite_apps()` (id, name, default URL — each
  overridable via the usual `TINY_<APP>_URL` env var). It opens via
  HTMX and closes via a full-screen backdrop, the same pattern as the
  edit modals. New suite apps join the picker with one line in the
  registry. **Only available apps are listed**: each app's health
  endpoint is checked (cached per URL for 5s, via
  `tiny_core::availability`), so an app that is down — or simply not
  deployed — is hidden instead of linking to a dead URL (ADR 11).
  In the phone menu the apps and the languages are listed right away,
  without a button in between (ADR 12).
- **Icons** — action buttons (edit, delete, save, cancel, app picker)
  use inline SVG icons from a shared sprite served by `tiny-ui` at
  `/static/icons.svg` (Feather Icons, MIT, vendored in
  `crates/tiny-ui/styles/icons.svg`). Templates reference glyphs as
  `<svg class="suite-icon"><use href="/static/icons.svg#i-edit"/></svg>`;
  icons inherit the button's text color via `currentColor`. Icon-only
  buttons carry `title` + `aria-label` for tooltips and screen readers.
  New glyphs join the suite by adding one `<symbol>` to the sprite.

- **Framework**: [Bulma](https://bulma.io) v1.0.4 (MIT, vendored with
  its license in `crates/tiny-ui/styles/`) — a large, pure-CSS component
  catalog: `navbar`, `card`, `box`, `field`, `table`, `tag`, `message`,
  `button`, `columns`, modals, tabs, and more. No build step, no JS
  required for our usage.
- **Suite theme layer** (`crates/tiny-ui/styles/suite.css`, ~100 lines):
  the suite brand (Bulma HSL channel overrides, so links/buttons/focus
  follow `#2563eb`), the semantic state→color palette for tags, and a
  few layout glues. Everything else is Bulma:

| Semantic state | Bulma palette color |
|----------------|--------------------|
| open, active, todo, lead, normal | blue (`--bulma-link`) |
| pending, doing, qualified, proposal | amber (`--bulma-warning`) |
| done, won | green (`--bulma-success`) |
| closed, lost, low, archived | gray (`--bulma-light`) |
| high (urgent) | red (`--bulma-danger`) |

Templates write `class="tag is-{{ state }}"` — the component comes from
Bulma, the color mapping is the suite's design language. An app opts in
with two lines — a route and a `<link>` in its base template (which also
pins `data-theme="light"`):

```rust
.route("/static/suite.css", axum::routing::get(tiny_ui::stylesheet))
```

```html
<link rel="stylesheet" href="/static/suite.css">
```

New states join the palette in `suite.css`, in one place, for the
whole suite. See `crates/tiny-ui/src/lib.rs` for the full reference.

### Mobile friendly by default

Bulma is mobile-first, and these conventions are part of the suite's
design language (documented in `tiny-ui`), so every app — present and
future — is usable on a phone:

1. Viewport meta in every base template
2. Tables wrapped in `.table-container` (horizontal scroll fallback),
   with secondary columns hidden on phones via `is-hidden-mobile`
   (on both `<th>` and `<td>`)
3. Stat grids: `columns is-multiline` + `column is-half-mobile`
   (two cards per row on phones)
4. Forms: `field is-grouped is-grouped-multiline` (controls wrap)
5. Burger menu on mobile (collapsed by default, toggled by the shared
   `/static/nav.js`; a `<noscript>` fallback keeps the menu visible
   without JS — ADR 12)
6. Small row-action buttons, full-size primary buttons (touch targets)
7. Every app can be put on a phone's home screen with its own icon and
   name (ADR 105), and works there without the browser's buttons: links
   to files carry `data-file` (ADR 106); `scripts/dev.sh --phone` lets a
   phone in the same network try it. How to install an app is explained in
   the personal settings (tiny-auth, `/settings`)

## Running the suite

All apps at once, in one terminal (builds once, output prefixed by
app, Ctrl+C stops all):

```bash
scripts/dev.sh                # crm, projects, orders, time, wiki, files, mail, calendar, books; auth off
scripts/dev.sh --with-auth    # plus tiny-auth (admin@example.com), auth enforced
scripts/dev.sh --phone auth books time files  # for a phone in the same network, see the script
scripts/dev.sh crm wiki       # only some apps
```

Or one app at a time:

```bash
# Local dev without auth — TINY_DEV=1 is REQUIRED (ADR 21: apps refuse
# to start unprotected without it):
TINY_DEV=1 cargo run -p tiny-crm       # http://127.0.0.1:3000
TINY_DEV=1 cargo run -p tiny-projects  # http://127.0.0.1:3001
TINY_DEV=1 cargo run -p tiny-orders    # http://127.0.0.1:3002
TINY_DEV=1 cargo run -p tiny-wiki      # http://127.0.0.1:3005

# Or with full auth enforced — start tiny-auth first:
TINY_ADMIN_EMAIL=you@example.com TINY_DEV=1 \
  cargo run -p tiny-auth    # http://127.0.0.1:3003 (dev mail shown in UI/toolbar)
TINY_AUTH_URL=http://127.0.0.1:3003 TINY_STACK_SECRET=dev-secret TINY_DEV=1 \
  cargo run -p tiny-crm     # auth enforced; same env for projects/orders
```

App binaries **refuse to start** without `TINY_AUTH_URL` unless
`TINY_DEV=1` explicitly permits auth-off dev (ADR 21, fail closed).
See [Auth](#auth-tiny-auth) below.

| Variable        | App(s) | Default                  | Meaning                     |
|-----------------|--------|--------------------------|-----------------------------|
| `TINY_DB`       | all    | `sqlite:<app>.db`        | SQLite database URL         |
| `TINY_ADDR`     | all    | `127.0.0.1:<port>`       | Bind address                |
| `TINY_CRM_URL`  | tiny-projects, tiny-orders, tiny-mail, tiny-books, clients | `http://127.0.0.1:3000` | tiny-crm REST API base URL |
| `TINY_PROJECTS_URL` | tiny-crm, tiny-books, clients | `http://127.0.0.1:3001` | tiny-projects REST API base URL |
| `TINY_BOOKS_URL` | tiny-orders, clients | `http://127.0.0.1:3009` | tiny-books REST API base URL; the bank import passes outgoing payments on to it |
| `TINY_ORDERS_URL` | tiny-crm, tiny-time, tiny-books, clients | `http://127.0.0.1:3002` | tiny-orders REST API base URL |
| `TINY_WIKI_URL` | all apps (search, "In the wiki"), clients | `http://127.0.0.1:3005` | tiny-wiki REST API base URL |
| `TINY_<APP>_PUBLIC_URL` | all | *(= `TINY_<APP>_URL`)* | Browser-facing URL for app-picker links (set in docker-compose.yml; ADR 14) |
| `TINY_AUTH_URL` | all apps | *(unset — binary refuses to start unless TINY_DEV=1)* | tiny-auth base URL; setting it enforces auth (ADR 17/21) |
| `TINY_AUTH_PUBLIC_URL` | all apps, tiny-auth | `http://127.0.0.1:3003` | Browser-facing tiny-auth URL (login redirects, magic links) |
| `TINY_STACK_SECRET` | all apps, tiny-auth | *(unset)* | Shared bearer secret for machine-to-machine inter-app calls. At least 32 characters outside dev mode; not accepted on requests that came through a reverse proxy, so `TINY_<APP>_URL` must be internal addresses (ADR 68) |
| `TINY_STACK_SECRET_PREVIOUS` | all apps, tiny-auth | *(unset)* | A second stack secret that is accepted but not sent, to change the secret without failed calls ([deployment](docs/deployment.md#changing-the-stack-secret), ADR 68) |
| `TINY_ADMIN_EMAIL` | tiny-auth | *(unset)* | Initial admin, bootstrapped on an empty user table (invite-only beyond that) |
| `TINY_SMTP_HOST/PORT/USER/PASS/FROM` | tiny-auth | *(unset — delivery disabled unless TINY_DEV=1)* | Real mail delivery. Without SMTP **and** without `TINY_DEV=1`, delivery is disabled with a loud startup warning (ADR 21) |
| `TINY_SMTP_TLS` | tiny-auth | `none` for a stack-local host, else `starttls` | `starttls` (587), `tls` (465) or `none`; the port defaults to match (ADR 27) |
| `TINY_COOKIE_SECURE` | tiny-auth | on when `TINY_AUTH_PUBLIC_URL` is https | `=1` / `=0` forces the cookie's `Secure` flag (ADR 23) |
| `TINY_COOKIE_DOMAIN` | all | *(unset — host-only cookies)* | Parent domain for the session cookie (tiny-auth) and the language cookie (every app), e.g. `example.com`, so one sign-in and one language switch cover `crm.example.com`, … (ADR 23, 30) |
| `TINY_SESSION_TTL_DAYS` / `TINY_TOKEN_TTL_MINUTES` | tiny-auth | `30` / `15` | Session / magic-link lifetimes |
| `TINY_INVITE_TTL_HOURS` | tiny-auth | `72` | Invite link lifetime (ADR 24) |
| `TINY_INVOICE_TZ` | tiny-orders | `Europe/Berlin` | Calendar for invoice dates and the per-year number sequence (ADR 26) |
| `TINY_ORG_NAME` | tiny-auth | *(empty)* | The organisation's name until an admin saves one under Admin → Organisation (plan settings.md). The next three variables are likewise only start values: once saved there, the org settings win in every app (within a minute) |
| `TINY_DEFAULT_LOCALE` | all | `en` | UI language when neither the language switch, the user's setting nor the browser picks one (`en`, `de`; ADR 30) |
| `TINY_TZ` | all | *(= `TINY_INVOICE_TZ`, else UTC)* | Display time zone for users without their own setting (ADR 30) |
| `TINY_DEFAULT_CURRENCY` | all | `EUR` | Currency for new deals and invoices created without one (ADR 30) |
| `TINY_SWITCHED_OFF` | tiny-auth | *(empty)* | Apps and areas a new organisation starts without, separated by commas, such as `wiki,books,crm.deals,crm.tickets` (ADR 97; the ids are in `tiny_core::features`). Read at a start only while there is no account yet; from then on admins decide under Admin → Apps |
| `TINY_CRM_SECRET_KEY` | tiny-crm | *(unset — mailbox secrets can't be saved)* | At least 32 characters (`openssl rand -hex 32`). Encrypts mailbox passwords and OAuth tokens at rest; required, and checked at startup, once any mailbox has a stored secret. Back it up separately (ADR 24, 32) |
| `TINY_CALENDAR_SECRET_KEY` | tiny-calendar | *(unset — calendars kept elsewhere can't be connected)* | At least 32 characters (`openssl rand -hex 32`). Encrypts the addresses of other calendars and the sign-ins with Google and Microsoft; required, and checked at startup, once one is stored. Back it up separately (ADR 95) |
| `TINY_BOOKS_SECRET_KEY` | tiny-books | *(unset — receipts can't be read by a model or fetched by mail)* | At least 32 characters (`openssl rand -hex 32`). Encrypts the API key of the provider that reads receipts and the password of the mailbox they come from; required, and checked at startup, once one is stored. Back it up separately (ADR 103, 104) |
| `TINY_MAIL_PROVISIONER_URL`, `TINY_MAIL_PROVISIONER_TOKEN` | tiny-mail | *(unset — no email addresses in the suite)* | The service that creates email addresses, and the org's token for it (ADR 82). Both or neither; `https://`, or `http://` to a local host |
| `TINY_MAIL_DIR` | tiny-crm | `mail` | Where raw mails (`.eml`) were stored before they moved into the database; only read, to import them (ADR 65); `/data/mail` in compose |
| `TINY_MAIL_POLL_SECS` | tiny-crm, tiny-books | `60` | How often enabled mailboxes are fetched over IMAP (minimum 5) |
| `TINY_MAIL_DAILY_MAX_MAILS` | tiny-crm | `5000` | Most mails a mailbox stores in a day (UTC); at the limit the fetch pauses until the next day and the rest stays on the server. `0`: no limit (ADR 75) |
| `TINY_MAIL_DAILY_MAX_BYTES` | tiny-crm | `1073741824` | The same in bytes (1 GiB) |
| `TINY_MAIL_AUTHSERV_ID` | tiny-crm | *(unset)* | The receiving mail server whose `Authentication-Results` header (`dmarc=pass`) gives mail from a team member's address staff rights: `mx.example.com` for all mailboxes, `support@example.com=mx.example.com` for one, comma-separated. Mailboxes signed in with Google or Microsoft need none. Unset: no staff rights by mail for other mailboxes (ADR 76) |
| `TINY_ALLOW_INTERNAL_HOSTS` | tiny-crm, tiny-orders, tiny-calendar, tiny-books | `0` | `1` lets mailboxes, order sources, calendars kept elsewhere and the provider that reads receipts use addresses inside the server's own network (loopback, private ranges). The local compose stack sets it (ADR 76) |
| `TINY_MCP_ALLOWED_HOSTS` | all with MCP | *(unset)* | Further host names, comma-separated, under which an app's `/mcp` answers. The hosts of the app's `TINY_<ID>_URL` and `TINY_<ID>_PUBLIC_URL` and the loopback names are always allowed (ADR 75) |
| `TINY_CRM_PUBLIC_URL` | tiny-crm | `http://127.0.0.1:3000` | Also the base of the OAuth redirect URI `…/mailboxes/oauth/callback` registered in the org's Google or Microsoft app ([setup guide](docs/guides/mailbox-oauth.md)) |
| `TINY_PSEUDO_LOCALE` | all | *(unset)* | `=1` together with `TINY_DEV=1`: wrap every UI message in `[!! … !!]` to spot untranslated text (ADR 30) |
| `TINY_DEV`      | all    | *(unset — dev mode off)* | `=1` enables dev mode: dev toolbar on every page + dev-mail display on auth (ADR 19/21). The ONLY dev indicator — never inferred from missing config |
| `TINY_DEV_ALLOW_REMOTE` | all | *(unset)* | `=1` lets dev mode bind a non-loopback address (compose sets it; ADR 24) |
| `RUST_LOG`      | all    | `info`                   | Log filter (e.g. `debug`, or `warn,audit=info`) |
| `TINY_LOG_FORMAT` | all | *(text)* | `json` writes one JSON object per line. Audit events carry `log="audit"` (ADR 73) |
| `TINY_SHUTDOWN_DELAY_SECS` / `TINY_SHUTDOWN_GRACE_SECS` | all | `5` (`0` with `TINY_DEV=1`) / `15` | On SIGTERM: how long an app keeps serving with its health check at 503, and how long requests in flight may then take (ADR 73) |

An empty variable counts as unset (ADR 73).

Database files and schemas are created automatically on first start.

### Docker Compose

The whole suite (or any subset) runs with one command — see ADR 14:

```bash
docker compose up --build        # all five apps + a demo external orders API
docker compose up --build crm    # just one app
```

- Apps reach each other by service name on the compose network
  (`TINY_CRM_URL=http://crm:3000`, …) — the same env wiring as local
  processes. UI at http://127.0.0.1:3000 / 3001 / 3002 / 3003 / 3005.
- **Auth is enabled in compose**: all apps get `TINY_AUTH_URL`,
  `TINY_AUTH_PUBLIC_URL` and a shared `TINY_STACK_SECRET`. Its fallback
  is a public placeholder that the apps only accept with `TINY_DEV=1`
  (ADR 22); otherwise set a random one, e.g.
  `echo TINY_STACK_SECRET=$(openssl rand -hex 32) >> .env`. Ports are
  published on `127.0.0.1` only. First start: the admin
  (`TINY_ADMIN_EMAIL`, default `admin@example.com`) gets a one-time
  sign-in link **in the auth service logs** (`docker compose logs auth`)
  — but note: since ADR 21, dev-mail display requires `TINY_DEV=1`
  (e.g. `echo TINY_DEV=1 > .env`); without it and without SMTP, mail
  delivery is disabled with a loud warning. With `TINY_DEV=1`, fresh
  links show on http://localhost:3003/login and in the dev toolbar.
  Configure `TINY_SMTP_*` to send real mail.
- Data persists in named volumes (`crm-data`, `projects-data`,
  `orders-data`, `auth-data`); `.dockerignore` keeps local `target/` and `*.db`
  out of images.
- One parameterized `Dockerfile` builds each app (`ARG APP`); BuildKit
  caches make building all three barely slower than one.
- The `mock-external` service is a demo stand-in for a real external
  orders API (serves `docker/mock-external/orders`). To try it: open
  tiny-orders → **Sources**, add a source with base URL
  `http://mock-external:9000` (service name — fetched server-side),
  then "Sync now". To see buying history in the CRM demo, create a
  contact with email `buyer@acme.example` (matching the mock data)
  first. Remove the service when you connect a real system.
- No `depends_on` gating: apps degrade gracefully while peers start
  (ADR 6/11), so dependent sections appear within ~5s of a peer
  coming up.
- The image runs as uid 10001, not root (ADR 27). Volumes created by
  older images are owned by root; fix them once with
  `docker compose run --rm --user root --entrypoint chown <service> -R 10001:10001 /data`.

### Production

Production runs on one VPS with the same compose file plus
`deploy/compose.prod.yml`: Caddy for TLS on one subdomain per app,
SMTP over TLS, dev mode off, daily SQLite backups with
`deploy/backup.sh`. Step by step: [docs/deployment.md](docs/deployment.md)
(ADR 27).

## tiny-crm

Basic CRM + support/mail management — contacts, companies, deals, and
tickets with message threads. Web UI at `/` (including contact detail
pages at `/contacts/{id}` with linked tasks from tiny-projects), REST
API at `/api/v1`, MCP at `/mcp` (13 tools, incl. `list_linked_tasks`).

### REST API

| Method | Path | Description |
|--------|------|-------------|
| GET    | `/api/v1/health` | Health check (suite-wide shape) |
| GET    | `/api/v1/stats` | Counts + open pipeline value |
| GET/POST | `/api/v1/companies` | List / create companies |
| PUT/DELETE | `/api/v1/companies/{id}` | Update / delete company |
| GET/PUT | `/api/v1/companies/{id}/billing`, `/api/v1/contacts/{id}/billing` | Billing details for invoices (ADR 40): name on invoices, address, country, VAT ID, invoice email, payment terms, buyer reference; empty when none were saved |
| GET/POST | `/api/v1/contacts` | List / create contacts — list supports `?ids=1,2,3` and `?email=<addr>` targeted lookups (ADR 16) |
| GET    | `/api/v1/contacts/{id}` | One contact |
| PUT/DELETE | `/api/v1/contacts/{id}` | Update / delete contact |
| GET    | `/api/v1/contacts/{id}/tasks` | Reverse link: tasks from tiny-projects linked to this contact |
| GET/POST | `/api/v1/deals` | List / create deals (stage: lead, qualified, proposal, won, lost); list supports `?ids=1,2,3` (ADR 16) |
| PUT/DELETE | `/api/v1/deals/{id}` | Update / delete deal |
| PUT    | `/api/v1/deals/{id}/stage` | `{stage, only_from?}`: set only the stage, if the deal is at one of `only_from`; returns the deal |
| GET    | `/api/v1/deals/{id}/tasks` | Reverse link: tasks linked to this deal |
| GET/POST | `/api/v1/tickets` | List / create tickets (`?status=open|pending|closed`) |
| GET    | `/api/v1/tickets/{id}` | One ticket |
| PUT/DELETE | `/api/v1/tickets/{id}` | Update / delete ticket |
| POST   | `/api/v1/tickets/{id}/status` | Set status |
| GET/POST | `/api/v1/tickets/{id}/messages` | List thread / add message (inbound/outbound) |
| DELETE | `/api/v1/messages/{id}` | Delete a message |
| GET    | `/api/v1/mailboxes/senders` | Mailboxes other apps may send from (ADR 43): id, name, address, ready; stack apps and mailbox admins |
| POST   | `/api/v1/mailboxes/{id}/send` | Send one mail now from a mailbox, with attachments (base64): for tiny-orders' invoices (ADR 43) |

## tiny-projects

Projects & task management — projects, tasks (status todo/doing/done,
priority, due dates, overdue tracking), with optional links to tiny-crm
contacts and deals. Web UI at `/`, REST API at `/api/v1`, MCP at `/mcp`
(7 tools).

**Access** (ADR 37): a project's "Access" button restricts it, with all
its tasks, to groups from tiny-auth. Hidden projects and their tasks
don't appear in lists, counts, search, MCP or the CRM's "Linked tasks",
and their URLs answer 404. This is how a freelancer (a guest) gets
their tasks: share the project with a group they are in. Guests work on
tasks in shared projects (create, edit, change status) but don't
create, change or delete projects, delete tasks or change access.
Deleting a restricted project deletes its tasks too, so they don't
become visible to everyone.

**Customer and budget** (ADR 38, step 4): a project can name its
customer, a company from tiny-crm, and an hour budget (`120`, `80:30`).
Tiny Time counts the project's hours for that customer and warns at
80 % and 100 % of the budget; the project page shows an "Hours" panel
from Tiny Time.

### REST API

| Method | Path | Description |
|--------|------|-------------|
| GET    | `/api/v1/health` | Health check |
| GET    | `/api/v1/stats` | Project/task counts incl. overdue |
| GET    | `/api/v1/dates?from=&to=` | For the calendar (ADR 94): open tasks by due date |
| GET/POST | `/api/v1/projects` | List / create projects |
| GET    | `/api/v1/projects/{id}` | One project |
| PUT/DELETE | `/api/v1/projects/{id}` | Update / delete project |
| GET    | `/api/v1/projects/{id}/tasks` | Project's tasks (CRM-enriched) |
| PUT    | `/api/v1/projects/{id}/access` | `{"group_ids": [..]}`: restrict the project and its tasks (`[]` opens it) |
| GET/POST | `/api/v1/tasks` | List (`?status=&project_id=&crm_contact_id=&crm_deal_id=`) / create tasks |
| GET    | `/api/v1/tasks/{id}` | One task (CRM-enriched) |
| PUT/DELETE | `/api/v1/tasks/{id}` | Update / delete task |
| POST   | `/api/v1/tasks/{id}/status` | Set status (todo/doing/done) |

Task responses include `crm_contact_name` / `crm_deal_title` resolved
live from tiny-crm (`None` when unlinked or when the CRM is
unreachable; the link ids are always present).

## tiny-wiki

Team wiki (ADR 34): Markdown pages in a tree, a revision per save with
diffs and restore, conflict check on save, page templates, trash (30
days), and public read-only share links at `/s/{token}`. Suite links
(`[[crm:contact:12]]`, `[[projects:task:4|label]]`, `[[Page title]]`,
or a pasted suite URL) are resolved with the reader's permissions when
the page is shown. A page tree sits beside every screen (drag pages to
move them; "…" for the move menu and the template flag), and pages are
edited in place: click into the text, changes save as you type (quick
saves fold into one revision). The editor is Milkdown, with a
slash menu; `/link` or typing `[[` opens a picker over every app's
records, and "Edit as Markdown" shows the plain text. The editor is
built from `crates/tiny-wiki/editor` and vendored (`npm ci && npm run
build` there after changing it); CRM contacts and tickets and projects show an "In
the wiki" panel. Web UI at `/`, REST API at `/api/v1`, MCP at `/mcp`
(5 tools: `search_wiki`, `list_pages`, `read_page`, `create_page`,
`append_to_page`).

**Access** (ADR 37): a page's "Access" button restricts it, and every
page below it, to groups from tiny-auth; a subpage can only narrow
access further. Hidden pages don't appear in the tree, lists, search,
backlinks (also those other apps show) or MCP; links to them show as
plain text, and their URLs answer 404. Members may restrict a page as
long as one of their own groups stays ticked. Guests see and edit only
pages shared with their groups, can't create top-level pages and don't
make or list share links. Share links keep working for whoever holds
them; a link is shown once, when it is made, and only its hash is
stored (ADR 68).

### REST API

| Method | Path | Description |
|--------|------|-------------|
| GET/POST | `/api/v1/pages` | List / create pages |
| GET/PUT/DELETE | `/api/v1/pages/{id}` | One page / save (with `base_revision_id`; 409 on conflict) / move to trash (admins) |
| POST   | `/api/v1/pages/{id}/append` | Append text (merges with concurrent saves) |
| PUT    | `/api/v1/pages/{id}/access` | `{"group_ids": [..]}`: restrict the page and the pages below it (`[]` lifts it) |
| GET    | `/api/v1/pages/{id}/revisions[/{rev}]` | Revisions; `POST …/{rev}/restore` restores one |
| GET/POST | `/api/v1/pages/{id}/share-links` | Share links (members); the token only comes with the answer to `POST`; `DELETE …/{link}` revokes |
| GET    | `/api/v1/backlinks?target=crm:contact:12` | Pages linking to a record |
| GET    | `/api/v1/trash` | Trash; `POST /api/v1/trash/{id}/restore` |
| GET    | `/api/v1/search?q=` | Suite search endpoint (below) |

## tiny-files

Documents in folders (ADR 36). Upload with the button or by dropping
files on the folder; images and PDFs open in the browser, everything
else downloads. Contents go to an S3 bucket (`TINY_FILES_S3_BUCKET`,
`_ENDPOINT`, `_REGION`, `_ACCESS_KEY_ID`, `_SECRET_ACCESS_KEY`) or,
without one, to the folder `TINY_FILES_DIR` (dev mode has a default,
`tiny-files-data`); with neither, the app refuses to start. Each
content is stored once, named by its SHA-256 below a prefix of the
instance's own, so several instances can share a bucket (ADR 67).
Limits:
`TINY_FILES_MAX_MB` per file (default 1000, i.e. 1 GB), `TINY_FILES_QUOTA_GB` in all
(default 50, `0` for none; old versions and the trash count). Guests
upload only with `TINY_FILES_GUEST_UPLOADS=1` (ADR 76).

**Versions, trash, thumbnails** (ADR 45): uploading on a file's page
adds a version; the name stays and older versions stay downloadable
(or are made current again, as a new version).
Deleting moves a file, or a folder with everything in it (ADR 81), to
the **trash** (`/trash`) for
`TINY_FILES_TRASH_DAYS` (default 30), where members restore it; after
that, or on "delete for good" (`files.delete`), its blobs go once no
version uses them. Images get a 256 px JPEG thumbnail, made on first
view and kept next to the blob.

**Names and places** (ADR 80): a name is there once per folder, for
files and folders together and whatever the case. An upload or a file
from the trash whose name is in use gets a number (`offer (2).pdf`);
creating, renaming or moving something onto it is refused. Members
rename and move a file on its page and a folder under "Rename or move",
with everything in it; both then follow the access of the new place.

**Attachments** (ADR 45): any record (`crm:contact:12`, `crm:deal:4`,
`crm:ticket:7`, `projects:task:3`, `orders:invoice:2`, `orders:quote:3`,
`wiki:page:5`)
can have files. Record pages embed the shared panel
`<div hx-get="/web/attachments?target=crm:deal:4" hx-trigger="load" hx-swap="outerHTML">`
(tiny-ui, mounted by every app): it lists the record's files as the
signed-in user and posts uploads straight to tiny-files, which sends
the browser back to the record. Files uploaded there don't show in
the folders and go to the trash with their last attachment. When
tiny-files is down, or for guests, the panel isn't shown. "From
documents" attaches a stored document instead. It is on CRM contacts,
companies, deals and tickets, projects and tasks, invoices and quotes,
and wiki pages.

**Access** (ADR 37): a folder's "Access" button restricts it to groups
from tiny-auth; everything inside follows, and a subfolder can only
narrow access further. Hidden folders and their files don't show up in
listings, search or MCP, and their links answer 404. Members may set a
restriction as long as one of their own groups stays ticked. Guests
see only the folders shared with their groups ("Shared with you").
Web UI
at `/`, REST API at `/api/v1`, MCP at `/mcp` (5 tools: `list_files`,
`search_files`, `get_file_text`, `list_attachments`, `attach_file`).

**Folder sync** (ADR 84): desktop apps that can sync with a Nextcloud
server keep a folder on a computer in sync with tiny-files; we test with
[DriveCraft](https://github.com/fballiano/drivecraft). The app asks for
the address of tiny-files, the person allows the device on a page of
tiny-auth, and finds it in their settings from then on (ADR 83).
Overwriting adds a version, deleting goes to the trash, and a file or
folder renamed on the computer stays the same one here, with its
versions, attachments and access. Members only; the page `/sync`
explains the setup to them. Tried on macOS so far, not on Windows or
Linux. The app must be reached
over https at `TINY_FILES_PUBLIC_URL`.

### REST API

| Method | Path | Description |
|--------|------|-------------|
| GET/POST | `/api/v1/files?folder_id=` | A folder's listing / upload (multipart: `folder_id` and/or `target`, then one or more `file` parts, each optionally after a `modified` time in RFC 3339) |
| GET/DELETE | `/api/v1/files/{id}` | One file's metadata / move to the trash (members) |
| GET    | `/api/v1/files/{id}/content` | The content, always as a download |
| GET    | `/api/v1/files/{id}/thumbnail` | JPEG thumbnail of an image (404 otherwise) |
| GET/POST | `/api/v1/files/{id}/versions` | Versions, newest first / upload a new one (multipart `file`; 409 if unchanged) |
| GET    | `/api/v1/files/{id}/versions/{n}/content` | One version's content |
| POST   | `/api/v1/files/{id}/versions/{n}/restore` | Make version n current again (as a new version) |
| POST   | `/api/v1/files/{id}/move` | `{"folder_id": n}` (or `null` for the top level): move into a folder you see (409 `name-taken`) |
| POST   | `/api/v1/files/{id}/rename` | `{"name": ".."}` (409 `name-taken`; members) |
| GET    | `/api/v1/files/{id}/attachments` | The records a file is attached to |
| GET/POST/DELETE | `/api/v1/attachments?target=crm:deal:4` | A record's files / attach `{"file_id", "target"}` / detach (`&file_id=`) |
| GET    | `/api/v1/trash` | The files in the trash, with the day each is removed |
| POST   | `/api/v1/trash/{id}/restore` | Restore from the trash (409 `restore-folder-first`) |
| DELETE | `/api/v1/trash/{id}` | Remove for good (`files.delete`) |
| GET    | `/api/v1/trash/folders` | The folders in the trash |
| POST   | `/api/v1/trash/folders/{id}/restore` | Restore with everything deleted with it (409 `restore-folder-first`; members) |
| DELETE | `/api/v1/trash/folders/{id}` | Remove for good with everything in it (`files.delete`) |
| GET/POST | `/api/v1/folders` | All folders / create one |
| DELETE | `/api/v1/folders/{id}` | Move to the trash with everything in it (409 `folder-holds-hidden`; members) |
| POST   | `/api/v1/folders/{id}/rename` | `{"name": ".."}` (409 `name-taken`; members) |
| POST   | `/api/v1/folders/{id}/move` | `{"parent_id": n}` (or `null`): move with everything in it (409 `name-taken`, `folder-into-itself`; members) |
| PUT    | `/api/v1/folders/{id}/access` | `{"group_ids": [..]}`: restrict to these groups (`[]` lifts it) |
| GET    | `/api/v1/usage` | Bytes used, quota and size limit |
| GET    | `/api/v1/search?q=` | Suite search endpoint (below) |

## tiny-time

Time tracking (ADR 38). **My week** shows a row per project or task
and a cell per day; hours save as you type (`1:30`, `1,5`, `90m`,
`2h 15m`; a plain number is hours). A cell with several entries, or
with start and end time, links to the entry list instead. "Copy last
week's rows" brings the rows without hours. The **timer** (one per
person) writes an entry with start and end when stopped, rounded up
to the step set in the settings. Projects and tasks come from
tiny-projects, asked as the reader, so restricted projects stay
hidden.

**Weeks** are submitted as a whole; only open entries can be changed,
and only by their owner. Approval is a setting (with rounding, under
Settings; changed by holders of `time.settings.manage`, which admins
have), off by default: off,
submitting approves the week; on, people holding
`time.entries.approve` approve it or send it back with a note, but
never their own week (ADR 76). Booking on a project needs the right to
see it.
They and admins see everyone's hours; members only their own. Admins
open an approved week again (audit `time.week_reopened`). Guests don't
get in.

**Pay** (step 2): admins give each person a pay model from a date on,
hourly or a fixed salary with contracted hours, working days, a German
state for public holidays and an optional overtime cap, and record
overtime paid out ("Team"). They record absences on a page of their own
("Absences"), where everyone sees their own days. "My month" shows each person
their own statement: hours by project and day, and the pay (hourly) or
target, difference and overtime balance (fixed). Admins close a month,
which locks it and keeps its statement; CSV and a print view (save as
PDF) go to the payroll accountant. Others' pay data needs
`time.pay.read` and every look is logged (`pay.viewed`); it never goes
out over MCP.

**Working time** (step 3): a sheet per month with start, end, breaks,
hours and rest per day, from all recorded entries, and the ArbZG checks
as warnings (over 10 h, breaks of 30/45 minutes, 6 h in a row, 11 h
rest, Sundays and public holidays, overlapping entries). Each person
sees their own; approvers and `time.pay.read` pick anyone. CSV and
print view.

**Reports** (step 4): hours by project, task, customer, person or day
over a period, with the billable share and each project's budget used
(80 % and 100 % warnings), as CSV too. A project's customer and budget
are set in tiny-projects; hours without a project can name a customer
themselves. tiny-projects (project page) and the CRM (a contact's
company) show an "Hours" panel with the totals.
While tiny-projects is unreachable, reports by customer say so and the
panels stay away, instead of guessing whose hours they are (ADR 69).

**Shift roster** (ADR 99): holders of `time.roster.manage` (admins have
it) plan a week at `/roster`: who works when, with break, position and
note, and which shifts are still open. Holidays and absences are in the
grid. The others see a week once it is published, and everyone whose
shifts changed gets them by mail. People see only their own shifts unless
the settings show them the whole roster. Teams without shifts switch it
off (`time.roster`).
A week is filled from a usual week (`/roster/usual`) or from an earlier
one; shifts on holidays and absences are left out and listed. The draft
warns about absences, overlapping shifts and the working-time rules, and
shows contracted next to planned hours, but it never blocks. People find
their shifts in tiny-calendar, can take over past ones into their hours
after checking them, and get the week as CSV or on paper.
If the settings allow it (ADR 101), people ask for open shifts and offer
or swap their own at `/roster/swaps`; a planner consents.

**Billing** (step 5): customer billing in tiny-orders reads approved,
billable hours from Tiny Time and marks them billed on an invoice, so
an hour is never billed twice. Deleting a draft gives the hours back.
Holders of `orders.invoices.issue` may do this; approvers may only
look. Web UI at `/`, REST API at `/api/v1`, MCP at `/mcp`
(4 tools: `log_time`, `list_time`, `time_report`, and `my_shifts` with
the shift roster).

### REST API

| Method | Path | Description |
|--------|------|-------------|
| GET/POST | `/api/v1/entries` | List (`user_id`, `from`, `to`, `project_id`, `task_id`, `status`) / create (`minutes`, `duration` or `start_time` + `end_time`) |
| GET/PUT/DELETE | `/api/v1/entries/{id}` | One entry; changes only while open, by its owner |
| GET/DELETE | `/api/v1/timer` | The caller's running timer / discard it |
| POST   | `/api/v1/timer/start`, `/api/v1/timer/stop` | Start; stop writes the entry |
| GET    | `/api/v1/weeks/{2026-W51}` | The caller's week (status, minutes) |
| POST   | `/api/v1/weeks/{week}/submit`, `…/withdraw` | Submit the open entries / take them back |
| GET    | `/api/v1/weeks/pending` | Weeks waiting for approval (approvers) |
| POST   | `/api/v1/weeks/{week}/users/{id}/approve`, `…/return`, `…/reopen` | Approve, send back (`{"note"}`), open again (admins) |
| GET    | `/api/v1/report?from=&to=&group_by=&user_id=&project_id=&crm_company_id=` | Hours by `project` (with budget), `task`, `customer`, `user` or `day`; `/api/v1/report/csv` as CSV |
| GET    | `/api/v1/hours?project_id=` / `?crm_company_id=` | All-time totals of everyone on a project or for a customer (the "Hours" panels) |
| GET    | `/api/v1/billable?crm_company_id=&project_id=&from=&to=` | Approved, billable, unbilled entries for customer billing |
| POST   | `/api/v1/entries/mark-billed` | `{invoice_id, entry_ids}`: mark billed, all or nothing (409) |
| POST   | `/api/v1/entries/unbill` | `{invoice_id, entry_ids?}`: give a draft's entries back |
| GET/PUT | `/api/v1/settings` | `approval_required`, `rounding_minutes`, `roster_for_everyone`, `roster_swaps` (`time.settings.manage` changes them) |
| GET/POST | `/api/v1/pay-models?user_id=` | Pay models / add one (admins); `DELETE …/{id}` |
| GET/POST | `/api/v1/absences?user_id=&from=&to=` | Absences / record a period (admins); `DELETE …/{id}` |
| GET/POST | `/api/v1/overtime?user_id=` | Overtime paid out / book it (admins); `DELETE …/{id}` |
| GET    | `/api/v1/statements/{user}/{2026-11}` | A month's statement; `…/csv` as CSV |
| POST   | `/api/v1/statements/{user}/{month}/close`, `…/reopen` | Close (`{"force"}`) / open the latest closed month again (admins) |
| GET    | `/api/v1/team` | Everyone's pay model and balance (`time.pay.read`) |
| GET    | `/api/v1/holidays?year=&state=` | Public holidays of a German state |
| GET    | `/api/v1/dates?from=&to=&lang=` | For the calendar (ADR 94): public holidays in one's own state, who is away on which day, without the reason, and the caller's own published shifts |
| GET    | `/api/v1/days-off/{user}?from=&to=` | For booking pages (ADR 96), with the stack secret only: the days someone is away or that are a public holiday, as dates alone |
| GET    | `/api/v1/worktime/{user}/{2026-11}` | Working-time sheet with ArbZG warnings; `…/csv` as CSV |
| GET    | `/api/v1/roster/weeks/{2026-W51}` | The published shifts the caller may see; `?draft=true` what is being planned, with its `revision`, `warnings` and `hours`; `…/csv` as CSV. The draft and everything below need `time.roster.manage` |
| POST   | `/api/v1/roster/weeks/{week}/publish` | Publish the draft: `{"revision"}`; 409 if it changed since it was read |
| POST   | `/api/v1/roster/weeks/{week}/fill` | Add the shifts of the usual week, or of `{"from": "2026-W50"}`; answers with `added` and `left_out` |
| GET/POST | `/api/v1/roster/usual` | The usual week / add a shift to it: like a shift, with `weekday` (1 = Monday) instead of `date`; `PUT/DELETE …/{id}` |
| POST   | `/api/v1/roster/shifts` | Plan a shift: `{"date", "start_time", "end_time", "break_minutes"?, "user_id"?, "position_id"?, "note"?}`; `GET/PUT/DELETE …/{id}` |
| GET    | `/api/v1/roster/swaps` | Shifts to take, one's own and requests (ADR 101); 404 while the settings don't allow it. Every change below answers with the same |
| POST   | `/api/v1/roster/swaps/offers` | Offer one's own shift: `{"shift_id"}`; `DELETE …/{shift_id}` takes it back |
| POST   | `/api/v1/roster/swaps/requests` | Ask for a shift: `{"shift_id", "return_shift_id"?}`; `DELETE …/{id}` withdraws or declines, `POST …/{id}/agree` (who has the shift), `…/approve` (`time.roster.manage`) |
| GET/POST | `/api/v1/roster/positions` | Positions / add one: `{"name"}`; `PUT/DELETE …/{id}` |

## tiny-mail

Mail for the org's own domain (ADR 77, [plan](docs/plans/mail.md)). So
far it is the **domain assistant**: people holding `mail.domains.manage`
(admins have it) add a domain and pick the mail provider or enter what it
asks for. The page then shows, for receiving, SPF, DKIM and DMARC, what is
right, what is missing and what has to go, with copy buttons, and warns
when mail arrives somewhere else today. Nothing is changed in DNS, and no
host found there is contacted.

It looks again every half hour during the setup and once a day after
that. When a record that was right is gone, all admins get a mail in
their language, sent by tiny-auth. Presets are data in
`crates/tiny-mail/src/presets.rs`; add a provider only with the values
from its own help pages.

**Email addresses** (ADR 82) appear where the instance has a service that
creates them, set with `TINY_MAIL_PROVISIONER_URL` and
`TINY_MAIL_PROVISIONER_TOKEN`. People holding `mail.addresses.manage`
(admins have it) create an address and give it to a person or the team.
The person gets a mail, creates the password in tiny-mail and sees it
once; nobody else learns it, and tiny-mail doesn't store it. A team
address becomes a shared mailbox in tiny-crm. Any service that speaks the
[contract](docs/spec/mail-provisioner.md) will do. To try the pages, run
the fake one and point tiny-mail at it with the token `dev`:

```bash
cargo run -p tiny-mail-provisioner-client --features fake --example fake_provisioner
```

### REST API

Domains need `mail.domains.manage`, addresses `mail.addresses.manage`;
the password of one's own address needs neither.

| Method | Path | Description |
|--------|------|-------------|
| GET    | `/api/v1/health` | Health check |
| GET    | `/api/v1/providers` | The presets: what each asks the org for, and its IMAP and SMTP servers |
| GET/POST | `/api/v1/domains` | All domains with the last check / add one: `{"name", "provider", "mx"?, "spf"?, "dkim"?}` |
| GET/PUT/DELETE | `/api/v1/domains/{id}` | One domain / change its provider or records / forget it (DNS and mail stay as they are) |
| POST   | `/api/v1/domains/{id}/check` | Look at the DNS records now |
| GET/POST | `/api/v1/addresses` | All addresses, how many are included and used / create one and give it to a person or the team |
| GET    | `/api/v1/addresses/{address}` | One address |
| PUT    | `/api/v1/addresses/{address}/holder` | Give it to someone else; the old password stops working |
| POST   | `/api/v1/addresses/{address}/reset` | Make a person's password stop working; they are told and create a new one |
| POST   | `/api/v1/addresses/{address}/password` | A new password for one's own address, in this answer only |
| POST   | `/api/v1/addresses/{address}/connect` | Connect a team address to tiny-crm as a shared mailbox |
| POST   | `/api/v1/addresses/{address}/delete` | Delete it with its mail, for good; the address goes in the body |

MCP tools at `/mcp`: `list_mail_domains`, `check_mail_domain`,
`list_mail_addresses`.

## tiny-calendar

Appointments of people and teams, next to the suite's own dates (ADR 79,
89 to 96; [plan](docs/plans/calendar.md)).

Everyone has a calendar of their own, of which colleagues and admins see
only when it is taken until its owner shares more. Team calendars are
open to members or restricted to groups. Events repeat at most once a day
and can be changed for one occurrence, for one and all after it, or as a
whole. Deleted ones can be restored for 30 days.

The pages show a week or a month, on a phone as a list, with the calendars
to switch on and off next to it. Times are in the person's zone; an event
in another zone shows both. `/import` takes an `.ics` file of up to 10 MB,
shows what is in it, and adds only events the calendar doesn't have yet.

Everyone can have a mail before an event, also before one they can only
read. tiny-auth sends it, so it needs the SMTP settings there and
`TINY_STACK_SECRET`; the link in it uses `TINY_CALENDAR_PUBLIC_URL`. One
that couldn't be sent within an hour is dropped.

Tasks and invoices that are due, public holidays, one's own shifts and who
is away show in the week and the month and can be switched off one by one. They are read
live from the other apps, as the person looking. Colleagues learn that
someone is away, but not why. The holidays are those of the state in the
person's pay model in tiny-time, or the nationwide ones.

An event can be linked with contacts, deals and projects. Their pages then
list it under "Events", for those who may read it.

Everyone can subscribe to a calendar they see from another program, at a
secret address (`/feed/{token}.ics`) that they make under "All calendars".
It is read-only, shows what that person may see, and is shown only once.
Google and Outlook on the web fetch it from the internet, Google sometimes
only once a day. The address uses `TINY_CALENDAR_PUBLIC_URL`.

Calendar programs on phones and computers can show and change events, over
CalDAV (`/dav/`, found through `/.well-known/caldav`). Under "All
calendars", `/devices` makes a password for each device, which opens
nothing but the calendar, and explains the setup for iPhone, Mac, Android
(with DAVx⁵) and Thunderbird. A device shows the calendars the person can
read. It can't add, rename or delete calendars. A reverse proxy has to let
the methods `PROPFIND` and `REPORT` through; this needs
`TINY_STACK_SECRET` and `TINY_CALENDAR_PUBLIC_URL`.

Members can invite colleagues and people outside to an event. Colleagues
answer under `/invitations`; with a yes or a maybe the event is in their own
calendar and follows its changes. People outside get a mail and answer in
their mail program or on a page without signing in. That needs a mailbox of
tiny-crm, which an admin chooses on `/settings`; without one the organiser
passes the address of that page on. Answers by mail come in through
tiny-crm. A reverse proxy has to let `/invitation/` through without a
sign-in of its own. `/free` compares the calendars of several people and
lists the times that suit all of them.

On `/outside` people connect calendars they keep elsewhere: at a secret
address, or with their sign-in at Google or Microsoft once an admin has
[set that up](docs/guides/calendar-oauth.md). Their hours count as busy, and
nothing else about them is stored (ADR 95).

On `/booking` members open a page (`/book/{slug}`) where people outside
choose a free time in their calendar without signing in (ADR 96). They set
the hours of each weekday, the length, a break around appointments, the
notice and how far ahead. Visitors see free times only; they get a mail
from the mailbox above and can cancel on the page of their appointment.
They become contacts in tiny-crm, if the page is set that way. An admin can
enter the address of the privacy policy on `/settings`. A reverse proxy has
to let `/book/` through and pass on the client's address in
`X-Forwarded-For`, which the limits against abuse count by.

### REST API

| Method | Path | Description |
|--------|------|-------------|
| GET    | `/api/v1/health` | Health check |
| GET/POST | `/api/v1/calendars` | Calendars the person sees, with their `access` / add a team calendar: `{"name", "color"?, "group_ids"?}` |
| GET/PUT/DELETE | `/api/v1/calendars/{id}` | One calendar / rename or recolour / to the trash |
| PUT    | `/api/v1/calendars/{id}/access` | `{"share": "busy" \| "read" \| "edit"}` for one's own, `{"group_ids"}` for a team calendar |
| GET/POST/DELETE | `/api/v1/calendars/{id}/feed` | The person's own subscription, or `null` / make a secret address, shown in this answer only, in place of the one before / switch it off |
| GET    | `/api/v1/entries?from=&to=&calendar_id=&zone=` | What is in the calendars, one entry per occurrence; taken time without details as `busy` |
| POST   | `/api/v1/events` | Add an event: `{"title", "start", "end", "all_day"?, "zone"?, "repeat"?, "calendar_id"?, "reminder_minutes"?, "links"?, …}` |
| GET/PUT/DELETE | `/api/v1/events/{id}` | One event / change / delete, with `scope` `all`, `one` or `following`, `occurrence` and `etag` |
| GET    | `/api/v1/events/{id}/occurrences/{occurrence}` | One occurrence with its own time and details |
| PUT    | `/api/v1/events/{id}/reminder` | The person's own reminder by mail: `{"minutes": 30}`, `null` for none, at most four weeks |
| POST/DELETE | `/api/v1/events/{id}/links` | Link the event with a record or no longer: `{"target": "crm:contact:12"}`, also `crm:deal:…` and `projects:project:…`; `?target=` to remove |
| POST   | `/api/v1/events/{id}/guests` | Invite: `{"person_ids", "emails"}`; again for someone no mail reached |
| DELETE | `/api/v1/events/{id}/guests/{guest}` | Take an invitation back |
| GET/POST | `/api/v1/outside` | Calendars the person keeps elsewhere, whose hours count as busy / add one at a secret address: `{"name", "address"}`. `POST …/{id}/refresh` reads it now, `DELETE …/{id}` removes it. Google and Microsoft are connected on the page `/outside` |
| GET/PUT | `/api/v1/booking-page` | The person's own booking page: `{"enabled", "slug", "title", "intro", "location", "minutes", "buffer_minutes", "notice_hours", "days_ahead", "make_contact", "hours": [{"weekday", "starts", "ends"}]}` |
| GET    | `/api/v1/invitations` | The person's own invitations to events that aren't over |
| GET/PUT | `/api/v1/invitations/{id}` | One of them, with the next dates of a series / answer: `{"answer": "accepted" \| "maybe" \| "declined"}`, with `"occurrence"` for one date only |
| POST   | `/api/v1/invitations/reply` | An answer that came by mail, from tiny-crm with the stack secret |
| GET    | `/api/v1/linked?target=` | Events about a record that the person may read, the next ones first |
| GET    | `/api/v1/events/{id}/ics` | The event as an iCalendar file |
| GET    | `/api/v1/trash` | Deleted events and calendars; `POST …/events/{id}/restore`, `…/calendars/{id}/restore` |
| GET    | `/api/v1/search?q=` | Suite search endpoint (below) |

MCP tools at `/mcp`: `list_calendars`, `list_entries`, `read_event`,
`search_events`, `create_event`.

## tiny-books

The bookkeeping app (ADR 85, [plan](docs/plans/receipts.md)). So far it
holds **receipts** and suppliers' invoices. Every member hands in photos
(JPEG, PNG), PDFs or e-invoice XML and sees what they handed in; people
holding `books.receipts.manage` (admins have it) see and check all of
them. Other apps can't read receipts with the stack secret. Guests get
nothing, except for the tax adviser below.

- **States:** `inbox`, `checked`, `set_aside`. Only a person checks a
  receipt, next to its original, and only when supplier, date and total
  are there and the amounts per tax rate add up. A tax one or two cents
  from ours is taken as printed.
- **Originals** are kept in tiny-files, which has to run for handing in
  and checking. Checking locks the original for good, also after the
  receipt is reopened (ADR 86). A receipt that was never checked can be
  deleted, and its file goes to the trash.
- **Duplicates** (the same file, or the same supplier, number and total)
  are pointed out, not refused.
- **E-invoices** (ADR 87): XRechnung as CII or UBL, and ZUGFeRD and
  Factur-X PDFs, fill in the details when they are handed in. A person
  still checks them.
- **Handover** (ADR 88): a ZIP per month with the originals and CSV
  lists, for people who manage receipts. Receipts that came late,
  changed or were withdrawn after a handover are in the next one.
- **Tax adviser** (ADR 88): guests in the group chosen under Settings
  read checked receipts, their originals and the handovers.
- **Bank** (ADR 98): tiny-orders passes on the outgoing payments of the
  statements imported there, if the person importing holds
  `books.receipts.manage`. `/bank` suggests the receipt each one paid, a
  person confirms, and what is left is the list "paid, but no receipt".
  Payments that need none are taken off it, which clears their payee and
  text. Only people who manage receipts see any of this.
- **Billing on** (ADR 102): a checked receipt becomes a line of an open
  invoice draft in tiny-orders, or of a new one, for people who hold
  `orders.invoices.issue`. Only that line says that it is billed, so it is
  free again when the line or the draft goes.
- **Reading photos and plain PDFs** (ADR 103): off until an admin switches on the
  integration and someone enters the organisation's own key for Mistral or
  another provider under Settings. A receipt goes out only when a person asks
  for it, as pictures of its pages, within a limit of pages per month and per
  person and day. Of a long PDF the first pages and the last are read. What was read
  fills the form as a suggestion, without the receipt number.
- **By mail** (ADR 104): one IMAP mailbox, entered under Settings. Every PDF,
  e-invoice and photo that arrives there becomes a receipt in the inbox, seen
  only by people who manage receipts, up to 200 a day. Mails stay in the
  mailbox.
- Payments, a category, a tiny-projects project, and for a foreign
  currency the amount that left the account can be added. The history
  only grows.

### REST API

Everything but `health` needs a signed-in member; the tax adviser can
read, except for the history. A receipt they may not
see is a 404.

| Method | Path | Description |
|--------|------|-------------|
| GET    | `/api/v1/health` | Health check |
| GET/POST | `/api/v1/receipts` | List (`?state=&q=&month=2027-03&category_id=&project_id=&limit=&offset=`) / hand in files as multipart `file` parts; each becomes a receipt, and refused ones are named |
| GET/PUT/DELETE | `/api/v1/receipts/{id}` | One receipt / change its details (send the `revision` you saw; 409 when it changed) / delete one that was never checked |
| GET    | `/api/v1/receipts/{id}/file` | The original |
| POST   | `/api/v1/receipts/{id}/check`, `/set-aside`, `/reopen` | Change the state: `{"revision"}`; needs `books.receipts.manage` |
| POST   | `/api/v1/receipts/{id}/payments` | Add a payment: `{"paid_on", "amount_cents"}`; `DELETE …/payments/{payment}` removes it |
| GET    | `/api/v1/receipts/{id}/einvoice` | What the e-invoice says; 404 without one |
| GET    | `/api/v1/receipts/{id}/events` | The history |
| GET/POST | `/api/v1/categories` | Categories / add one; `PUT /api/v1/categories/{id}` renames or retires it |
| POST   | `/api/v1/receipts/{id}/read` | Send its pages as pictures to the provider that is set up and return its suggestion (ADR 103): `{"agree_to_host": "api.mistral.ai"}` the first time; nothing changes on the receipt |
| GET/POST | `/api/v1/handovers` | Months handed over / hand one over: `{"month": "2027-03"}`; needs `books.receipts.manage` |
| GET    | `/api/v1/handovers/{id}/zip` | Its ZIP, in the language of `Accept-Language` |
| GET/POST | `/api/v1/billing/{receipt_id}` | The invoice it is billed on, or `null` / bill it on: `{"invoice_id"}`, `{"crm_company_id"}` or `{"crm_contact_id"}`, and `text`; 409 when it is billed already |
| POST   | `/api/v1/bank/statements` | Outgoing payments of one statement: `{"account", "entries", "take_similar"}`; importing twice adds nothing. This and everything below `/bank` needs `books.receipts.manage` |
| GET    | `/api/v1/bank/transactions` | `?view=open\|matched\|set_aside&limit=`, with a suggestion for open ones |
| POST/DELETE | `/api/v1/bank/transactions/{id}/matches` | Match with receipts: `{"receipts": [{"receipt_id", "bank_cents"}], "payments": []}` / undo |
| POST   | `/api/v1/bank/transactions/{id}/set-aside`, `/take-back` | It needs no receipt / it does after all |

MCP tools at `/mcp`, reading only: `list_receipts`, `get_receipt`,
`list_receipt_categories`. Text from receipts is marked as foreign.

## Suite-wide search

A search bar in every app's navbar (ADR 35) searches all apps at once:
`/` or Ctrl/⌘+K focuses it, results appear while typing, grouped by
app, Enter opens `/search` with all results. Every app answers
`GET /api/v1/search?q=&limit=&kinds=` (`kinds=contact,deal` leaves out
the rest) from its own SQLite FTS5 index (kept
current by triggers) with the caller's permissions; the bar forwards
the user's own session token. Apps that don't answer within 1.5 s are
named instead of failing the search.

**Slash commands** (ADR 48): a line starting with `/` runs a command
instead: `/new task Draft homepage copy`, `/new contact Jane Roe`,
`/invoices`, `/settings`, `/deutsch`. Pressing `/` opens the bar with
the slash typed and lists every command you may run. The rest of the
line becomes the title; a command that needs a record (a task's
project) asks for it in the bar, then opens the create form filled in.
Commands never save anything themselves. Every app lists its commands
at `GET /api/v1/commands?lang=`, filtered by the caller's rights.

## CRUD & editing UX

Both apps have full create/read/update/delete on every entity, in the
web UI, the REST API, and the client crates. Edits in the web UI go
through one form per record (inline cell editing was removed for
good, see ADR 7):

1. **Modals** — the `edit` button on each row opens a Bulma modal
   (loaded via HTMX into `#modal-container`). Creating works the same
   way: the small "Add …" button in each table's header opens the same
   form (`GET/POST /{entity}/new`); there are no create bars on the
   list pages.
2. **Full page** — the same edit URL without JavaScript renders a
   plain page; all forms post normally and redirect (303).

Mutations made from a modal or delete button respond with an
`HX-Redirect` header (HTMX) or a 303 redirect (plain), so list pages
stay consistent. Deletes ask for confirmation via `hx-confirm`.
Without JavaScript everything still works: edit links are real anchors, forms post and redirect.

Optional fields of a longer form sit in a fold (`.suite-fold`, ADR 107)
that names what is set inside while it is closed.

MCP servers currently expose read/create tools; update/delete MCP
tools are a planned follow-up (REST + client crates already have them).

## tiny-orders

Orders ingested from configured **order sources** plus local
**invoicing** (ADR 18). Customers are tiny-crm contacts, matched by
email at ingest time (`crm_contact_id` loose reference, resolved live
at read time).
tiny-crm shows each contact's buying history (orders + invoices) on
the contact detail page via reverse links — hidden when tiny-orders
is down or not deployed (ADR 6/11).

**Permissions** (ADR 37): every member reads orders and invoices.
Setting up order sources needs `orders.sources.manage`; creating,
changing and deleting invoices needs `orders.invoices.issue` (web,
REST, MCP; the buttons are hidden without it), the same for quotes
`orders.quotes.manage`; changing the settings (seller details, sending
mailbox, defaults for quotes) needs `orders.settings.manage`.
Admins have all of them and grant them to groups in tiny-auth. tiny-orders is closed to guests.

- **Orders are read-only locally** — the external system is the source
  of truth; ingestion upserts by `external_id` and overwrites local
  copies. The web UI offers sync buttons instead of editing.
- **Order sources (ADR 18)** — external systems orders come from, managed
  on the `/sources` page (or `/api/v1/sources*`), stored in the DB —
  no env-var configuration:
  - **Fetch (pull)**: the app calls `GET {base_url}/orders` per source
    (optional bearer token), per source ("Sync now") or all at once
    ("Sync all fetch sources" on the orders page). A failing source is
    reported by name without aborting the others.
  - **Push**: external systems `POST` a single order or a JSON array to
    `/api/v1/sources/{id}/ingest` with the source's auto-generated
    ingest token as bearer. The token is shown once, when the source
    is made and after "New token" (it is stored as a hash, ADR 75); the
    Sources page shows a curl example to fill it into. The endpoint bypasses stack session auth (external
    callers are not stack users) and enforces the ingest token itself.
    "New token" replaces it (ADR 68).
  - Syncing needs `orders.sources.manage`, like setting up a source. A
    stored fetch token is cleared when the source's address moves to
    another server (ADR 68).
  - Both paths run one shared pipeline: validate, match customers to
    CRM contacts by email, upsert by `external_id`.
- **Quotes** (ADR 64) are written on `/quotes` with the invoice's line
  editor. Finalising gives a quote its number `AN-<year>-<seq>`, a date
  it is valid until, and a lock; a change is a new version. It is
  downloaded as a PDF or sent through the same mailbox as invoices.
  Someone records the customer's answer, and an accepted quote becomes
  an invoice draft in one click ([plan](docs/plans/quotes.md)).
  A quote can start from a deal in tiny-crm and move it on, and an
  accepted one can become a project in tiny-projects.
- **Invoices are managed locally** (ADR 39): with line items, a
  tiny-crm recipient (company and/or contact), their own currency,
  service period and tax case (standard 19 %/7 % per line, zero rated,
  exempt, small business, reverse charge, intra-community, export, not
  taxable). Each invoice has its page `/invoices/{id}`: a draft is
  edited there with its lines (no JavaScript needed) and issued; issuing
  checks recipient, lines, service period and exemption reasons, then
  keeps a snapshot of the recipient and totals. An order starts a draft
  from its lines; "New invoice" starts one for a CRM recipient. Tax is
  summed per rate and rounded once per rate (EN 16931).
- **Seller and buyer (ADR 40)** — the seller is filled in on the
  settings page, `/settings` (`/seller` redirects there; address, VAT ID or tax number, billing email, IBAN,
  default payment terms, small business under § 19 UStG); the buyer's
  billing details are kept in tiny-crm on the company or contact.
  Issuing checks both for what an e-invoice needs, names the missing
  part, and freezes both in the invoice's snapshot. New drafts are due
  by the buyer's payment terms, else the seller's, else 30 days.
  **Bookkeeping rules (ADR 15/26)**: numbers come from a per-year counter
  table — `RE-<year>-<seq>` (plan B17), assigned when the invoice is issued
  (drafts have none), never reused, fresh sequence each year in
  `TINY_INVOICE_TZ` (GoBD); status only moves forward
  (`draft → sent → paid`, `draft|sent → cancelled`), and lines,
  recipient and dates are fixed once sent (the database refuses changes
  to issued lines); only **draft** invoices can be
  hard-deleted — issued invoices are set to `cancelled` instead;
  dashboard totals are **grouped by currency**, never summed across.
- **Order provenance (ADR 25)**: each order belongs to the source that
  delivered it; another source can't overwrite it. Managing sources
  needs an admin (ADR 24).
- **External order contract** (ADR 13/18): `GET {base_url}/orders`
  returns a JSON array of orders (`external_id`, `customer_email`,
  `status`, `total_cents`, `currency`, `ordered_at`, `lines[]`); the
  push ingest endpoint accepts the same order objects (single or
  array).

### REST API

| Method | Path | Description |
|--------|------|-------------|
| GET    | `/api/v1/health` | Health check (suite-wide shape) |
| GET    | `/api/v1/stats` | Order count, per-currency completed revenue, open invoices, per-currency outstanding |
| GET    | `/api/v1/orders` | List orders (`?status=&crm_contact_id=`), CRM-enriched |
| GET    | `/api/v1/orders/{id}` | One order with line items |
| POST   | `/api/v1/sync` | Sync all enabled fetch sources → `SyncReport` (needs `orders.sources.manage`) |
| GET/POST | `/api/v1/sources` | List / create order sources (create returns the generated ingest token) |
| GET/PUT/DELETE | `/api/v1/sources/{id}` | Read / update / delete a source (fetch token is write-only) |
| POST   | `/api/v1/sources/{id}/sync` | Fetch-sync one source → `SyncReport` |
| POST   | `/api/v1/sources/{id}/rotate-token` | A new ingest token; the old one stops working (ADR 68) |
| POST   | `/api/v1/sources/{id}/ingest` | **Push ingest** — external systems write orders here with the source's ingest token (bypasses session auth, ADR 18) |
| GET/POST | `/api/v1/invoices` | List / create a draft: from an order (`order_id`, at most one invoice per order) or for a CRM recipient (`crm_company_id`, `crm_contact_id`) |
| GET/PUT/DELETE | `/api/v1/invoices/{id}` | Read with lines and tax groups / replace a draft's header and lines (`InvoiceDraft`) / delete a draft |
| POST   | `/api/v1/receipt-lines` | Bill a receipt of tiny-books on (ADR 102): `{receipt_id, text, net_cents, currency}` with `invoice_id`, `crm_company_id` or `crm_contact_id`; needs `orders.invoices.issue` |
| GET    | `/api/v1/receipt-lines/{receipt_id}` | The invoice a receipt is billed on, or `null` |
| POST   | `/api/v1/invoices/{id}/issue` | Issue a draft: checks, number, issue date, snapshot, `sent` |
| PUT    | `/api/v1/invoices/{id}/status` | `{status}`: `paid` or `cancelled` |
| GET/POST | `/api/v1/quotes` | List quotes (`?status=draft\|open\|expired\|accepted\|declined\|replaced&crm_deal_id=`) / start a draft (ADR 64) |
| GET/PUT/DELETE | `/api/v1/quotes/{id}` | Read with lines, tax groups and versions / replace a draft's content (`QuoteDraft`) / delete a draft |
| POST   | `/api/v1/quotes/{id}/finalise` | Number, date and snapshot, then locked; the version before becomes `replaced` |
| POST   | `/api/v1/quotes/{id}/new-version` | The next version of an open or declined quote, as a draft |
| POST   | `/api/v1/quotes/{id}/send` | `{to?, update_deal?}`: send the PDF by email, a draft is finalised first; logged on the quote (`sends` in its detail) |
| POST/DELETE | `/api/v1/quotes/{id}/answer` | `{answer: accepted\|declined, answered_on?, note?, accept_expired?, update_deal?}`: record the answer / take it back |
| POST   | `/api/v1/quotes/{id}/project` | Create the accepted quote's project in tiny-projects, as the caller |
| POST   | `/api/v1/quotes/{id}/invoice` | The invoice draft for an accepted quote; needs `orders.invoices.issue` |
| GET    | `/api/v1/quotes/{id}/quote.pdf` | The quote as a PDF; 404 for drafts |
| GET/PUT | `/api/v1/quote-defaults` | Validity in days and texts new quotes start with; `orders.settings.manage` changes them |
| GET/PUT | `/api/v1/seller` | Seller settings (ADR 40): everyone reads, `orders.settings.manage` changes |
| GET    | `/api/v1/invoices/{id}/xrechnung.xml` | The e-invoice (ADR 41): CII to EN 16931 / XRechnung 3.0; 404 for drafts |
| GET    | `/api/v1/invoices/{id}/invoice.pdf` | The invoice PDF (ADR 42): ZUGFeRD, PDF/A-3b with the XRechnung attached; 404 for drafts |
| POST   | `/api/v1/invoices/{id}/send` | Send an issued invoice by email through the seller's tiny-crm mailbox (ADR 43): `{to?, include_xml?}`; logged on the invoice (`sends` in its detail) |
| GET    | `/api/v1/dates?from=&to=` | For the calendar (ADR 94): issued invoices with an open amount by due date |
| GET    | `/api/v1/contacts/{id}/orders` | Reverse link: orders for a CRM contact |
| GET    | `/api/v1/contacts/{id}/invoices` | Reverse link: invoices for a CRM contact |

MCP at `/mcp` (12 tools: `list_orders`, `get_order`, `sync_orders`,
`list_sources`, `list_invoices`, `get_invoice`, `create_invoice_draft`,
`list_quotes`, `get_quote`, `create_quote_draft`, `billing_preview`,
`stats`).

## Dev toolbar (ADR 19)

Set `TINY_DEV=1` on any app process to get a fixed bottom bar on
every page: a **DEV MODE** badge + app name (so dev settings are
obvious at a glance), per-app links (health, sources, admin), and —
on tiny-auth — the **latest magic sign-in link + code**, published
whenever a link is requested in dev-mail mode and cleared when
redeemed. No more log diving for fresh links. Served from `tiny-ui`
like the app picker; JSON APIs and HTMX partials are untouched.
Future dev tools plug in as toolbar items. Off by default (it can
display credentials). **In docker compose**, pass it via `.env`
(`echo TINY_DEV=1 > .env`), the shell (`TINY_DEV=1 docker compose up`),
or a per-service `TINY_DEV: "1"` override — the compose file
interpolates `${TINY_DEV:-}` into every service (ADR 21).

## Auth (tiny-auth)

Passwordless, per-stack auth (ADR 17) — each org runs their own
isolated stack with its own tiny-auth; there is no shared auth across
stacks.

- **Sign-in**: email a magic link or a 6-digit code (macOS/iOS
  autofill via `autocomplete="one-time-code"`). No passwords.
- **One login covers everything**: the `tiny_session` cookie
  (host-only by default, so it works across all app ports on
  localhost; `TINY_COOKIE_DOMAIN` shares it across subdomains, ADR 23)
  is validated by every app's middleware against tiny-auth; API/MCP
  clients use the same token as a bearer token.
- **Roles and lifecycle** (ADR 24, 37): `admin`, `member` and
  `guest`. Admins invite, change roles, sign users out everywhere and
  remove users (never the last admin). Apps see the caller and its
  role; writes are logged as `audit` events.
- **Groups and capabilities** (ADR 37): admins bundle people into
  groups at `/admin/groups` and grant groups capabilities such as
  `files.delete` or `crm.mailboxes.manage` (admins have all; without a
  grant only admins may). Changes apply in every app within a minute.
  Guests see only what is shared with their groups; apps that don't
  support guests yet turn them away.
- **Apps the org uses** (ADR 97): admins switch apps off and on at
  `/admin/apps` or with `PUT /api/v1/org/features/{id}`
  (`{"enabled", "with_related"?}`). An app that is off answers 404 (sync
  programs and shops 503), disappears from the other apps within a minute
  and keeps its data. Areas have a switch of their own: `crm.deals`,
  `crm.tickets` (without them no mail is fetched), `orders.sources`,
  `orders.quotes`, `orders.recurring`, `orders.bank`, `time.pay`,
  `time.roster`, `calendar.booking`, `books.bank` and `books.billing`.
  `TINY_SWITCHED_OFF` is what a new org starts without.
- **Invite-only**: the initial admin comes from `TINY_ADMIN_EMAIL`;
  everyone else is invited from the admin page (`/admin` on tiny-auth)
  or `POST /api/v1/admin/invites`, with the role the account gets
  (`member` unless said otherwise, ADR 59).
- **Device passwords** (ADR 83): a program that works on its own, such as
  folder sync, gets a password of its own for one purpose, once the
  person allows it on a page of tiny-auth. Calendar programs can't open
  one, so the person makes a password for them and types it (ADR 92):
  `GET`/`POST /api/v1/me/devices`, `DELETE …/{id}`. Their settings list
  the devices, each with a button to remove it.
- **Writes come from the app's own pages** (ADR 59): a
  state-changing request that rides on the session cookie is refused
  with 403 unless the browser says it is same-origin
  (`Sec-Fetch-Site`, else `Origin`), so one app of a stack can't act
  in another. Bearer tokens are exempt. Scripts that sent the cookie
  must send the token as `Authorization: Bearer` instead.
- **Sign-in link limits** (ADR 22, 59, 68): in 15 minutes, 5 requests
  per email from one client address, 20 mails per email in all, and 20
  requests per client address. Behind a reverse proxy the
  address comes from the last `X-Forwarded-For` entry.
- **Machine-to-machine**: inter-app calls authenticate with
  `TINY_STACK_SECRET` (applied automatically by the client wrappers).
  The secret is not an admin credential (ADR 24) and is refused on
  requests that came through a reverse proxy (ADR 68).
- **Notices to the admins** (ADR 77): `POST /api/v1/admin-notice`, only
  with the stack secret, mails a plain text to every admin in their
  language. tiny-mail uses it when a DNS record disappears.
- **Notices to one person** (ADR 82, 90): `POST /api/v1/user-notice`
  (`{"user_id", "texts": [{"locale", "subject", "body"}], "members_only"?}`)
  mails a person by id in their language. `GET /api/v1/users/{id}` returns
  their role, groups, language and time zone. Both only with the stack
  secret. tiny-calendar uses them for reminders and invitations, tiny-mail
  when someone was given an email address.
- **Fail closed**: if tiny-auth is unreachable, apps reject requests
  (401 API / redirect to login) — unlike data interop, which degrades
  gracefully. Health endpoints stay open for the app picker.
- **Dev mode is explicit** (ADR 21): only `TINY_DEV=1` enables it —
  never inferred from missing SMTP. With `TINY_DEV=1` and no SMTP,
  mails are logged and shown in the web UI / dev toolbar, so local
  development needs no mail server. Without both, mail delivery is
  **disabled** with a loud startup warning. **Getting a fresh
  sign-in link** (dev mode): open `/login` on tiny-auth and enter
  the admin email — the link and code are shown on the page and in
  the dev toolbar. (Links in old log entries expire after 15 minutes
  and are single-use; unknown emails deliberately get no mail and no
  dev-mode box, so use the exact admin email.)

## Stack

- **[Axum](https://github.com/tokio-rs/axum)** — web framework
- **[Askama](https://askama.readthedocs.io)** + **HTMX** — server-rendered UI
  (forms degrade gracefully to plain POST + redirect without JavaScript)
- **[sqlx](https://github.com/launchbadge/sqlx)** — SQLite access + migrations
- **[rmcp](https://github.com/modelcontextprotocol/rust-sdk)** — official Rust
  MCP SDK, streamable HTTP transport mounted directly on the Axum router
- **[reqwest](https://reqwest.rs)** — HTTP client used by the interop client crates
- **[Bulma](https://bulma.io)** — pure-CSS component framework, vendored in `tiny-ui`
- **[lettre](https://lettre.rs)** — SMTP mail delivery for tiny-auth magic links

## Adding the next app

1. `cargo new crates/tiny-<app> --lib` plus a thin `src/main.rs`
2. Depend on `tiny-core`; read config with `tiny_core::config`
3. Create `tiny-<app>-api` (contract types + `validate()` on inputs)
   and `tiny-<app>-client` (typed client) crates following the
   tiny-crm/tiny-projects pattern
4. Expose `/api/v1/health` (`tiny_core::health::HealthResponse::answer`,
   which turns 503 during a shutdown), serve with
   `tiny_core::serve::serve` (ADR 73), read `TINY_<APP>_URL` in other
   apps' clients
5. For interop with an existing app: depend on its client crate, store
   loose id references, resolve display names at read time with short
   timeouts and graceful degradation (see `tiny-projects/src/crm.rs`)
6. Mount the shared design language:
   `.route("/static/suite.css", get(tiny_ui::stylesheet))` plus the
   `<link>` and viewport meta in the base template, and follow the
   mobile conventions above (table containers, `is-hidden-mobile`,
   wrapping form fields)
7. Mount the shared app picker (`tiny_ui::app_picker` +
   `tiny_ui::app_picker_close`), the icon sprite (`tiny_ui::icons` at
   `/static/icons.svg`), and the mobile-nav script (`tiny_ui::nav_js`
   at `/static/nav.js`); add the burger + grid-icon button markup and
   the `<noscript>` menu fallback to the base template, and register
   the app in `tiny_core::config::SUITE_APPS`. For the home screen of
   phones (ADR 105), add the app to `APPS` in tiny-ui's `install.rs`, run
   `scripts/app-icons.sh`, put `tiny_ui::install_head("<app>")` into the
   head of the base template and `tiny_ui::phone_bar(tr)` into its bar, and
   mark links to files with `data-file` (ADR 106)
8. Mount the auth middleware (ADR 17):
   `.layer(axum::middleware::from_fn_with_state(tiny_auth_client::AuthClient::from_env(), tiny_auth_client::auth_mw))`
   and depend on `tiny-auth-client`
9. Make the app and its parts switchable (ADR 97), which is part of every
   new app and not a later step: mount `tiny_ui::features_mw` after every
   route, add the app to `tiny_core::features::FEATURES` and its texts to
   tiny-auth (`app-about-…`, `app-loss-…`), and use `tests/switched_off.rs`.
   Give each part that not everyone needs an entry in `AREAS`, with its
   name in tiny-ui (`area-…`) and a test like
   `crates/tiny-orders/tests/areas.rs`. Then look at what the other apps
   show of it: links, panels, search and commands have to do without it
10. Add an interop test like `crates/tiny-projects/tests/interop.rs`

## Licence

[AGPL-3.0](LICENSE) (`AGPL-3.0-only`, ADR 72). Whoever offers a changed
version as a service has to offer its source to the people using it;
every page links the source of the running commit at its foot
(`TINY_SOURCE_URL`, `GIT_SHA` at build time). The name and logo are not
part of the licence. Bundled work of others: [NOTICE.md](NOTICE.md).
Issues are welcome, code from others not yet:
[CONTRIBUTING.md](CONTRIBUTING.md); weaknesses go through a private
report: [SECURITY.md](SECURITY.md).

## Roadmap / not yet included

- Per-user app entitlements (users enabling only select apps) — the
  session already carries the user identity to build on
- Mail ingestion (IMAP/SMTP) — CRM messages are currently entered manually;
  planned in [docs/plans/email-tickets.md](docs/plans/email-tickets.md)
- MCP update/delete tools (REST + client crates already support them)
- See [docs/BACKLOG.md](docs/BACKLOG.md) for decided-but-open work
  (UI review, credit notes, off-site backup shipping)
- Periodic/scheduled order sync (currently on-demand via button, REST, MCP)
- Manual order↔contact link override (currently matched by email at sync)
- Next suite apps, each with a plan:
  - **customer billing** in tiny-orders: invoices with line items and
    tax, credit notes, PDF and e-invoice, billable hours at customer
    rates ([plan](docs/plans/customer-billing.md)).
- Mobile app, built on the same client crates
