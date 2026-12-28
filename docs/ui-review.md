# UI review: areas to improve, general feel, accessibility

Reviewed 2026-12-18 by running all four apps in dev mode with demo
data, on desktop (1211 px) and phone width (375 px), plus scripted
checks of the HTML of every main page and keyboard tests in the
browser. Not covered: a real screen reader, 200 % zoom, dark mode
(`data-theme="light"` is forced). This first review was a manual pass;
the unslop and impeccable review of 2026-12-19 is at the end.

## Status after the shared UI pass (ADR 29)

Fixed for all apps in `tiny-ui`: error toast (B2), modals as keyboard
dialogs, labels tied to fields,
visible focus ring, skip link, contrast (text, input borders,
placeholders, buttons, status pills), page background, panels that set
page areas apart, and a calmer, more current look (hairlines, no zebra
stripes, soft pills, left-aligned stat tiles, current section in the
navbar). Still open: the per-app template items and the phone layout
(see `BACKLOG.md`). The distinct visual direction is ADR 31 ("Daylight").

## General feel

The suite is tidy and consistent: one design language across four
apps, readable tables, clear status tags, and graceful "from
tiny-projects" sections. That consistency is the main strength.

It also reads as **stock Bulma admin**: white cards on light grey,
centered stat tiles (big number, lowercase label underneath), blue
primary buttons, rounded corners and soft shadows everywhere. Nothing
says "this is *our* tool". The dashboards count things ("3 contacts",
"2 companies") instead of answering a question someone opens the app
with. This is the generic look unslop and impeccable warn about.

What would give it character without a redesign:

1. **Dashboards that answer questions.** CRM: open pipeline by stage
   with values, tickets waiting longest. Orders: outstanding invoices
   by due date, overdue first. Projects: what's due this week per
   project. Fewer tiles, more lists that lead somewhere.
2. **A typographic voice.** Left-aligned numbers with tabular figures,
   label above value, one clear type scale. Today stat tiles center
   everything and money wraps ("$17300 / .00").
3. **Less chrome.** Drop the shadow on every box, use hairline borders,
   one card style. Let tables sit on the page.
4. **Per-app accent.** All four apps share the same blue logo and
   button colour. A small accent per app (icon and active nav item)
   would help people know where they are when switching.
5. **Words instead of raw values.** Statuses show database values
   (`doing`, `todo`, `lead`). Show labels ("In progress", "To do",
   "Lead"); this lines up with i18n anyway.

## Bugs found

| # | Where | What | State |
|---|-------|------|-------|
| B1 | CRM, deal edit modal | The value field was prefilled as `$4800.00`, which the parser rejects, so saving an unchanged deal failed with a 400 and **nothing happened on screen**. Present before today's changes too (the old float parser also rejected `$`). | **Fixed**: prefilled as `4800.00`; a bad amount now re-renders the form with the error. Test: `crates/tiny-crm/tests/deal_edit.rs`. |
| B2 | All apps, any HTMX request | Errors from handlers (400/404/500) aren't shown: HTMX doesn't swap error responses, so a failed save, delete or inline edit just does nothing. | **Fixed** (ADR 29): an error toast with the server's message. |

## Areas to improve (by priority)

**High**

- **Silent errors** (B2 above).
- **Quick-add forms are placeholder-only** — *resolved: the quick-add
  bars were replaced by an "Add …" button above each table that opens
  the labelled edit form (ADR 7 amendment).* (CRM contacts, deals,
  tickets, companies; projects tasks): no visible labels, the
  placeholder ("Deal title *") disappears on typing. Orders already
  does it right. Also an accessibility failure (below).
- **Phone layout**: wide tables scroll sideways and the edit/delete
  actions end up off-screen; the dev toolbar covers the last rows (no
  bottom padding for the fixed bar). Show key tables as stacked
  rows on small screens, keep actions visible.
- **Money**: the CRM always shows `$` while orders use `EUR`/`USD`;
  no thousands separators; long amounts wrap in tiles. Deals have no
  currency at all. Pick a suite currency default and format money by
  locale (see i18n plan).

**Medium**

- **Dates** are raw `2026-12-18 22:38` in UTC without saying so, in a
  smaller font that sits higher than the rest of the row. Show local
  time (business time zone or user preference), aligned with the row.
- **Tasks table**: each row shows the status tag *and* three status
  buttons. Use one control (a select or segmented control).
- **Redundancy**: the tickets table on a contact's page has a Contact
  column (always that contact); orders show "Draft #2 · draft".
- **Filters** on the tasks page are tiny text links (`all · todo ·
  doing · done`) with no indication of the active one. Use tabs or a
  segmented control with `aria-current`.
- **Sign-in page** asks for the email twice (link form and code form).
  One email field, then "send link"; the code entry follows on the
  next screen.
