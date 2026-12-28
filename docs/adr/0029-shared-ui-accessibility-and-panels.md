# 29. Shared UI baseline: visible errors, keyboard access, contrast, panels, a calmer look

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 3](0003-shared-design-language-in-tiny-ui.md), [ADR 7](0007-crud-ux-inline-cells-modals-pages.md), [ADR 9](0009-mobile-friendly-conventions.md)
- Amended by: [ADR 31](0031-visual-style-daylight.md) (its restrained look replaced; the accessibility baseline stays)

## Context

The UI review (`docs/ui-review.md`) found problems that every app shared
because they come from `tiny-ui` and Bulma's defaults:

- Failed HTMX requests (400/404/500) showed nothing: HTMX doesn't swap
  error responses, so a failed save just did nothing.
- Inline-edit cells and modals only worked with a mouse; modals had no
  dialog semantics, didn't take focus and ignored Escape.
- Contrast was too low: light buttons were 1.03:1 against the page,
  input borders 1.4:1, placeholders 30 % opaque, grey text 4.4:1.
- No skip link, no visible focus ring.
- Detail pages were one long column of headings and tables; areas
  didn't stand apart, and the overall look was stock Bulma
  (zebra tables, centred stat tiles, heavy colour tags).

## Decision

- **One place for shared behaviour**: `tiny-ui/assets/nav.js`, loaded
  by every app, progressive enhancement only:
  - an error toast (`role="alert"`) for `htmx:responseError` and
    `htmx:sendError`, showing the server's `{"error": …}` message
    (404s get a plain sentence instead of database wording);
  - modals get `role="dialog"`, `aria-modal`, a name from their title;
    focus moves in, Tab stays in, Escape closes, focus returns to the
    opener;
  - the current section in the navbar gets `aria-current="page"`.
  - a form that htmx sends is locked until the answer is there, and after
    saving until the next page is (added 2026-12-28, when a phone saved a
    ticket twice).
- **Base templates** (all four apps): a skip link to `<main id="main">`
  and the toast container.
- **`suite.css` is the suite's theme**, rewritten as tokens + components:
  - contrast: text ≥ 4.5:1, input borders ≥ 3:1, placeholders 4.8:1,
    status pills ≥ 5.5:1, a 3 px focus ring on `:focus-visible`;
  - restrained look: system font stack, neutral slate greys, one brand
    blue, hairline borders, 8/12 px radii, almost no shadow; tables
    without stripes, with small uppercase column labels; soft status
    pills; secondary buttons white with a border; stat tiles with the
    label above a left-aligned value; navbar with a hairline and an
    underlined current section;
  - **panels** (`.suite-panel`, `-head`, `-title`, `-source`, `-body`,
    `-foot`): detail pages and dashboards are a stack of panels — the
    record header first, then one panel per area with its title in a
    tinted header band.
    List pages use the same panel; its head holds the count, filters
    and the "Add …" button (`.suite-panel-actions`, `.suite-filter`,
    `.suite-empty`; see the ADR 7 amendment of 2026-12-19).
- Templates should still carry their own `for`/`id` and specific button
  names; the JS covers what they don't yet (backlog).

Inline-edit cells were first made keyboard-operable here, then removed
altogether (ADR 7 amendment, 2026-12-18): they existed on too few
columns to be predictable.

## Consequences

- All apps get the fixes from one crate; new pages get them for free
  if they use the base template, Bulma's `.field`/`.label` markup and
  the panel classes.
- The look is a neutral, modern baseline, not a brand. A distinct
  visual direction will be decided separately and should build on the
  tokens at the top of `suite.css`.
- Behaviour that relies on JS (modal focus, toast)
  degrades to the old behaviour without JS; the full-page edit
  fallbacks (ADR 7) keep everything usable.
