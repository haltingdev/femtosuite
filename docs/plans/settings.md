---
title: Settings per app and for the whole org (one pattern, one place to find them)
status: done
created: 2026-12-21
started: 2026-12-21
done: 2026-12-21
adrs: [51]
notes: open questions decided 2026-12-21 (see "Decisions")
---

# Plan: settings per app and for the whole org

## Goal

An admin finds every setting of the suite from one place, every app
that has settings shows them the same way, and settings that belong to
the organisation (name, language, time zone, currency, logo) are set
once in the UI instead of in environment variables. Backlog items this
replaces: "Tiny admin – global settings" and "Pattern for settings per
app and global settings".

## Where we are (2026-12-21)

Every app that needed settings built its own page and storage:

| App | Page | Holds | Who edits | Storage |
|-----|------|-------|-----------|---------|
| tiny-auth | `/settings` | your language and time zone; shows your role and groups | everyone, for themselves | columns on `users` |
| tiny-auth | `/admin` (tabs) | users, invites, groups, capabilities | admins | own tables |
| tiny-crm | `/mailboxes` | email accounts (ADR 32) | `crm.mailboxes.manage` | own tables |
| tiny-crm | `/settings` | ticket categories, tags (plan crm-fields, in progress) | `crm.settings.manage` | own tables |
| tiny-orders | `/seller` | seller details for invoices, sending mailbox (ADR 40, 43) | admins | `seller_settings`, one row |
| tiny-time | `/settings` | approval required, rounding, … (ADR 38) | admins | key/value `settings` |
| projects, wiki, files | — | — | — | — |

So: three storage patterns, three names for the menu entry
("Settings", "Seller", "Mailboxes"), no page that lists them, and no
org-wide settings at all. What would be org-wide is an environment
variable today:

- `TINY_DEFAULT_LOCALE`: the language when neither the user nor the
  browser says one;
- `TINY_TZ` / `TINY_INVOICE_TZ`: the time zone for dates;
- `TINY_DEFAULT_CURRENCY`: the currency for new deals and invoices;
- no org name or logo anywhere; the invoice PDF still lacks a logo
  (customer-billing backlog).

Useful precedent: a user's language and time zone already travel with
the validated session (`tiny_auth_api::User`), so every app applies
them without an extra call.

## What we want

1. **Org settings**, edited by admins in the UI: display name, logo,
   default language, time zone, default currency. The environment
   variables become the first-start defaults only.
2. **One pattern for app settings**: each app with settings has one
   `/settings` page in the same layout, with sections; the right to
   edit is a capability `<app>.settings.manage` (admins have all).
3. **One place to find them**: a settings overview that lists your own
   preferences, the org settings (admins) and every app's settings page
   you may open; reachable from the app picker and the command bar.

Not in scope: secrets and deployment wiring (they stay environment
variables, see below), per-user settings beyond language and time zone,
a settings API for the control plane beyond reading and seeding org
settings.

## What stays an environment variable

| Kind | Variables | Why |
|------|-----------|-----|
| Wiring | `TINY_ADDR`, `TINY_DB`, `TINY_*_URL`, `TINY_*_PUBLIC_URL`, `TINY_COOKIE_*`, `TINY_*_DIR` | belong to the deployment |
| Secrets | `TINY_STACK_SECRET`, `TINY_CRM_SECRET_KEY`, `TINY_SMTP_*` | must not be readable in a UI |
| Bootstrap | `TINY_ADMIN_EMAIL` | needed before anyone can sign in |
| Platform limits | `TINY_FILES_MAX_MB`, `TINY_FILES_QUOTA_GB`, `TINY_SESSION_TTL_DAYS`, `TINY_INVITE_TTL_HOURS`, `TINY_TOKEN_TTL_MINUTES`, `TINY_MAIL_POLL_SECS` | set by the operator or the price plan (multi-org hosting), not by the org |
| Dev | `TINY_DEV*`, `TINY_PSEUDO_LOCALE` | development only |

Moving to org settings (env = default on first start):
`TINY_DEFAULT_LOCALE`, `TINY_TZ`/`TINY_INVOICE_TZ`, `TINY_DEFAULT_CURRENCY`.
`TINY_FILES_TRASH_DAYS` could follow later; it is an org choice, but
nobody has asked.

## Options

### Where org settings live

- **A. tiny-auth** (recommended). Every app already depends on it,
  admins already work there (`/admin`), and with one instance per org
  (multi-org plan) its database is the org's. Folds in the "Tiny admin"
  idea without a new service.
- B. A new `tiny-admin` app. Cleaner name, but one more container,
  database and backup per org for five fields.