- **Page background**: the grey ends where the content ends and the
  rest of the window is white (`html` has no background).
- **Date inputs** show the browser's locale ("tt.mm.jjjj") inside an
  English UI.

**Low**

- `#` id columns in tables are mostly noise for users.
- Sources page: add a copy button to the long `curl` example.
- Wordmark "tiny crm" in link blue looks like a link, not a name.

## Accessibility check

**Good already:** `lang="en"` on every page, viewport meta, `main` and
`nav` landmarks, exactly one `h1` per page, decorative icons are
`aria-hidden`, icon-only buttons have an `aria-label`, deletions use a
native confirm, status is never shown by colour alone (the tag text is
there), and all of tiny-orders' forms have labels.

**Failures (WCAG 2.2 AA), in order of impact:**

1. **Inline editing is mouse-only.** *Resolved by removing inline
   editing (ADR 7 amendment); edits go through the modal.* Editable cells were
   `<span hx-get>`: not focusable, no role, no keyboard activation.
   Keyboard and screen reader users can only use the edit modal.
   Make the trigger a `<button>` with a name like "Change stage of
   Website relaunch". (2.1.1 Keyboard, 4.1.2 Name, Role, Value)
2. **Modals aren't dialogs.** No `role="dialog"`/`aria-modal`, no
   accessible name, focus stays on the page behind, nothing keeps Tab inside the
   modal, Escape doesn't close it, focus doesn't return afterwards.
   Labels inside the modals aren't tied to their fields (no `for`).
   Switching to a native `<dialog>` with `showModal()` fixes most of
   this in one go. (2.1.2, 2.4.3, 1.3.1, 4.1.2)
3. *Resolved with the quick-add bars (ADR 7).* **Unlabelled form fields** in the quick-add forms listed above (18
   fields across CRM and projects). (1.3.1, 3.3.2, 4.1.2)
4. **Errors and inline updates aren't announced.** No `aria-live`
   region; HTMX swaps happen silently, and errors (B2) not at all.
   (4.1.3 Status Messages)
5. **Focus is hard to see** on buttons (Bulma removes the outline; the
   focus shadow is faint). Add a clear `:focus-visible` outline in
   `suite.css`. (2.4.7, 2.4.11 Focus Not Obscured: also the fixed dev
   toolbar can cover focused rows at the bottom)
6. **Same-name controls.** Every row has buttons named just "Edit" and
   "Delete"; a screen reader list shows "Edit, Edit, Edit". Include the
   record ("Edit deal Website relaunch"). (2.4.6, 2.5.3)
