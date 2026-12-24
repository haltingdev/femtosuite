# 46. Record lists as cards on phones

- Status: accepted
- Date: 2026-12-20
- Extends: [ADR 29](0029-shared-ui-accessibility-and-panels.md), [ADR 44](0044-nav-groups-and-row-controls.md)
- Note: From the UI backlog.

## Context

On a phone every table scrolled sideways. The backlog asked twice for a
phone layout: "entries should be cards or similar on mobile". The suite
has two kinds of tables:
- record lists (contacts, deals, tasks, invoices, wiki pages, files,
  time entries, users), where a row is one thing with a name;
- grids of figures (the week grid, statements, reports, working time,
  invoice lines and totals), where the columns are the point.

## Decision

- Record lists opt in with `table.suite-cards`. Below 769 px each row
  becomes a card: the first visible cell is its title, the other cells
  read "label  value", the actions sit at the bottom right. Cells
  hidden on mobile stay hidden; empty cells drop out.
- The labels are the column headers: `nav.js` copies each `th` into its
  cells' `data-label` (also for rows HTMX swaps in) and marks the table
  `is-carded`. The CSS only applies to marked tables, so without JS the
  table scrolls sideways as before, and headers stay in one place in
  the templates.
- Grids of figures don't opt in; they keep scrolling.
- All styles live in tiny-ui's `suite.css`; apps only add the class.

## Consequences

- A new list table gets the phone layout by adding one class.
- A template can set `data-label` on a cell itself when the header text
  doesn't suit the card; `nav.js` keeps it.
