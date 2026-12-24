# 33. Wizard for long forms

- Status: accepted
- Date: 2026-12-19
- Extends: [ADR 2](0002-server-rendered-ui-no-js-build-step.md), [ADR 7](0007-crud-ux-inline-cells-modals-pages.md), [ADR 29](0029-shared-ui-accessibility-and-panels.md)

## Context

"Add mailbox" is one form with 27 fields in five groups (mailbox, OAuth
app, IMAP, SMTP, access). In a modal it scrolled past the fold, the
OAuth fields were shown even for password logins, and a server-side
error appeared at the top while the field it was about sat far below.
Other add/edit forms are small (task: 11 fields, the rest ≤ 7) and stay
as they are.

## Decision

A shared, progressive-enhancement **wizard** in tiny-ui (`nav.js`,
`suite.css`), driven by markup only:

- `<form data-wizard data-wizard-label="…">` with `[data-wizard-step]`
  sections, each with an `id` and a `data-wizard-title`.
- Buttons `[data-wizard-back]`, `[data-wizard-next]` (`type="button"`)
  and `[data-wizard-submit]`, rendered by the template so labels are
  translated (`wizard-back`, `wizard-next` in `suite.ftl`).
- **Without JS** nothing changes: every step shows, Back/Next are hidden
  by CSS, the form submits as one page (ADR 2).
- **With JS** one step shows at a time under a numbered step list
  (`aria-current="step"`). "Next" validates only the current step's
  fields (browser constraint validation); Enter in a text field moves on
  instead of submitting. Submit appears on the last step. If the browser
  blocks a submit, the wizard opens the step of the first invalid field.
- `data-wizard-if="field=value"` / `"field!=value"` shows a step (or a
  hint inside a step) only when another field matches, re-evaluated on
  `change`. The mailbox OAuth step uses `auth_kind!=password`.
- `data-wizard-free`: every step reachable from the list and submit
  always visible. Used when **editing** (you usually fix one thing) and
  after a **server error**.
- `data-wizard-start="<step id>"`: the step to open. After a server
  validation error the handler maps the error code to its step, so the
  form reopens where the problem is, keeping what was typed.

The data is still one form and one POST; no step is stored server-side
(secrets never round-trip through hidden fields).

## Consequences

- A new long form needs only the attributes above plus a code → step
  mapping for its server errors.
- Hidden (conditional) steps still submit their fields; the server
  ignores what does not apply, as before.
- Step titles live on the steps; the step list is built client-side and
  is not part of the no-JS page.