7. **Contrast**: grey meta text (`has-text-grey`, e.g. "← all
   contacts", the contact details line) measures 4.38:1, just under
   4.5:1. Darken the grey one step. (1.4.3)
8. **No skip link** to the main content. (2.4.1)

**Minor:** tables have no caption or `aria-label` and `th` has no
`scope`; the dev toolbar uses `role="status"`, which makes screen
readers announce it; a plain region is enough.

## Suggested order of work

1. Shared fixes in `tiny-ui` (one change, all apps): error toast and
   live region (B2, a11y 4), `:focus-visible` outline, skip link,
   darker grey, `html` background, bottom padding for the dev toolbar,
   a `<dialog>`-based modal partial.
2. Per-app templates: labels on quick-add forms, record names in
   button labels. (Inline editing has been removed, ADR 7.)
3. Phone layout for tables.
4. Visual pass (dashboards, typography, accents, labels for statuses),
   ideally together with running unslop and impeccable.
5. i18n (`docs/plans/i18n.md`), which also covers money and dates.

## Review against "generic AI look": unslop and impeccable (2026-12-19)

Done together with the new visual style ([ADR 31](adr/0031-visual-style-daylight.md)).

**How the tools were run**
- **impeccable**:
  - The deterministic detector, `npx impeccable detect` with 63 rules,
    was run on rendered snapshots of 20 pages:
    - crm: dashboard, contacts, contact, companies, deals, deal edit,
      tickets, ticket;
    - projects: dashboard, projects, project, tasks;
    - orders: dashboard, orders, order, invoices, sources;
    - auth: login, admin, settings.
  - Each page was scanned at 1280 × 800 and at 390 × 844.
  - It was also run on `suite.css` and every template directory.
  - The pages were fetched with a dev session and served locally,
    because the detector can't sign in.
- **unslop** has no detector. Its sign list (`references/signs.md`)
  and its final checklist were applied by hand.

**impeccable findings, all fixed**

| Rule | Where | Fix |
|------|-------|-----|
| low-contrast (3.1–3.7:1) | every text link (Bulma's lighter "on-scheme" link shade) | link shade pinned to `#1f5fbf`, 6.1:1 |
| hover-layout-shift (127 hits) | every light/white button moved 1 px on focus (Bulma sets border-width 0 at rest, 1 px on focus) | border width pinned to 1 px |
| line-length | intro paragraphs on orders/invoices/sources | `max-width: 64ch` on page-level paragraphs |
| straggler (phone) | invoices intro | `text-wrap: pretty` on paragraphs |
| side-tab | message bubbles, toast, app-picker current item | message direction by indent and tint; toast strip on top; current item by background |
| border-accent-on-rounded | dialog and toast top strips | top corners square; waived inline with the reason |

The final run reports 0 findings on all pages, at both sizes, and on
the stylesheet and templates.

**unslop signs: what changed**
- Uppercase, letter-spaced labels (table heads, stat labels, picker
  title) are now sentence case.
- "Inter" is gone from the font stack.
- Heading weights are at most 600.
- Shadows only on floating layers.
- Spacing is on the 4 px scale, with 2 px nudges inside small controls.
- One link colour; the app colour appears only as the signal.
- Figures are tabular, in one format.

**unslop signs: kept on purpose**
- 4 px control and 6 px panel radii, against its default guide of
  8–10 and 12–16. The tighter shapes are part of the chosen character.
- Solid slate primary buttons.
- The dev toolbar's uppercase "DEV MODE" badge (dev only).

**Copy, fixed 2026-12-19**
- "Mark as Open / Pending / Closed" is now one sentence-case phrase per
  status ("Mark as open", "Als offen markieren").
- Stat labels are sentence case in both languages ("Contacts",
  "Offene Rechnungen").
- No placeholder ends in "..." any more.
- The tasks table's three status buttons per row are already in the
  accessibility item.

## Second unslop and impeccable review: wiki, time, hours panels (2026-12-20)

Covers what was built after the first review: tiny-wiki, tiny-time
(steps 1–4) and the shared "Hours" panel in tiny-projects and the CRM.

**How the tools were run:** as before.
- `npx impeccable detect` (4.13.16) on rendered snapshots of 24 pages:
  - wiki: home, page, edit, history, revision, share, all pages, trash,
    public page, search;
  - time: week (with the search dropdown open), entries, new entry,
    approvals, settings, My month, team, person, statement, working
    time, reports;
  - projects: project page with the hours panel, project edit;
  - crm: contact page with the hours panel.
- Each page was scanned at 1280 × 800 and 390 × 844. Lazy panels were
  put into the snapshot, so the detector saw them.
- The detector also ran on `suite.css` and the template directories.
- unslop's sign list was applied by hand.

**impeccable findings**

| Rule | Where | Fix |
|------|-------|-----|
| hover-layout-shift (every page) | the navbar search grew from 16 to 22 rem on focus, and its "/" hint vanished | fixed width; the hint is hidden, not removed |
| side-tab | working-time rows with a warning (3 px stripe); wiki link picker's current item | rows get a light amber tint; the picker's current item has a background only |
| flat-type-hierarchy | My month, statement: the page title (h1) was the size of section titles | page titles in a panel head are 1.125 rem (18 px) |
| line-length | hints under reports and working time | 60ch and `text-wrap: pretty` |
| cramped-padding (phone) | lines of the wiki revision diff | 2 px more room above and below |

**Kept on purpose:** these findings remain in the final run, which
reports nothing else at either size and 0 on the stylesheet and
templates.
- *hard-offset-shadow* on pages with a primary button: this is the
  raised ledge, the suite's one tactile accent (ADR 31).
- *nested-cards* on the wiki editor: the editor's frame is a field
  like a textarea, not a card inside a card.

The detector can't waive either one by value, only for whole files,
and that would hide real findings later. So there is no
`.impeccable` config, and they stay listed here.

**unslop signs: what changed**
- Uppercase, letter-spaced labels had come back in four places. All
  are sentence case now:
  - tiny-time's figures and weekday heads;
  - the statement's subheadings;
  - the hours panel;
  - the permissions page's app headings.
- Figures in bold 700 (statement key figures, budget over) are 600,
  as everywhere else.
- Copy: no greetings, exclamation marks, "..." placeholders or hype
  words in the new en/de texts.

**Still open:** tiny-time's menu has eight entries, which is a lot for
one bar. Members see fewer of them (no Approvals, Team or Settings),
but at 1024 px the bar is full. A grouping such as "My week · Entries
· My month · Working time" and "Reports · Approvals · Team" belongs
in the backlog. *Done (ADR 44): Reports, Approvals, Team and Settings
are a "Manage" group, and the search field is narrower between 1024
and 1215 px.*

## Third unslop and impeccable review: settings and the org (2026-12-21)

Covers what the settings plan ([ADR 51](adr/0051-org-settings-and-app-settings.md)) added: the overview at tiny-auth's `/settings`, the Organisation tab, the org on the sign-in page and in the bar, the shared settings head in tiny-time and tiny-orders, the "Settings" entry in the app picker and the settings commands.

**How the tools were run:** as before, in German, with an org name and logo set.
- `impeccable detect` (4.13.16) on rendered snapshots of 7 pages:
  - auth: sign-in, overview (admin), Organisation tab;
  - time: settings, week with the app picker open, week with the `/einst` command list open;
  - orders: settings.
- Each page was scanned at 1280 × 800 and 390 × 844.
- unslop's sign list was applied by hand, to screenshots of the same pages.
- The member's view of the overview (no organisation section) was not snapshotted; the tiny-auth tests cover it.

**impeccable findings**
- None on any page at either size, apart from the raised ledge on primary buttons (*hard-offset-shadow*, kept since ADR 31).
- On the open app picker, two *text-occlusion* hits: page text covered by the menu. That is what a menu does, so nothing changed.

**unslop signs: what changed**
- **Repetition on the overview.** "Einstellungen" stood in the title, two jump links and two panel heads. The sections are now "Persönlich", "Organisation" and "Apps" ("Personal", "Organisation", "Apps").
- **Filler.** "Jede App hat ihre Einstellungen auf einer eigenen Seite." said what the list below it shows. Removed.
- **Command list.** Every settings row ended in the same "Einstellungen" tag, so the word appeared up to three times per row. The rows are now "Übersicht", "Orders", "Time", each with its app's icon, and "Einstellungen" only in the right-hand column. The old labels stay as keywords, so `/settings time` still works.
- **The org twice on the sign-in page**: small in the bar, large above the form. The bar's copy is hidden there.

**Found on the way, fixed:** the app and language pickers didn't close on Escape, only on a click outside. Escape now closes them and puts focus back on their button.

## Fourth unslop and impeccable review: quotes (2026-12-22)

Covers step 4 of the [quotes plan](plans/quotes.md): the list and its views, the new-quote page, a quote in every state (draft, open, expired, accepted, declined, replaced, second version), and the "Quotes" panel on a deal in tiny-crm.

**How the tools were run:** in German, with `impeccable detect` (4.13.16) on the running pages, which need no sign-in in dev mode, at 1280 × 800 and 390 × 844. unslop's sign list was applied by hand.

**impeccable findings**
- *unbalanced-heading* (phone): a quote's number and title broke with one word alone on the second line. Page titles are now balanced (`text-wrap: balance`), in all apps, and a quote's number stays in one piece.
- *hard-offset-shadow* on pages with a primary button: the raised ledge, kept since ADR 31.

**Found by hand, fixed**
- **A promise the app doesn't keep.** A draft said that it replaces the older version once finalised, also when that version had been accepted meanwhile, and finalising was then refused. The page now says so, and the "Finalise" button is gone.
- **Buttons named like states.** "Accepted" and "Declined" next to a status tag with the same words. They are now "Record as accepted" and "Record as declined".
- **Spacing.** The delete button of a draft touched the "Versions" panel below it.
- **A frame in a frame.** The table of versions sat inside the panel's padding. It now fills the panel, and turns into cards on phones like the other lists.
- **Copy.** The empty list only spoke of downloading a PDF; it now says that a yes becomes the invoice draft. The hint about the missing mailbox (also on invoices and reminders) is two plain sentences.

**Not covered:** the panels for sending and attachments with real data, because no mailbox and no tiny-files were running.

## Fifth unslop and impeccable review: files, mail, bank and billing pages (2026-12-23)

Covers pages that shipped without a review of their own: tiny-files (listing, folder, file page, trash, search), tiny-crm's triage inbox, mailboxes, mail simulator, contact import, settings, company page and ticket page with history, and tiny-orders' bank matching, billing runs, rates, recurring invoices, reminders and settings.

**How the tools were run:** in German, on fresh databases with demo data (five mails waiting in triage, a CAMT statement with seven lines against five issued invoices, folders and files with and without thumbnails).
- `impeccable detect` (4.13.16) on 29 running pages, at 1280 × 800 and 390 × 844.
- unslop's sign list was applied by hand to screenshots at desktop and phone width.

**impeccable findings**

| Rule | Where | Fix |
|------|-------|-----|
| low-contrast (2.8:1) | red text: a mailbox's last error, "33 days overdue" on reminders | `.has-text-danger` uses the suite's red, 6.6:1 |
| line-length | the hint under the statement upload (~190 characters a line), the intro on recurring invoices | hints in a panel are 60ch wide; intros above a panel 58ch (was 64ch, which is ~85 characters of German) |
| tight-leading (phone) | the subtitle of a mail in triage | subtitles have a line height of 1.4 |
| body-text-viewport-edge (phone) | the hint beside "Add note" on a ticket ran off the screen | the hint wraps below the button |

**Kept on purpose**
- *hard-offset-shadow*: the raised ledge (ADR 31).
- *nested-cards* on a ticket: the messages are bubbles in the conversation panel.

**Found by hand, fixed**
- **A placeholder cut mid-word.** Between 1024 and 1215 px the search field is narrow (ADR 44), and its placeholder ended in "Suchen oder / für". It now ends in "…".
- **tiny-files: names in two columns, rows in two heights.** A file with a thumbnail started 18 px further right than one with an icon and made a taller row. An icon now takes a thumbnail's room. Sizes are in monospace like other figures.
- **tiny-files: the same words twice.** The field beside "New folder" had "New folder" as its placeholder; it says "Folder name".
- **tiny-files (phone):** the row's buttons sat under an "Actions" label, one higher than the other. They are right-aligned on one line, as in the other lists.
- **Triage: fields for choices nobody made.** "Ticket number" and "Contact to link" were always shown, with a hint saying when they count. Each shows only while its choice is picked.
- **Triage: the sender twice.** The line under the subject repeated the mail's own head. It names the mailbox.
- **Triage list:** "Decide", a reason and "No ticket" stood in one even row, so every mail seemed to be marked "Advertising". The reason and "No ticket" form one group, apart from "Decide".
- **Ticket: a button for the status it has.** An open ticket offered "Mark as open". The current status isn't offered.
- **Ticket: a promise the form doesn't keep.** Without a mailbox the field said "Write a reply to the customer" above a button "Add note". It says "Write an internal note".
- **Mailbox form:** when editing, "Next" and "Save" were both primary. "Next" is a plain button there.
- **Attachments panel:** "Upload" stayed next to "Attach files" although choosing files uploads them; it is only there without scripts now. The paper clip no longer touches the heading.
- **File fields** (statement upload, contact import): the browser's own button was larger than every other control. It is drawn like a small light button.
- **Bank matching:** a suggested invoice's open amount started its line with a separator ("· 1.487,50 EUR"); it has its own line. For a line without a match, the three actions were stacked in a ragged column; the number field stands above the two buttons.
- **Orders:** intros were body size on some pages and small on others, and "Bill hours" had a blue back link with different words. One size, one back link.

**Open**
- The mailbox form mixes normal and small fields between its steps, and shows "Move to folder" while "Leave in place" is selected.
- A new version of a file still takes two clicks ("Choose new version", "Upload version"), unlike the listing.
- The file page shows the type as a MIME type (`image/png`).

**Not covered** then, reviewed in the sixth review below: tiny-crm's Brevo and meeting-link pages, the CSV column step of both imports, splitting a payment, the rich editor's slash menu and toolbar.

**tiny-auth's integrations and groups pages** (same day, signed in as the dev admin; the detector ran on snapshots fetched with that session and served locally, at both sizes):
- *tight-leading* (impeccable): permission labels that wrap had a line height of 1.25. It is 1.4.
- **Half a strip.** The "New group" form's grey foot ended at 32 rem, in the middle of the panel. The foot spans the panel; only the field is narrow.
- **Bold descriptions on phones.** As a card, an integration's whole first cell was semibold, description included. Only the name is.
- **Permission keys squeezed the labels on phones** into three and four lines. The key stands under its label there.
- **An off-palette notice.** "Group created" was Bulma's bright cyan info box. It is a success notice like on the other pages, and the remaining info notices (sign-in, users, mailboxes) are a tint of the suite's blue.
- Intros and descriptions were up to 110 characters a line; they are 60ch wide. The empty list's text was indented further than the intro above it.
- **The email twice on the sign-in page** (link form and code form, open since the first review). The page asks for the address once; after "send link" it shows the code field for that address, with a way back to another address. A wrong code stays on that step instead of starting over. The dev notice's long link no longer runs out of its box on a phone.

## Sixth unslop and impeccable review: the pages the fifth left out (2026-12-23)

The Brevo setup (key, list and fields, preview, status), the meeting-link mail, the CSV column step of the contact import and the bank import, splitting a payment, and the wiki editor's slash menu and toolbar. The stack ran signed in through tiny-auth with both integrations on and a local stand-in for Brevo's API; the detector ran on 16 snapshots fetched with that session, at 1280x800 and 390x844, and the editor's pop-ups were looked at in the browser, since they only exist after typing.

| Finding | Where | Fix |
| --- | --- | --- |
| *tight-leading* (impeccable) | the checkbox on the split page | checkboxes in a panel have a line height of 1.4 |
| *low-contrast* (impeccable) | "Start with" in front of the wiki's template picker, 4.3:1 | the label uses the text colour |
| Icons at 1.7:1 | the editor's toolbar and slash menu | muted grey instead of the outline colour |
| Pop-ups without an edge | the same two, light grey on the white page | a border and the larger shadow |
| A group name in capitals under a tab of the same name | slash menu | written like the suite's other labels |
| Buttons stacked onto each other on a phone | Brevo key, list and preview steps | grouped as `.buttons` |
| The same card label five times | Brevo's field mapping on a phone | it stays a two-column table there |
| "Set up" in the middle, "Switch off" at the right | an integration's row on a phone | both stand together |
| A chip beside a lamp | "running" next to "confirmed" on the Brevo page | both are lamps |

Nothing to change on the meeting-link mail and the two column steps.

**Backlog items from the fifth review, done with this one:**
- The mailbox form has one field size in every step, and "Move to folder" shows only while "move" is selected.
- A new file version uploads when the file is chosen; the second button is the fallback without scripts.
- A file's type is in words ("PDF document", "PNG image", "DWG file"), with the MIME type as the tooltip.

**Done afterwards:** the split page starts with the suggested lines and one free one (at least two) and has "Another line", which keeps what was typed and saves nothing. `/contacts/{id}/meeting-link` leads a person without a link of their own to the setting, as the contact page's button does, instead of answering with bare JSON.

## Seventh unslop and impeccable review: inbox follow-ups and tags (2026-12-24)

tiny-crm's inbox with the bulk bar, the decided mail and the blocked senders (ADR 66), tags on tickets and deals in their lists, forms and pages (ADR 71), the settings page and the inbox in the search. In German, on a fresh database with demo data. `impeccable detect` (4.13.16) ran on nine pages at 1280x800 and 390x844 and found nothing but the kept *hard-offset-shadow*. unslop's sign list was applied by hand.

**Found by hand, fixed**
- **Help texts that never showed.** The rule that collapses an empty panel body also hid paragraphs, since they have no child elements: the one above the blocked senders, and the one above the ticket categories. It applies to containers only.
- **Inbox list:** the tick box stood above the baseline and the address began under it. The box has its own column, and the bar's labels have one size.
- **Decided mail (phone):** the decision, who made it and "Undo" were three narrow columns. They stand under each other.
- **Ticket list (phone):** the tags squeezed the subject into half a line. They are under it.
- An empty list said "No tickets yet" although a filter was set. It says that nothing matches.

## Eighth unslop and impeccable review: tiny-calendar (2026-12-26)

Week, month, event, event form, calendars and their sharing, import and trash (ADR 89), in German, on a fresh database with made-up events, several of them at the same time. `impeccable detect` (4.13.16) ran on ten pages at 1280x800 and 390x844; the import preview and the open delete panel were looked at in the browser. unslop's sign list was applied by hand.

| Finding | Where | Fix |
| --- | --- | --- |
| *text-overflow* (impeccable) | the time of events that share their hour | two next to each other show only the start, three and more only the title; the tooltip has the rest |
| Hardly any title left | month, behind "09:00–10:00" | the start is enough there |
| Titles of one syllable a line | week, in the suite's usual page width | the calendar may be wider than other pages, and long words are hyphenated |
| The panel with the choice what to delete ran off the screen | event on a phone | it opens under the title, across the page |
| "All calendars" above the list of switches (German) | beside the calendar | "Calendars" |
| An empty strip above the buttons | import preview | removed |

Kept: *repeated-container-text*, a daily event stands on every day, and *hard-offset-shadow*. An event is a tint of its calendar's colour with a thin border, without the coloured stripe on the left that generated calendars have; taken time is dashed, so it doesn't depend on colour.

**Added on 2026-12-27 (ADR 90):** the choice of a reminder on the event and in the form of a new one, looked at in German at desktop and phone size. It is a select with its own button, since it is saved apart from the event.

**Added on 2026-12-27 (ADR 94):** due tasks and invoices, absences and holidays in week and month, the links on an event and in its form, "Events" on the pages of a contact, a deal and a project, and events in the search. In German, on a fresh database with made-up records in five apps. `impeccable detect` (4.13.16) ran on eight pages at 1280x800 and 390x844 and found nothing but the kept *hard-offset-shadow*. By hand:

| Finding | Where | Fix |
| --- | --- | --- |
| The icon stood in a line of its own above the text | dates in the week | icon and text run together and may take two lines |
| Dates as far apart as events, though they have no box | week and month on a phone | they stand close, in line with the day |
| The place under the date looked like a part of it | "Events" on a phone | the date has a line of its own |
| "Time" named as unreachable in every search | search in all apps | tiny-time has no search and is no longer asked |

The suite's dates have no box and no colour, only an icon, so that they stay behind the appointments.

**Added on 2026-12-27 (ADR 91):** the page to subscribe to a calendar and the button for it in the list of calendars, in German at desktop and phone size. `impeccable detect` (4.13.16) found lines of 85 characters in the text about the address, which is narrower now. By hand: the calendar's name stands in quotation marks, since "Mein Kalender abonnieren" is no German; the two buttons in the list stand on one line; and the steps for iPhone and Mac no longer send people to a second device, where the address can't be shown again.

**Added on 2026-12-27 (ADR 92):** the page to connect phones and computers, with a new device, the password shown once and a refused name, and the list of devices in the settings of tiny-auth, in German at desktop and phone size. `impeccable detect` (4.13.16) found lines of 86 characters in the instructions, which are narrower now, and single words on a last line. By hand: "Remove" was indented on phones, and the steps for the iPhone follow what iOS 27 shows.

**Added on 2026-12-27 (ADR 93):** the list of invitations and one of them, the page for people outside, guests on an event and in the form of a new one, free times side by side, and the choice of a mailbox, in German with made-up people. `impeccable detect` (4.13.16) ran on eight pages at 1280x800 and 390x844 and found lines of 94 characters in the settings, which are narrower now, and the kept *hard-offset-shadow*. By hand at desktop and phone size: the days in the list of free times wrapped with month and year, which the page shows already, and all of them looked like links; and a button that only browsers without scripts need stood under the length. An answer is a dot and a word, so it doesn't depend on colour.

**Added on 2026-12-27 (ADR 93, answers to single dates):** an invitation to a series and its page for people outside, one date of the series in the guest's calendar, and the event as its organiser sees it, in German with made-up people. `impeccable detect` (4.13.16) ran on them at 1280x800 and 390x844 and found text cut off at the right edge of a phone, where the list of dates was wider than the screen; it fits now. Only the kept *hard-offset-shadow* is left. By hand: the button to take an invitation back had slipped below the dates a guest answered differently.

**Added on 2026-12-27 (ADR 95):** the page for calendars kept elsewhere, empty, filled, with a sign-in that ran out and with a refused address, the page where an admin sets up a provider, and the busy hours in the week and in the comparison of free times, in German with made-up people. `impeccable detect` (4.13.16) ran on four of them at 1280x800 and 390x844 and found only the kept *hard-offset-shadow* and *repeated-container-text*. By hand: the buttons to connect an account weren't in line with the text above.

**Added on 2026-12-27 (ADR 96):** the settings of one's own booking page, new, saved and with a mistake; the public page with its free times, with later days in another time zone, with the form and a refused name; the page of the appointment, booked and cancelled; an address without a page; and the booked event as its owner sees it, in German with made-up people. `impeccable detect` (4.13.16) ran on four of them at 1280x800 and 390x844 and found only the kept *hard-offset-shadow*. By hand at desktop and phone size:

| Finding | Where | Fix |
| --- | --- | --- |
| Three links ran together like one sentence | "All calendars" | a row of links with room between them |
| The time zone stood below fifty times | public page | it comes before the times |
| Buttons touched each other | public page on a phone | room between them, and the button is in line with its field |
| No way back to the free times | cancelled appointment | a link to book a new one |

**Added on 2026-12-27 (searching for a record to link):** the event and the new event, against a running tiny-crm and tiny-projects. `impeccable detect` (4.13.16) at 1280x800 and 390x844 found only the kept *hard-offset-shadow*. By hand: the frame of the focused field covered its label, and the edge of the list cut off the shadow of the button below it, which was also out of reach after many results. All three are fixed.

**Added on 2026-12-27 (switches):** apps, areas and integrations are switched with a toggle, green or red, instead of a tag with a button next to it. The knob stands at the other end when it is off, so it doesn't depend on colour, and a screen reader hears what the switch does. Looked at by hand at desktop and phone size.

**Added on 2026-12-27 (ADR 99):** the shift roster as planners see it, as a draft and with changes since it was published, as others see it with their own shifts and with the whole roster, the form for a shift, the list of positions and the setting, in German with made-up people at desktop width, the draft and the form at phone width too. By hand: on a phone the grid becomes a list by day; changed and dropped shifts are named in words, so they don't depend on colour; and an empty week says in one sentence what to do, instead of "No shift" on seven days. Later that day also the usual week, filling a week, the warnings and hours in the draft, past shifts on one's own week, the form that takes one over, the layer in tiny-calendar and the print view, in German at desktop width, the draft and one's own week at phone width too. By hand: warnings are words under the shift they are about, on a phone with the person's name; and what filling left out is a list of whole entries with the reason. On 2026-12-28 also taking and swapping shifts (ADR 101): the page as someone who is offered a swap, at both widths, and as a planner, and the setting. By hand: on a phone the choice of the shift given in return ran out of the panel, now it takes its width.

**Added on 2026-12-27 (ADR 100):** the main pages of all apps without data, in German at desktop size, two of them at phone size. By hand, without `impeccable`:

| Finding | Where | Fix |
| --- | --- | --- |
| Empty lists on the bare page, indented against the title | invoices, quotes, recurring invoices, reminders, bank matching | inside a panel |
| The intro stuck to the buttons above it | invoices | it is part of the empty list now |
| Intros nearer to the panel than to their title, in three sizes | all apps | one class, `.suite-intro` |
| Sentences glued together from fragments, with "upsert" and field names | orders, order sources, dashboard of tiny-orders | written anew, links of their own |
| "You create one on the Invoices page", on that page | invoices without order sources | says which button to use |
| A hint stuck to the panel head | approvals | room above it |
| A double gap between hint and empty text | ticket categories, handover, files | one gap |

## Ninth unslop and impeccable review: tiny-books (2026-12-28)

All pages of tiny-books, in German with made-up receipts, payments and mails: the list in its three states and without a hit, receipts from a photo, a PDF, a ZUGFeRD PDF and an XRechnung, before and after checking, handover and billing on, a possible duplicate, one that came by mail, the bank pages, the handover and the settings with reading and mailbox; also as a member who only sees their own receipts and as a tax adviser. `impeccable detect` (4.13.20) ran on 30 pages at 1280x800 and 390x844. After the fixes only the kept *hard-offset-shadow* (ADR 31) is left. unslop's signs were checked by hand.

| Finding | Where | Found by | Fix |
| --- | --- | --- | --- |
| Fields wider than their column, cut off at the panel's edge | "Period, VAT ID and note" on a receipt, and the invitation form in tiny-calendar | hand | what is inside `<details>` gets the page's `border-box`, for all apps |
| A supplier with one very long word pushed the totals out of the list | list at 1200 px | hand | long words are hyphenated |
| "but 595.00 is to be paid there", for a payment of exactly 595.00 | bank, when a payment's text fits two receipts | hand | a reason of its own, `one_of_several` in the REST API |
| Two states of one receipt at opposite ends of the line | list and handover on a phone | hand | they stand together |
| The last amount of the tax table cut off | receipt on a phone | hand | smaller gaps and type |
| The preview filled the screen before the first field | receipt on a phone | hand | about half the screen |
| What belongs to a ticked payment started left of it | bank on a phone | hand | in line with the payment's text |
| An amount apart from its currency | choosing a receipt for a payment, on a phone | hand | they stay on one line |
| The same note twice | e-invoice of a small business | hand | shown once |
| Four links back in three styles | bank, billing on, reading, mailbox | hand | the suite's grey link with an arrow |
| Lines of 86 to 89 characters | bank, handover, settings | detector | 60ch |
| A box inside the panel | what is still open on a receipt | detector | a rule above it |
| Tight lines, single words on a last line | "paid on the spot", duplicates | detector | line height 1.4, `text-wrap: pretty` |

Kept: the row of fields per category in the settings, each with its own button, because each row is saved by itself; and the dashed frame of fields a model has read, which a sentence above the form explains, so it doesn't depend on colour. Not checked: a real phone, where browsers show a PDF inside a page only in part or not at all; "Open in a new tab" is there for that.

## Tenth review: installed on a phone (2026-12-28)

What changed for the plan [installable-apps.md](plans/installable-apps.md), in German with made-up data: the personal settings with the new section, the list of tickets and one ticket, the week with the timer stopped and running, the list of receipts after a photo and one receipt. `impeccable detect` ran on them at 1280x800 and 390x844, the running timer at phone size only. unslop's signs were checked by hand.

| Finding | Where | Found by | Fix |
| --- | --- | --- | --- |
| Lines of about 160 characters | "Devices" in the personal settings | detector | 65ch, like the other device texts |
| "Apps" next to the new list of apps, though it leads to their settings | personal settings | hand | "Settings of the apps" |
| The number was a ticket's title, the subject came second | list on a phone | hand | the subject is the title |
| Three rows of filters before the first ticket | list on a phone | hand | two in a row |
| The reply field far below a long conversation | ticket on a phone | hand | a button at the top leads there |
| A sentence that ran out of view with the table | empty week on a phone | hand | it stays in view |

Kept: *hard-offset-shadow* (ADR 31); *nested-cards* on a ticket, where each message is a box in the conversation; *pulsing-dot* beside the running timer, which shows that time is being counted and stands still for people who prefer less motion. Not checked: a real phone, so neither the notch nor the share sheet.

**Added on 2026-12-28 (ADR 100):** two findings of the people who use it. Help text bunched up on the left half of the page, so the limits of 58 to 70 characters that earlier reviews had set are gone and the text is as wide as its panel. The sections at the top of a settings page didn't look like links, so they are underlined and in the link colour. Looked at by hand in German at desktop size, two pages at phone size too.
