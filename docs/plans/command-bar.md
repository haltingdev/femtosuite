---
title: Command bar (slash commands in the search bar)
status: done
created: 2026-12-20
started: 2026-12-20
done: 2026-12-20
adrs: [35, 48]
notes: Decisions settled on 2026-12-20; built as ADR 48, which has the final shapes (`/api/v1/commands`, one optional `arg` per command).
---

# Plan: command bar

## Goal

The search bar (ADR 35) also starts actions across the suite, so you
can reach "new task in Website relaunch" or "go to invoices" from
anywhere without knowing which app or menu has it:

- "new contact", "new ticket for Jane", "new task in Website
  relaunch", "new wiki page", "log time";
- "go to orders", "go to approvals";
- "switch language", "settings".

## Where we are

- One bar in every app (`/`, Ctrl/⌘+K), an ARIA combobox whose
  dropdown tiny-ui fills from every app's `/api/v1/search`.
- Create forms already take some preselection by query string:
  - crm `contact_id` and `company_id`;
  - projects `project_id`;
  - wiki `parent`, `title` and `template`;
  - time `date`.
  - None of them takes a title yet, except the wiki.
- Navigation entries live in each app's `Nav`. The app picker lists
  the apps (with health checks).

## Proposal

### What you type and see

- **Commands start with `/`.** It's the same convention as Slack,
  Notion and the wiki editor's slash menu, and it can't clash with
  search: `/new task Draft homepage copy` is a command, while
  `new task` without the slash searches as before.
- **`/` focuses the bar with the slash already typed**, so pressing
  `/` anywhere outside a text field starts a command at once, and the
  dropdown lists every command. Ctrl/⌘+K focuses the empty bar for
  searching.
- **One dropdown.** It's the same combobox as the search hits: with a
  leading `/` it lists the matching commands, and without one, the
  search hits.
- **Commands match on words, not sentences.** Each command has a name
  and keywords in both languages (`/new task`, `/neue Aufgabe`,
  `/task`). Each word matches the start of a word in the name or the
  keywords.
- **The rest becomes the title.** `/new task Draft homepage copy`
  offers *New task "Draft homepage copy"*, which opens the form with
  the title filled in. There is no grammar beyond that: no dates, and
  no "for"/"in".
- **Missing records are picked in a second step.** A command that
  needs a record (a task needs a project) continues in place:
  1. Enter puts a chip "New task ›" in the field.
  2. The dropdown searches only projects (the existing search,
     filtered to one `kind`).
  3. Enter on *Website relaunch* opens the form with the project
     selected and the title from step one.

  Backspace in the empty field removes the chip.
- **Optional records are skipped.** For `/new ticket`, Enter opens the
  form at once, and the contact is picked there as today. Tab instead
  goes to the picking step.

### What an action does

- **It never writes on its own.** Every create action opens the app's
  existing create form (modal or page), filled in. Saving stays an
  explicit click, and validation stays where it is. "Run directly when
  nothing is missing" from the backlog is left out of v1: a mistyped
  command should not create records.
- **Go to** actions are links: an app's nav entries, its settings, the
  other apps.
- **Switch language** shows the two languages as a step, and choosing
  one posts the existing language picker form.

### Where actions come from

- Each app answers `GET /api/v1/commands` with the actions **the caller
  may run** (so "Approvals" only for admins, "new ticket" only with
  access to a mailbox), already in the caller's language:

  ```
  { app, actions: [{ id: "task.new", label, keywords: [..],
    path: "/tasks/new", title_param: "title",
    args: [{ name: "project_id", kind: "project", required: true }] }] }
  ```

- tiny-ui's aggregator asks every available app in parallel, the same
  way it runs a search: the user's own token, a 1.5 s timeout, apps
  that are down left out. It caches the list per user for a minute, so
  typing doesn't ask again on every key.
- `tiny_core::commands` holds the shared types and the matcher.
  `tiny_ui` holds the dropdown group and the chip step. Each app only
  lists its actions.

### Recent actions

- After `/` with nothing else typed, your last 5 commands come first
  (just the action and its arguments, not whatever you typed).
- They are stored in the browser's `localStorage` and nowhere on the
  server, and they're dropped if the action no longer exists or isn't
  allowed.
- There are no "suggested" actions in v1.

### Keyboard and screen readers

- The combobox stays as it is: arrows move, Enter opens, Escape
  closes. When an argument step starts, the chip is announced
  ("New task: choose a project").
- On phones it works the same inside the burger menu.
- Without JS there are no actions: the bar stays the plain search form.

## Steps

1. `tiny_core::commands` (types and matcher, tests in both languages);
   `title` prefill in the crm and projects create forms, and in
   orders where it fits.
2. `/api/v1/commands` in crm, projects, orders, time, wiki, files and
   auth (settings, language, admin), filtered by permissions.
3. Aggregator, the "Actions" group in the dropdown, the chip step and
   recent actions in tiny-ui.
4. Tests (permission filtering, matcher, one app down), a browser
   check in both languages, the ADR, README and backlog.

## Decided (2026-12-20)

1. Slash commands (`/new task …`), not free-text parsing, so commands
   and search never clash. The rest of the line becomes the title, and
   required records are picked in a second step.
2. Commands never write on their own: they open the form, filled in.
3. Recent commands are kept per browser, in `localStorage`.
4. One dropdown: commands with a leading `/`, search hits without.
