# 31. Visual style "Daylight": a light bar, a signal colour per app, lamps, figures in monospace

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 3](0003-shared-design-language-in-tiny-ui.md), [ADR 29](0029-shared-ui-accessibility-and-panels.md)
- Note: The base colour was revised the same day; see "History" at the end.

## Context

ADR 29 gave the suite a neutral, modern baseline and left "a distinct
visual direction" open. The UI review (`docs/ui-review.md`) said the
suite read as stock Bulma admin with nothing that says "this is our
tool". It suggested a typographic voice, less chrome, a per-app accent
and labels instead of raw values.

Three directions were mocked on the same contact page and put to the
user on 2026-12-19:

- **A · Ledger**: warm paper, serif titles, ruled tables, ink-stamp
  statuses.
- **B · Signal box**: graphite chrome, a signal colour per app,
  monospace figures, lamp statuses, dense rows.
- **C · Poster**: a saturated colour band per app, heavy grotesk, thick
  rules, big numbers, low density.

We picked **B**. It suits a work tool people use all day: like
a railway signal box, it shows state at a glance. Its graphite base was
replaced by a light one the same day, and the style is called
**"Daylight"** (see "History").

## Decision

All of it lives in `tiny-ui/styles/suite.css`, tokens first, so the four
apps change together. Class names are unchanged; templates changed
only where noted below.

**Tokens**
- Type: the platform's own grotesk (`-apple-system`, `Segoe UI`, …; no
  web fonts, no Inter) for words, and a monospace stack
  (`ui-monospace`, `SF Mono`, …, Menlo) for figures. Body text is
  14 px; headings use weight 600 at most.
- Chrome: a light bar (`#fbfbfa`) with dark text (`#4a4f57`, 8:1) and a
  1 px rule below it.
- Desk and panels: a neutral off-white page (`#f1f1ef`), white panels
  with 1 px rules (`#dadad5`), 4 px control and 6 px panel radii. Only
  floating layers (modal, menu, toast, popups) have a blurred shadow;
  keys and slabs stand on a hard ledge (below).
- Links and the focus ring: `#1f5fbf` (6.1:1 on white, 5.4:1 on the
  desk). Bulma's lighter
  "on-scheme" link shade is overridden.
- Primary actions: slate `#2f3a4a` (white on it: 11.5:1).
- **Signal colour per app**, set from `html[data-app]`, in two shades:
  a bright one for the strips, and a darker "ink" one
  (`--suite-signal-ink`) for marks that must read on the light bar
  (≥ 3.9:1 there):
  - crm: green `#34b27a`, ink `#1f8f5c`;
  - projects: blue `#4c8dff`, ink `#2f6fe0`;
  - orders: amber `#f0a500`, ink `#a86f00`;
  - auth: red `#e5534b`, ink `#c8402f`.
- Status lamps: blue `#2563eb`, amber `#b87500`, green `#1a8a4f`,
  red `#d03b2a`, and "off" `#6b7480`. All are ≥ 3:1 on white.

**Signature: signal and lamps**
- The navbar carries a 3 px strip in the app's signal colour along its
  top edge.
- The app icon in the wordmark is drawn in the ink shade.
- The current section is marked by a 3 px ink bar under it on desktop,
  and by a shaded row in the phone menu.