- C. Each app keeps its own copy. That is today's problem.

### How apps get them

- **A. `GET /api/v1/org` on tiny-auth, cached in `tiny-auth-client`**
  (recommended): read with the stack secret, kept for 60 s, last good
  value kept while tiny-auth is down (falls back to the env defaults if
  it never answered). Background work that has no session (mail
  poller, invoice issuing, statements) needs this path anyway.
- B. Org settings travel with the session, like the user's locale. No
  extra call for requests, but background work can't use it, so it
  would only be an addition to A. Can be added later if the 60 s delay
  ever matters.

### Storage for app settings

- **A. Keep typed tables where rows have structure** (seller details,
  categories, mailboxes) **and a shared key/value helper for scalar
  switches** (tiny-time's pattern, moved to `tiny-core`) (recommended).
  The helper gives typed get/set, defaults in code, and one audit event
  `settings.changed` with app, key, old and new value.
- B. One key/value table for everything, JSON values. Loses the
  constraints the typed tables have (ADR 40's snapshot relies on
  columns).

### The overview page

- **A. In tiny-auth at `/settings`** (recommended): your preferences on
  top as today, then "Organisation" (admins), then a list of app
  settings pages. tiny-auth knows the apps (`suite_apps()`), their
  public URLs and the capability list (`tiny_core::access::CAPABILITIES`),
  so it can show only the pages the viewer may open.
- B. A dropdown in the shared chrome (tiny-ui) that asks every app. More
  calls per page view for something opened rarely.

## Steps

1. ~~**Shared parts**~~ Done 2026-12-21:
   - `tiny_core::settings`: `Settings::load` with typed getters
     (`flag`, `number`, `text`; defaults in code) and `save`, which
     writes only changed keys and logs one `settings.changed` audit
     event per key (app, key, old, new, by). tiny-time uses it; its
     `time.settings_changed` event is gone.
   - `tiny_ui::settings_head(tr, sections, saved, read_only)`: the
     heading, jump links from two sections on, the saved and read-only
     notices; strings `suite-settings-*`. tiny-time's page uses it.
   - `tiny_core::config::SETTINGS_PAGES` and
     `SuiteApp::settings_page()`: crm `/settings`
     (`crm.settings.manage`), orders `/seller` and time `/settings`
     (admins). A separate table rather than a `SuiteApp` field, so code
     that builds `SuiteApp` by hand keeps compiling.
2. ~~**Org settings in tiny-auth**~~ Done 2026-12-21:
   - tables `org_settings` (one row) and `org_logo` (apart, so reading
     the settings never loads the image), migration 0005. Nothing is
     written until an admin saves; until then reads come from
     `TINY_ORG_NAME` (new), `TINY_DEFAULT_LOCALE`, `TINY_TZ` /
     `TINY_INVOICE_TZ` and `TINY_DEFAULT_CURRENCY`.
   - contract in `tiny-auth-api` (`OrgSettings`, `OrgSettingsInput`,
     `check_logo`); rules and audit (`settings.changed`, app `auth`,
     keys `org.*`) in `tiny-auth/src/org.rs`.
   - `GET /api/v1/org` and `GET /api/v1/org/logo` are public (nothing
     secret; the logo is served with `nosniff` and a sandboxing CSP);
     `PUT /api/v1/org`, `PUT`/`DELETE /api/v1/org/logo` need an admin
     session.
   - "Organisation" tab under `/admin`: the four fields, a note while
     the values still come from the server's configuration, the logo
     with upload and remove.
   - **Deviations**: (a) PUT does *not* accept the stack secret. ADR 24
     keeps admin writes away from it, so a compromised app can't change
     org data; the control plane seeds the name through `TINY_ORG_NAME`
     instead. (b) No MCP tool: tiny-auth has no MCP server, and the
     settings are a plain public GET. (c) A suspicious SVG is refused,
     not cleaned (scripts, event handlers, foreign objects, entities,
     links other than `#…` or embedded images).
3. ~~**Apps read them**~~ Done 2026-12-21:
   - `tiny_core::org`: what the process knows of the org's language,
     time zone and currency. `i18n::default_locale()`, `fmt::tz()` and
     the new `org::default_currency()` read it first and fall back to
     the environment (`env_default_locale`, `env_tz`,
     `env_default_currency`); tiny-crm's deal currency and tiny-orders'
     invoice-draft currency use it.
   - `AuthClient::spawn_org_refresh()` reads `GET /api/v1/org` at start
     and every 60 s; every app's `main` starts it. A failed read keeps
     the last values; tests don't start it, so they see the environment.
     tiny-auth publishes its own at start and after each save.
   - Not covered: tiny-orders' business calendar (`TINY_INVOICE_TZ`,
     ADR 26) stays an env setting, so invoice numbers and dates can't
     shift through a settings change mid-year.
   - `docs/deployment.md` never listed these variables as required;
     README and `deploy/env.example` now say they are only the start
     values.
