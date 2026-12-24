# 3. Shared design language in `tiny-ui` (vendored Bulma)

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 28](0028-shared-web-helpers-and-module-layout.md), [ADR 29](0029-shared-ui-accessibility-and-panels.md) (theme, contrast, panels), [ADR 31](0031-visual-style-daylight.md) (visual style and brand colour replaced)

## Context

All suite apps must look and feel identical *by construction* — no
per-app CSS that can drift apart. A component-rich, pure-CSS
framework avoids a JS dependency.

## Decision

**Bulma 1.0.4** (MIT) vendored in `tiny-ui` (`styles/bulma.min.css`
+ license), plus a thin suite theme layer (`styles/suite.css`): brand
color via Bulma HSL channel overrides (the style and brand colour
are ADR 31's now), a semantic state→color palette
for tags (open/todo/lead = blue, pending/doing = amber, done/won =
green, closed/lost = gray, high = red), and small layout glues
(inline-edit affordance, actions cell, app picker, icons). Every app
serves the byte-identical stylesheet from
`tiny_ui::stylesheet` at `/static/suite.css`.

## Considered

- **Building every component ourselves**: slow.
- **Bulma from a CDN**: vendoring keeps apps self-contained and
  version-pinned.

## Consequences

- One place to change the look of the whole suite.
- New semantic states join the palette in `suite.css` only.
- Bulma is pure CSS: no JS required for our usage; modals/dropdowns are
  driven by HTMX, not Bulma JS.
