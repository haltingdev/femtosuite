# 51. Org settings in tiny-auth, one settings page per app

- Status: accepted
- Date: 2026-12-21
- Plan: [settings.md](../plans/settings.md)
- Amends: [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md), [ADR 40](0040-seller-settings-and-billing-details.md)
- Extends: [ADR 30](0030-internationalization.md), [ADR 37](0037-groups-capabilities-guests.md), [ADR 42](0042-invoice-pdf-zugferd.md), [ADR 48](0048-slash-commands-in-the-search-bar.md)

## Context

Each app that needed settings built its own page, storage and menu
entry ("Settings", "Seller", "Mailboxes"), and nothing listed them.
What belongs to the whole organisation (its language, time zone,
currency) was set in environment variables, so only the operator could
change it, and the org had no name or logo anywhere. Settled with the
user on 2026-12-21:
- seller details stay in tiny-orders;
- the logo lives in tiny-auth's database;
- only admins edit org settings;
- up to 60 s before every app sees a change is fine.

## Decision

- **Org settings live in tiny-auth**: display name, logo, default
  language, time zone, default currency. Admins edit them on the
  "Organisation" tab under `/admin`. With one instance per org, tiny-auth's
  database is the org's, so this needs no new service. Nothing is
  stored until an admin saves. Until then the values come from
  `TINY_ORG_NAME`, `TINY_DEFAULT_LOCALE`, `TINY_TZ` / `TINY_INVOICE_TZ`
  and `TINY_DEFAULT_CURRENCY`, which are now start values only.
- **Reading is public, writing needs an admin session.**
  `GET /api/v1/org` and `GET /api/v1/org/logo` hold nothing secret.
  `PUT` does not accept the stack secret (ADR 24): a compromised app
  can't change org data, and the control plane seeds the name through
  `TINY_ORG_NAME`. The logo is a PNG or SVG of at most 256 KB. An SVG
  with scripts, event handlers, foreign objects, entities or outside
  links is refused, not cleaned. It is served with `nosniff` and a
  sandboxing CSP.
- **Apps read the org settings every 60 s** (`AuthClient::spawn_org_refresh`)
  into `tiny_core::org`, which `i18n::default_locale()`, `fmt::tz()`
  and `org::default_currency()` consult before the environment. A failed
  read keeps the last values.
- **Each app with settings has one `/settings` page** in the same
  layout: the shared head (`tiny_ui::settings_head`: heading, jump
  links, saved and read-only notices) and sections as panels. The gear
  in the bar leads to it. Changing it needs `<app>.settings.manage`
  (ADR 37; admins have every capability). tiny-orders' `/seller` became
  `/settings` and redirects; its changes now need
  `orders.settings.manage` instead of admin (amends ADR 40).
  `tiny_core::config::SETTINGS_PAGES` lists each page with its
  capability and whether every member may read it.
- **Storage depends on the data.** Rows with structure keep their own
  typed tables (seller details, categories, mailboxes), which ADR 40's
  snapshot relies on. Scalar switches use `tiny_core::settings`: typed
  getters with defaults in code, and one `settings.changed` audit event
  per changed key (app, key, old, new, by).
- **One place to find them**: tiny-auth's `/settings` lists your own
  preferences, the organisation (admins) and every app settings page
  you may change, or may only read ("view only"). It leaves out apps
  that are down. The app picker ends with "Settings". In the command
  bar (ADR 48), `/settings` opens the overview and `/settings <app>`
  an app's page.
- **The org shows itself**: name and logo after the app's name in
  every bar (`tiny_ui::org_mark`), and above the sign-in form. Where the
  bar is narrow, the logo stands alone and the name stays readable to
  screen readers. The invoice PDF (ADR 42) carries the logo. Issuing
  copies the logo into tiny-orders, so an issued invoice keeps it.
- **What stays an environment variable**: wiring (addresses, URLs,
  paths, cookies), secrets, the bootstrap admin, limits set by the
  operator or price plan (file size, quota, session and token
  lifetimes, poll interval) and development switches. tiny-orders'
  business calendar (`TINY_INVOICE_TZ`, ADR 26) also stays, so invoice
  numbers and dates can't shift through a settings change mid-year.

## Considered

- **A new `tiny-admin` app** for org settings: one more container,
  database and backup per org, for five fields.
- **Each app keeping its own copy**: that is the state this decision
  ends.
- **Org settings travelling with the session**, like the user's
  language: background work (mail polling, issuing) has no session.
  It can still be added on top if the 60 s delay ever matters.
- **One key/value table for all app settings**, with JSON values: it
  loses the constraints of the typed tables, and ADR 40's snapshot
  relies on their columns.
- **A settings dropdown in the shared chrome** that asks every app:
  more calls per page view, for something opened rarely.

## Consequences

- A new setting is a key with a default in code plus a field on the
  app's `/settings` page. A new settings page needs a
  `SETTINGS_PAGES` entry, a capability in `CAPABILITIES` and a gear,
  and it then shows in the overview and the command bar.
- projects, wiki and files have no settings yet. They get the page and
  the gear with their first setting.
- An org change reaches every app within a minute. Until then an app
  can still show the old language default, time zone or logo.
- One org per instance is assumed throughout. Hosting several orders
  in one tiny-auth would need these tables keyed by org.
- There is no `auth.org.manage` capability and no MCP tool for org
  settings. Either can be added if someone asks.
