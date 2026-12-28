---
title: "The suite on the home screen: installable apps"
status: in-progress
created: 2026-12-28
started: 2026-12-28
done:
adrs: [105, 106]
notes: >-
  Asked for by the user on 2026-12-28, as a plan first. The camera button
  of tiny-books was built on its own and doesn't depend on this. Option A
  (one icon per app) was decided with the user on 2026-12-28.
---

# Plan: the suite on the home screen

## Goal

Someone taps an icon on their phone and is in the app: no address to
type, no browser bar, signed in. Photographing a receipt, starting the
timer and answering a ticket then take a few taps.

**Done means:** every app of the suite can be put on the home screen of
an iPhone and an Android phone with its own name and icon, opens without
the browser's bar, and the three tasks above work there, tried on real
devices.

Not in scope: apps in the App Store or on Google Play, working without a
connection, and notifications. See "Later".

## Where we are

As of 2026-12-28, before step 1:

- The pages work at phone width, but there is no manifest, no icon file
  and no service worker. The app icons are symbols in a shared SVG
  sprite (ADR 20), which a phone can't use as they are.
- **Every app has its own address** (`books.<domain>`, `time.<domain>`),
  and that was decided twice: ADR 27, and
  [instance-readiness.md](instance-readiness.md), "One hostname per app",
  because one shared address would let a hole in the wiki reach the CRM.
- One sign-in covers all addresses through a shared cookie (ADR 23). It
  lasts 30 days. Signing in happens at `auth.<domain>`, by link or by
  6-digit code.
- `/static/` is open without signing in, also while an app is switched
  off (ADR 97), and the security policy already allows a manifest from
  the app's own address.
- tiny-books has a button that opens the camera directly. It is an
  ordinary file field, so it doesn't need an installed app.

## What phones allow

Looked up on 2026-12-28; "to try" means no source settled it.

