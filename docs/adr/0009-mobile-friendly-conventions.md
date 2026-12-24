# 9. Mobile-friendly conventions

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 12](0012-mobile-nav-burger-menu.md) (convention 5: a burger menu with a no-JS fallback), [ADR 29](0029-shared-ui-accessibility-and-panels.md)

## Context

Suite apps must be usable on a phone from day one — mobile-friendly sites
are a requirement, and a later smartphone app is planned.

## Decision

Conventions documented in `tiny-ui` docs and the README; every app
follows them:

1. **Viewport meta** in the base template.
2. **Tables**: wrapped in `.table-container` (horizontal scroll
   fallback); secondary columns hidden on phones via
   `is-hidden-mobile` on **both** `<th>` and `<td>`.
3. **Stat grids**: `columns is-multiline` + `column is-half-mobile`.
4. **Forms**: `field is-grouped is-grouped-multiline` so controls wrap.
5. **Navbar**: a burger menu, collapsed by default on mobile, with a
   `<noscript>` fallback that keeps the menu visible without JS
   (ADR 12).
6. **Touch targets**: `button is-small` for row actions, full-size
   `button is-link` for primary actions.

## Consequences

- New apps inherit mobility by following the checklist (README
  "Adding the next app").
- Hiding columns (not shrinking them) keeps tables readable on small
  screens; the hidden data remains available on detail pages.

## History

- 2026-12-18: accepted. Convention 5 was first `navbar-menu is-active`:
  the menu always visible, no burger, no JS needed. ADR 12 replaced it
  the same day, because the expanded menu took too much space on
  phones.