4. ~~**One `/settings` per app**~~ Done 2026-12-21:
   - tiny-orders: the seller page is now `/settings` (`/seller`
     redirects permanently), with the shared head and jump links to
     its four panels (company, tax, bank, sending; none in the
     read-only view). Changing it, on the page and through
     `PUT /api/v1/seller`, needs the new `orders.settings.manage`;
     everyone still reads it. The gear, the "no sending mailbox" link
     on invoices (now to `/settings#sending`) and the `go.settings`
     command point there; the strings `nav-seller`, `seller-heading`,
     `seller-saved` and `seller-admins-only` are gone (the shared head
     says "Saved." and the read-only note).
   - tiny-time: the new `time.settings.manage` replaces admin-only for
     the page, `PUT /api/v1/settings` and the gear (`Nav.settings`;
     the unused `Nav::manage_count` is gone).
   - tiny-crm's `/settings` already linked Mailboxes (done with the
     gear).
   - `SETTINGS_PAGES` names the capabilities for all three apps, so
     every listed page now has one; `None` (admins only) stays possible.
   - projects, wiki and files still have no settings, so no page and
     no gear; with their first setting they get both, with the same
     markup.
5. ~~**Finding them, showing them**~~ Done 2026-12-21:
   - The org's name and logo join `tiny_core::org` (tiny-auth sends
     the logo's address; apps make it absolute with tiny-auth's public
     URL). `tiny_ui::org_mark()` shows them in every app's bar after
     the app's name, `tiny_ui::org_sign_in()` above the sign-in form.
     The bar has little room: from 1408 px logo and name; from 1024 px
     the logo alone (the name stays readable for screen readers and as
     its title) and, without a logo, nothing; the burger layouts show
     both; phones the logo, or a short name without one.
   - tiny-auth `/settings` is the overview: the shared head with jump
     links, your preferences, "Organisation" for admins (a summary and
     a link to the tab), then "App settings": every app page you may
     change, plus, marked "view only", those every member may read.
     `SETTINGS_PAGES` gained that last flag (crm and orders yes, time
     no); apps that are down are left out.
   - The app picker ends with "Settings" (the overview).
   - Command bar: `/settings` opens the overview, `/settings <app>`
     an app's page (`settings.<app>`, "Settings: Time"). An app's
     command shows when every member may read the page or the app
     itself lists its settings page for this user (apps filter their
     lists by permission); the apps' own "go to settings" commands
     and tiny-auth's "Your settings" are left out in favour of these.
   - The gear in the bar stays the fixed place per app; projects, wiki
     and files get one with their first setting.
6. ~~**Logo on the invoice PDF**~~ Done 2026-12-21: the org logo beside
   the seller's name (ADR 42). Issuing copies it from tiny-auth into
   tiny-orders by content hash, named in the snapshot, so an issued
   invoice keeps its logo when the org changes it; tiny-auth down means
   no logo, not a held invoice. New `AuthClient::org_logo`.
7. ~~**ADR, strings, review**~~ Done 2026-12-21: [ADR 51](../adr/0051-org-settings-and-app-settings.md);
   the English and German strings match in every app; the third
   unslop and impeccable review ([ui-review.md](../ui-review.md)) led
   to shorter section names on the overview, regrouped settings
   commands, Escape for the app and language pickers, and one org mark
   on the sign-in page.

## Decisions (2026-12-21)

All four open questions were settled with the recommended option:

- **Seller details stay in tiny-orders.** ADR 40's per-invoice snapshot
  is unchanged; the seller name is only prefilled from the org's
  display name while it is empty. Legal name, address and tax IDs are
  not org settings.
- **The logo lives in tiny-auth's database**: one image, at most
  256 KB, PNG or SVG (SVG sanitised before it is stored). Served by
  tiny-auth with a cache header; the invoice PDF and the chrome fetch
  it from there. No dependency on tiny-files.
- **Admins only** edit org settings, like the rest of `/admin`. No
  `auth.org.manage` capability; it can come later if a customer asks.
- **Up to 60 s** between saving and every app using a change is fine:
  apps read `GET /api/v1/org` through the 60 s cache (option A). Org
  settings do not travel with the session (option B is not built).
