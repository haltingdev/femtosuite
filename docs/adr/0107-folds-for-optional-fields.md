# 107. Optional fields of a form are folded

- Status: accepted
- Date: 2026-12-28
- Extends: [ADR 7](0007-crud-ux-inline-cells-modals-pages.md), [ADR 29](0029-shared-ui-accessibility-and-panels.md), [ADR 33](0033-wizard-for-long-forms.md)

## Context

Most forms fit on one screen. A few had grown past it, because fields
that are rarely needed stood between the ones that always are: the
event form (time zone, reminder, guests, links, visibility), editing a
contact or company (nine billing fields), the booking page, the texts on
quotes, and the forms that add to a list on the team and rates pages.

## Decision

A shared **fold** in tiny-ui: `<details class="suite-fold">` with a
summary and, for fields of a larger form, a `[data-fold-note]`.

- **Only optional fields are folded.** What a record needs, and what
  most people fill in, stays in view. Forms that fit on a screen get no
  fold.
- **A closed fold says what is set inside.** `nav.js` writes the values
  into the note ("Private · UTC"); choices and bare numbers come with
  their label. So a fold stays closed when editing, too.
- **It opens when something in it needs attention:** the template sets
  `open` after a server error, and `nav.js` opens it when the browser
  rejects a field inside, which it could not show otherwise.
- **Adding to a list on the same page** (pay model, absence, overtime,
  rate, rounding for a customer) is a fold under the list,
  `.suite-fold.is-add`, without a note. The first rate has no fold, as
  there is nothing else to do yet.
- A receipt's fold in tiny-books also opens when it has values, because
  they are compared with the original beside it.

Without JavaScript folds open and close as usual; only the note is
missing.

## Considered

- **A wizard** (ADR 33): right when every step has to be passed once, as
  for a mailbox. For an event it would add clicks to the common case.
- **Always opening a fold that has values**: makes editing as long as
  before, exactly for the records that are kept best.
- **Tabs**: hide which part an error is in and need JavaScript.

## Consequences

- A new optional field goes into the form's fold, not at its end.
- Notes are built from labels and values in the page, so they need no
  strings of their own.
