# 48. Slash commands in the search bar

- Status: accepted
- Date: 2026-12-20
- Plan: [command-bar.md](../plans/command-bar.md)
- Extends: [ADR 35](0035-suite-search.md)

## Context

Reaching "new task in Website relaunch" or "approvals" meant knowing
which app and menu has it. The search bar (ADR 35) is already in
every app and has a keyboard shortcut, so it should also run actions.
Settled on 2026-12-20:
- commands start with a slash;
- commands never save on their own;
- recent commands are kept per browser;
- commands and search share one dropdown.

## Decision

- **A line starting with `/` is a command.** Pressing `/` outside a
  text field opens the bar with the slash typed and lists every
  command; Ctrl/⌘+K opens it empty for searching. Without the slash,
  the bar searches as before.
- **Matching is by words.** Each typed word must start the command's
  word at the same place, in the label or any keyword of **any**
  language (`/neue aufg`, `/new task`, `/auftrage` all work, whatever
  the page language). After a complete command, the rest of the line
  becomes the title, and only for commands that take one. There is no
  further grammar: no dates, and no "for"/"in".
- **Records are picked in a second step.** A command that needs a
  record (a task's project) becomes a chip ("New task ›"). The field
  then searches that app for that kind of record, and every hit links
  to the filled-in form. Optional records (a ticket's contact) are
  offered with Tab; Enter opens the form right away. Backspace in the
  empty field, or Escape, removes the chip.
- **Commands only open pages.** Create commands open the app's
  existing create form with `?title=` and the record's `?<param>=`
  filled in. Saving stays a click in the form.
- **Each app lists its own commands** at `GET /api/v1/commands?lang=`
  (`tiny_core::commands`), only those the caller may run: no "new
  project" for guests, approvals only for approvers, the users page
  only for admins. Labels are `command-<id>` (with optional
  `command-<id>-keywords`) in the app's `.ftl` files; "Go to …"
  commands reuse the nav labels. `tiny_ui::command_list` builds the
  list.
- **tiny-ui collects them** like the search does: in parallel, with the
  user's own token, leaving out apps that are down. It caches the lists
  per user and language for a minute, and adds its own "Open <app>"
  and language commands.
- **Recent commands** (the last 5 ids, not the typed text) live in the
  browser's `localStorage` and come first after a bare `/`. Ones that
  no longer exist or aren't allowed simply don't show.

## Considered

- **Free-text parsing** instead of slash commands: commands and search
  could clash.
- **Running a command at once when nothing is missing** (a backlog
  wish): a mistyped command should not create records.

## Consequences

- A new create form or page becomes reachable from every app by adding
  a `CommandSpec` and two `.ftl` lines per language.
- Create forms that take a title read `?title=`; CRM and projects
  gained it, and the wiki had it already.
- `localStorage` belongs to one origin, so when apps run on separate
  hosts each app remembers its own recent commands.
- The pick step filters the app's search by kind after the fact (it
  asks for 50 hits), so a very common word can crowd out the wanted
  record; the search API has no `kind` parameter yet.
- Commands need JavaScript. Without it the bar is the plain search
  form.
