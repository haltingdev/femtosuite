# 20. App icons: one Feather glyph per app, registered in SUITE_APPS

- Status: accepted
- Date: 2026-12-18
- Extended by: [ADR 105](0105-installable-per-app.md) (the glyphs as icons on phones)

## Context

The suite's apps were visually indistinguishable except by name —
in the app picker and the navbar brand. Each app should have a
recognizable icon, chosen once and used consistently everywhere.

## Decision

One icon per app, from **Feather Icons** (MIT) — the same set the
shared sprite already uses — registered in
`tiny_core::config::SUITE_APPS` as a fourth tuple element and exposed
as `SuiteApp::icon`:

| App | Icon | Rationale | Alternatives considered |
|-----|------|-----------|------------------------|
| tiny-crm | `i-users` (users) | contacts/people are the heart of a CRM | briefcase, user |
| tiny-projects | `i-trello` (trello) | kanban board — projects & tasks | layers, check-square, folder |
| tiny-orders | `i-shopping-cart` | orders are purchases | package, shopping-bag |
| tiny-auth | `i-lock` | authentication | shield, key |

- Glyphs live in the shared sprite (`tiny-ui/styles/icons.svg`,
  served at `/static/icons.svg`); stroke styling comes from the
  existing `.suite-icon` CSS class.
- **Rendered in two places**: the app picker menu (per entry, next to
  the name) and each app's navbar brand (next to "tiny &lt;app&gt;").
- **Locked in mechanically**: `tiny-ui/tests/app_icons.rs` fails the
  build if a registered icon is missing from the sprite or if two
  apps share an icon; this ADR records the choice and the
  alternatives, so changing an icon is a deliberate decision (update
  the registry line + this table), not an accidental drift.

## Consequences

- New suite apps must pick an icon when joining the registry (one
  line in `SUITE_APPS` + one symbol in the sprite); the lock-in test
  enforces both.
- Swapping an icon later means editing one registry line, one sprite
  symbol, and this ADR's table, then running `scripts/app-icons.sh`
  (ADR 105).
