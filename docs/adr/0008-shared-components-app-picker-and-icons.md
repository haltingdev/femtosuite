# 8. Shared components served by `tiny-ui` (app picker, icons)

- Status: accepted
- Date: 2026-12-18

## Context

Cross-app UI elements (switching between suite apps, action icons)
must be identical in every app — the same "by construction" argument
as the stylesheet (ADR 3).

## Decision

`tiny-ui` serves shared **components**, not just CSS:

- **App picker**: a button in the navbar's right corner opens a menu
  of suite apps. The menu is rendered by `tiny_ui::app_picker` from
  the registry in `tiny_core::config::SUITE_APPS` (id, name, default
  URL; each overridable via `TINY_<APP>_URL`). Apps mount
  `/web/app-picker` + `/web/app-picker/close` and add the button
  markup to their base template; the requesting app marks itself via
  `?current=<id>`. Open/close uses HTMX with a full-screen backdrop —
  the same pattern as the edit modals (ADR 7).
- **Icons**: action buttons use an SVG sprite served at
  `/static/icons.svg` (Feather Icons, MIT, vendored). Templates write
  `<svg class="suite-icon"><use href="/static/icons.svg#i-edit"/></svg>`;
  glyphs inherit text color via `currentColor`; icon-only buttons
  carry `title` + `aria-label`.

## Consequences

- New suite apps join the picker with one registry line; new icons
  with one `<symbol>`.
- No icon font, no CDN, no JS: the sprite is a static file each app
  serves itself (same-origin `<use>` works everywhere).
- The picker requires HTMX (no no-JS fallback) — accepted: it is an
  enhancement, not a workflow; all app functionality degrades
  gracefully without it.
