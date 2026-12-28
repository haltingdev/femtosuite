# 106. An installed app brings its own back button and a way out of files

- Status: accepted
- Date: 2026-12-28
- Plan: [installable-apps.md](../plans/installable-apps.md), step 3
- Extends: [ADR 105](0105-installable-per-app.md) (installable per app)

## Context

An app installed on an iPhone runs without a browser around it. There is no
back button and no reload button. A PDF or a download on the app's own
address takes the place of the page, and according to reports to WebKit
([290847](https://bugs.webkit.org/show_bug.cgi?id=290847),
[236943](https://bugs.webkit.org/show_bug.cgi?id=236943)) nothing leads back
from there except closing the app. Android has a back button of its own.

## Decision

- **Back and reload stand in the top bar**, in every app, through
  `tiny_ui::phone_bar`. They are in the page but hidden, and `nav.js` shows
  them only where `navigator.standalone` is true, which only Apple's
  browsers set. Back is missing where there is nothing to go back to.
- **A link to a file says so**: `data-file`, or `data-file="image"` for a
  picture. In an installed app on an iPhone it opens a dialog. A picture is
  shown there, and any file can be handed to the phone's own share sheet,
  which saves it, prints it or passes it on. Everywhere else the link does
  what it always did.
- **Sharing takes a second tap.** Browsers allow it only right after a tap,
  and the file has to be loaded first.
- **Links to other apps stay as they are.** They have another address, and
  the phone opens those with a way back of its own.
- **Pages reach to the edges of the screen** (`viewport-fit=cover`), and
  suite.css keeps their content clear of the notch and the home bar.
- **Fields have text of 16 pixels on touch screens** below 1024 pixels,
  because iPhones zoom into a field with smaller text and stay there.

## Consequences

- A test in tiny-ui looks at the links to the known addresses of files in
  all apps and fails when `data-file` is missing. A new kind of address has
  to be added to it.
- Sharing files needs HTTPS. Over plain HTTP, as with
  `scripts/dev.sh --phone`, a picture still opens in the dialog, and other
  files open the old way.
- The dialog loads a file into memory before it is shared.

## Considered

- **Showing PDFs in the dialog**: iPhones show a PDF inside a page only in
  part or not at all.
- **Serving files from another address**, which the phone would open with a
  way back: one more name, certificate and sign-in per app.
- **Only the swipe from the edge**: it does the same as the button, but
  nobody is told about it.