| Question | iPhone | Android (Chrome) |
|---|---|---|
| What is needed to install | nothing since iOS 26; name and icon come from the manifest ([WebKit](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/)) | a manifest with icons; no service worker for the browser's menu entry ([Chrome](https://developer.chrome.com/blog/update-install-criteria)) |
| Several addresses as one app | no | no: `scope_extensions` is for desktop Chrome only ([intent to ship](https://groups.google.com/a/chromium.org/g/blink-dev/c/KJ3gMgcvFgs)) |
| Going to another address from the app | opens in a browser view on top ([firt.dev](https://firt.dev/notes/pwa-ios/)) | to try |
| Sign-in | not shared with Safari, but copied when installing ([firt.dev](https://firt.dev/notes/pwa-ios/)); whether two installed apps share it: to try | to try |
| A link in a mail opens the installed app | no, so signing in needs the code | to try |

So the suite can't be one icon that behaves like one app, as long as
every app has its own address.

## Options

| | Option | For | Against |
|---|---|---|---|
| A | **One icon per app.** Each app is installable by itself. | Works with the addresses we have. People install what they use on the phone, often one or two apps. | Moving to another app through the app picker leaves the installed one. Possibly one sign-in per icon. |
| B | One icon for the suite, opening a start page that links to the apps. | One icon, one name. | Every app behind it is another address, so nearly every page would show the browser's bar. That defeats the purpose. |
| C | One address for the whole suite. | One icon that behaves like one app. | Decided against: hundreds of links to rewrite, and all apps would share one origin. |
| D | A native shell around the pages. | Full control, notifications. | Stores, reviews and a second release cycle. The backlog says no native apps for now. |

**Decided (2026-12-28): A.** It is also the first half of any later answer, since
manifest, icons and working without the browser's buttons are needed
either way.

## Decisions

I1 to I7 are built (ADR 105). I6 and I7 were built as proposed.

| # | Decision | Why |
|---|---|---|
| I1 | **One icon per app** (option A), for all apps at once. | The head of the page and the icons are shared code, so one app costs nearly as much as ten. |
| I2 | **tiny-ui serves the manifest and the icons** from the app registry (`SUITE_APPS`), under `/static/`. | A new app gets them with its line in the registry, and a test can demand them. Loading them needs no session. |
| I3 | **The icons are the app's glyph in white on the darker of its two colours**, as PNG in 180, 192 and 512 pixels, drawn by `scripts/app-icons.sh` and checked in. The glyph keeps to the middle, so the same picture also works cut into a circle. | The colour already tells the apps apart. Older iPhones need PNG, and the build shouldn't need an image tool. |
| I4 | **The name is the app's name**, such as "Tiny Books", the same in every language and org. | The manifest is loaded without a session, so it can't know the person's language. |
| I5 | **No service worker** in this plan. | Installing doesn't need one, and a cache that serves old pages is a risk without a benefit yet. |
| I6 | **No banner that asks people to install.** A section in the personal settings explains how to do it on both kinds of phone. | Banners annoy the many who work at a desk. |
| I7 | **No switch.** An app that is switched off keeps its icon on the phone and opens the page that says so (ADR 97). | The icon does nothing until someone installs it, so there is nothing to turn off. Offline photos, if they come, get a switch. |

## Steps

1. **Done (2026-12-28). Tried on an iPhone** with tiny-books and
   tiny-time, before building all of it. `scripts/dev.sh --phone auth
   books time files` runs them for a phone in the same network, each app
   under a name of its own and with the shared sign-in, as in production.
   Result: the user reports that everything works. The log of the trial
   adds that one sign-in with the code was enough for the whole trial and
   that a photo taken with the camera button arrived as JPEG (2.6 MB),
   not HEIC. Not noted one by one, so to watch in steps 3 and 4: what
   moving to another app looks like, and the way back from PDFs and
   downloads. **Not tried: Android**, where Chrome installs only from
   HTTPS, which that script doesn't offer.
2. **Done (2026-12-28, ADR 105). Manifest and icons for every app** in
   tiny-ui (I2 to I4), one shared snippet in the head of each app's pages,
   and tests: every registered app has a valid manifest and all icon
   sizes. Public pages (shared wiki pages, bookings) stay without.
3. **Built (2026-12-28, ADR 106). Work without the browser's buttons:**
   back and reload in the top bar, a dialog for files with the phone's
   share sheet, and room for the notch and the bar at the bottom. Tried in
   a browser that was made to look like an installed app, with sharing
   replaced by a stand-in, then on an iPhone (see below). **Not tried on
   an iPhone:** the share sheet itself, which needs HTTPS and so doesn't
   work with `scripts/dev.sh --phone`.
4. **Built (2026-12-28). The three tasks on the phone**, looked at in
   phone size:
   - Receipts: after a photo the list stays open with the camera button,
     and a link leads to the receipt just added. Files chosen with
     "Upload" open their receipt as before.
   - Timer: one field per line, large buttons to start and stop, and the
     sentence about an empty week no longer runs out of view.
   - Tickets: the subject heads each ticket in the list instead of its
     number, filters stand two in a row, and a button at the top of a
     ticket leads to the reply below the latest message.
5. **Built (2026-12-28). Help and docs:** the section "On your phone" in
   the personal settings (I6) with the apps that are running and the way
   on an iPhone and on Android; README, ADRs, and the UI review of what
   changed, in phone and desktop size.

**Second trial on an iPhone (2026-12-28)**, for steps 3 to 5, with
`scripts/dev.sh --phone auth books time crm files`. Result: the user
reports that everything works; the points weren't noted one by one. The
log confirms one sign-in for the whole trial, the timer started and
stopped, two receipt photos within ten seconds, and a ticket with a reply.
Two things came out of it:

- **The same ticket was saved twice**, seven seconds apart. Nothing kept a
  form from being sent again until the next page was there; two quick taps
  gave the same result in a browser. Fixed for every form that htmx sends
  (`nav.js`): it is locked and its button shows that it is working. What
  took those seven seconds on the phone is not known.
- **Moving to another app feels odd.** It opens in the phone's browser view
  on top of the installed app. That follows from one address per app
  (option A) and can't be changed from a page.

**Still open, so the plan stays in progress:**

- the share sheet for files and PDFs on an iPhone, which needs HTTPS;
- everything on Android, which needs HTTPS to install.

## Later

- **Photos without a connection:** keep them on the phone and send them
  when there is one. Needs a service worker and a store on the device,
  and an answer to what happens with receipts on a lost phone. Its own
  plan, with a switch.
- **Notifications** for an assigned task or ticket. They need an
  installed app on iPhones, so this plan is the first step.
- **Sharing into the app** ("Share" in the photo app, then tiny-books).
  Android only for now.

## Open questions

1. Is there an Android phone, and a test instance with HTTPS for it?

## ADRs

- [105](../adr/0105-installable-per-app.md): I1 to I5, installable per app
  and not as one suite.
- [106](../adr/0106-without-the-browsers-buttons.md): back, reload and files
  without a browser around the page.
