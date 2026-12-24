# 44. Nav groups, row controls and shared chrome keys

- Status: accepted
- Date: 2026-12-20
- Extends: [ADR 29](0029-shared-ui-accessibility-and-panels.md), [ADR 30](0030-internationalization.md)
- Note: From the UI backlog.

## Context

The second UI review ([ui-review.md](../ui-review.md)) left tiny-time
with eight navbar entries, which fill the bar at 1024 px. The backlog
also listed accessibility gaps in the app templates and duplicated
chrome keys in the apps' `.ftl` files:
- labels found their fields only through `nav.js`'s fallback;
- every row's icon buttons said only "Edit" and "Delete";
- each task row had a status tag and three status buttons.

## Decision

- **Nav groups.** When an app's bar gets too long, related entries go
  into a `<details class="navbar-item has-dropdown suite-nav-group">`
  with a `summary.navbar-link` and a Bulma `navbar-dropdown` (markup and
  styles in tiny-ui). It opens on click, Enter or Space, not on hover,
  and works without JS. `nav.js` keeps one group open at a time, closes
  it on a click elsewhere or Escape, and opens all groups in the phone
  menu. A group that holds the current page is marked like a current
  entry.
- **tiny-time** keeps the personal entries in the bar (My week,
  Entries, My month, Working time). Reports, Approvals, Team and
  Settings go into a "Manage" group ("Verwaltung") when a person sees
  two or more of them; members see only Reports, which stays in the
  bar. So the bar has at most five items.
- **Labels.** Every form label carries `for` and its control an `id`,
  in the template. The id is the record type plus the field name
  (`deal-contact-id`). `nav.js` no longer patches labels without
  `for`. Tests keep it that way, built on
  `tiny_ui::a11y::labels_without_for`: `form_labels_name_their_control`
  in tiny-crm and tiny-projects, and a tiny-ui test that scans every
  app's templates (`every_app_template_labels_its_control`), so apps
  added later are covered too.
- **Icon buttons name their record.** Row buttons use
  `button-edit-named` / `button-delete-named` ("Edit Acme",
  "Acme bearbeiten") for `aria-label` and `title`. On a record's own
  page, where the heading names it, plain "Edit" is enough.
- **One status control per task row.** A small select, labelled
  "Status of {title}". With JS it saves on change (`hx-trigger="change"`,
  the server answers 204). Without JS a Save button shows (`<noscript>`)
  and the form posts and redirects as before.
- **Shared chrome keys** live in `suite.ftl`: `button-close`,
  `link-back`, `table-actions`, `table-name`, `table-title`,
  `table-status`, `table-created`, `table-due`. An app's own key with
  the same name still wins (bundles add the app's resource with
  override), so an app can move over later. Every app uses them,
  tiny-orders and tiny-files included.

## Considered

- **Reports left in the bar, with only Approvals, Team and Settings
  in the group**: the bar still overflowed at 1024 px in German.

## Consequences

- New apps get the chrome keys and the nav group without new CSS.
- Between 1024 and 1215 px the shared search field is 11rem wide
  instead of 16rem, so tiny-time's bar fits in German.
- A row's status no longer shows as a coloured tag; the select shows
  the word, and the list's filter tabs still group tasks by status.

## History

- 2026-12-20: accepted. Labels carried `for` in tiny-crm and
  tiny-projects; `nav.js` kept its label fallback, and tiny-orders and
  tiny-files kept their own chrome keys, because their templates were
  in progress elsewhere.
- 2026-12-20: tiny-orders' labels got `for`/`id`, so `nav.js` dropped
  the fallback, and a tiny-ui test now scans every app's templates.
  tiny-orders and tiny-files moved to the shared chrome keys.
