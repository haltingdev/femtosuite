# 105. Every app can be put on the home screen, each by itself

- Status: accepted
- Date: 2026-12-28
- Plan: [installable-apps.md](../plans/installable-apps.md), steps 1 and 2
- Extends: [ADR 20](0020-app-icons.md) (one glyph per app)
- Follows from: [ADR 23](0023-sso-across-hostnames.md), [ADR 27](0027-production-on-a-vps.md) (one address per app)

## Context

On a phone, someone wants to tap an icon and be in the app, without an
address to type and without the browser's bar. An installed web app covers
one address, and every app of the suite has its own. Extending one app to
several addresses (`scope_extensions`) exists in desktop Chrome only.

## Decision

- **One icon per app, not one for the suite.** A single icon would show
  the browser's bar on nearly every page, because each app behind it is
  another address. One address for all apps was decided against before:
  a hole in the wiki would then reach the CRM.
- **tiny-ui serves it all** under `/static/app/`: a manifest and the icon
  in 180, 192 and 512 pixels for every app in `SUITE_APPS`. A page asks for
  it with `tiny_ui::install_head("<id>")` in its head. `/static/` needs no
  session and also answers while an app is switched off (ADR 97); its icon
  then opens the page that says so.
- **The icon is the app's glyph in white on the darker of its two
  colours.** The glyph keeps to the middle, so one picture works as a
  square and cut into any shape. `scripts/app-icons.sh` draws the files
  from the registry, the sprite and suite.css; they are checked in, so a
  build needs no image tool.
- **One name for all languages**, such as "Tiny Books", since the manifest
  loads without a session.
- **No service worker.** Installing doesn't need one, and a cache could
  serve old pages.
- **No banner asks people to install.** The personal settings of tiny-auth
  explain it and link to the apps that are running, because the icon always
  belongs to the page that is open. Guests don't see the section, since not
  every app is open to them.
- **No switch.** Until someone installs an app, nothing shows.
- **Pages for people without an account stay without**: shared wiki pages,
  bookings and invitations.

## Consequences

- Tests in tiny-ui fail when a registered app has no icons, no manifest
  or no tags in its page head.
- Moving to another app leaves the installed one.
- Whoever changes a glyph or a colour runs `scripts/app-icons.sh`; no
  check notices a forgotten run.
- Chrome on Android installs only from HTTPS.

## Considered

- **A start page as the only icon**: see above.
- **A native shell**: a second release cycle and the stores' reviews.