- Dialogs and the error toast use the same strip along their top edge
  (the app's signal colour for dialogs, red for the toast). Those top
  corners are square.
- Statuses (`class="tag is-{state}"`) are **lamps**: a dot followed by
  the translated word. Status is never shown by colour alone.
  "Off" states (closed, lost, low, archived, cancelled, draft) get a
  hollow dot and a muted word. The state-to-colour map from ADR 3 stays
  the same; `success`, `warning` and `invalid` join it. A plain `.tag`
  with no state is a small outlined chip.

**Signature: raised keys and slabs**

Daylight has one tactile accent: things you press stand on a solid
**ledge**. This is a hard offset with no blur, so it reads as a
physical key, not a floating card. Pressing pushes the element down
onto its ledge. Everything else stays flat.

- **Buttons**
  - Primary (`is-link`): a 4 px ledge in near-black `#080b10`, a faint
    top highlight (`inset 0 1px 0 rgba(255,255,255,.16)`) and a soft
    contact shadow 1 px below the ledge (3 px blur,
    `rgba(21,24,28,.18)`).
  - Secondary (`is-light`): a 3 px ledge in a darker shade of the
    border (`#a6a7a0`), with a contact shadow below it in the same way.
    The accent and destructive variants use their own shade (`#7f9ccc`,
    `#cf8a82`).
  - Small buttons get the 3 px ledge.
  - `:active` moves the button down by the ledge height minus 1 px
    (`translateY`) and leaves a 1 px ledge. The transition is 60 ms.
  - Ghost buttons and disabled buttons stay flat.
- **Row actions in tables** repeat on every row, so they keep only a
  1 px hint of the ledge in their soft border colour, with no contact
  shadow.
- **Panels** (`.suite-panel`, `.box`, `.card`, the stat strip) are
  slabs on the desk. They have a 2 px ledge in `#cfcfc8`, a quieter
  echo of the buttons, and no blur: they sit on the desk, they don't
  float.
- **App keys**: in the app picker, each app's icon is a small key.
  - It has a tint of the signal colour (12 % on white), a border of 45 %
    of it, and a 2 px ledge in the ink shade.
  - The app you are in sits pressed in.
  - A key goes down while its entry is clicked.
- **Wizard**: the current step's number is a slate key with a 3 px
  ledge, the key you are standing on.
- Only one heavy key per view: the primary button. Everything around
  it is quieter.

The public website (a separate repository) follows the same style
and uses the same keys and slabs. Its buttons, the
app overview and the step numbers follow the rules above, and its
tokens repeat these values.

**Components**
- Tables:
  - dense rows (about 34 px);
  - column labels in sentence case, 12 px, muted. The uppercase
    tracked labels are gone.
- Figures:
  - ids, dates, amounts and quantities are monospace with tabular
    digits;
  - `.table td.is-size-7` (dates, SKUs, order ids) picks this up
    automatically;
  - other cells opt in with `.suite-data`.
- Stat tiles join into one **instrument strip**: one frame, cells split
  by 1 px rules, the label above a monospace value.
- Buttons:
  - primary (`is-link`) is solid slate;
  - secondary is white with a border;
  - accent secondary (`is-link is-light`) has link-blue text;
  - destructive (`is-danger is-light`) has red text.

  All buttons keep a 1 px border, so focus no longer shifts them by a
  pixel. Icon and label inside a button are 4 px apart (`gap`).
- Filter tabs (`.suite-filter`) are a segmented switch; the current tab
  is slate.
- Navbar buttons (language, app picker) are ordinary secondary
  buttons. Nav links draw the focus ring inset so the bar's edge doesn't
  clip it.
- Message bubbles: the outbound side is indented and tinted, the
  inbound side indented from the right. The coloured side stripe is
  gone; the direction is named in the meta line.

**Template changes**
- `data-app="crm|projects|orders|auth"` on `<html>` in the four base
  templates.
- `.suite-data` on id, amount, quantity and due-date cells: tickets,
  deals, purchase history, orders, invoices, order lines and tasks.
- The dev toolbar stays dark (`#1d2126`), so dev mode stands out, and
  uses a top rule instead of a shadow.

**Accessibility baseline (ADR 29) kept**
- Text ≥ 4.5:1 (muted text 6.2:1 on white, 5.5:1 on the desk).
- Input borders ≥ 3:1; lamps ≥ 3:1.
- A 3 px `:focus-visible` ring.
- Skip link, panels, dialog semantics and the toast are unchanged.

**Review against "generic AI look"** (unslop and impeccable; findings
are in `docs/ui-review.md`):
- impeccable's detector (`npx impeccable detect`) was run on rendered
  snapshots of 20 pages at 1280 × 800 and 390 × 844.
- It was also run on `suite.css` and all templates.
- The unslop sign list and checklist were applied by hand.
- Everything the detector found is fixed:
  - link contrast;
  - a 1 px shift on focus;
  - line length;
  - side-stripe accents;
  - a warm cream desk (`cream-palette`), see "History".

  Two "accent border on a rounded element" hits (the dialog and toast
  strips, whose corners are square) are waived inline, with the reason.
  impeccable's `hard-offset-shadow` rule flags the ledge. It is waived
  inline where the ledge is defined, with the reason given under "Raised
  keys and slabs".

## Considered

- **A · Ledger** and **C · Poster** (see Context): not picked. B suits a
  work tool people use all day and shows state at a glance.
- **Ink blue** and **a per-app tinted bar** as the base: weighed against
  daylight when the graphite base was replaced (2026-12-19); daylight
  was picked.

## Consequences

- People can tell which app they are in from the strip colour before
  reading anything. Switching apps changes the strip.
- Statuses read the same way everywhere: lamp plus word.
- New apps pick a signal colour, add it to the `html[data-app]` list and
  set `data-app` in their base template. Anything else comes for free.
- 4 px radii and slate primary buttons are a deliberate departure
  from unslop's default radius guide (controls 8–10 px). The tighter,
  instrument-like shapes are the character of this direction.
- Monospace figures take a little more width. On phones, stat values
  drop to 16 px.
- Wide tables still scroll sideways on phones, and the tasks table is
  wider than a 1211 px window in German because of its three status
  buttons. Both are existing backlog items.

## History

- 2026-12-19: Direction B adopted with a graphite base: a graphite
  navbar (`#1d2126`), graphite primary buttons and a cool grey desk.
- 2026-12-19: The graphite base felt too unfriendly and was replaced by
  the light "daylight" base. Everything except the base colours stayed,
  and the style was renamed "Daylight". A first light desk in warm
  off-white (`#f3f1ec`) was dropped: impeccable flagged it on every page
  as `cream-palette`, a reflexive "tasteful" AI background. The desk and
  rules are now neutral.
- 2026-12-20: Raised keys and slabs added (ledges on buttons, panels,
  app keys and the wizard step); the website follows them. Before, there
  were no shadows except on floating layers.
