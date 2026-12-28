# 12. Mobile nav: burger menu with no-JS fallback

- Status: accepted
- Date: 2026-12-18
- Amends: [ADR 9](0009-mobile-friendly-conventions.md)

## Context

ADR 9 originally kept the navbar menu always expanded on mobile
(`navbar-menu is-active`, no burger) to avoid JavaScript. In practice
the expanded menu stacks all links vertically and eats significant
vertical space on every phone screen — the opposite of mobile-friendly.

## Decision

A proper **burger menu**, as **progressive enhancement**:

- Base templates carry Bulma's `navbar-burger` (4 spans — Bulma 1.0's
  animation expects four) and `navbar-menu` **without** `is-active`, so
  on mobile the menu is collapsed by default (Bulma's own CSS:
  hidden below 1024px unless `.is-active`; burger hidden on desktop).
- The toggle is a tiny shared script served by `tiny-ui` at
  `/static/nav.js` (ADR 8 pattern: shared components served by
  tiny-ui, no per-app copies). It toggles `is-active` on burger +
  menu and maintains `aria-expanded`.
- **No-JS fallback**: a `<noscript><style>` block in the base template
  forces the menu visible on mobile when JavaScript is disabled —
  navigation never depends on the script.

## Consequences

- Phones get a compact navbar (brand + burger); the menu opens on tap.
- Desktop is unchanged (Bulma shows the menu, hides the burger).
- No-JS users keep the old always-visible menu via the noscript
  fallback; the burger is inert for them but nothing is unreachable.
- The script is shared by construction (one file in tiny-ui), like the
  stylesheet, icon sprite, and app picker.

## History

- 2026-12-28: the app picker and the language switch are open sections in
  the phone menu. Both used to be a small button that opened a floating
  menu inside the menu, which took an extra tap and covered the entries
  around it. `nav.js` now loads their entries when the menu opens, the apps
  above the languages, and `suite.css` lays them out in two columns. On
  desktop they stay buttons in the bar. If the entries can't be loaded, the
  button is shown as before.
