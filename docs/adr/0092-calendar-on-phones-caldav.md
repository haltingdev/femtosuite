# 92. Calendars on phones: CalDAV with a password per device

- Status: accepted
- Date: 2026-12-27
- Plan: [calendar.md](../plans/calendar.md), step 4
- Extends: [ADR 83](0083-device-passwords.md) (a second purpose, and a
  password to type),
  [ADR 68](0068-secrets-tokens-and-who-may-use-them.md),
  [ADR 79](0079-tiny-calendar-access-and-storage.md),
  [ADR 91](0091-calendar-feeds.md)

## Context

People want to see and change their appointments in the calendar program
of their phone or computer. Those programs speak CalDAV and sign in with a
name and a password. The suite has no passwords (ADR 17).

## Decision

### Signing in: a device password one types (ADR 83)

- **The devices of ADR 83 get a second purpose, `calendar`**, in the same
  table, list and check as folder sync. A calendar program can't open a
  page to be allowed on, so here the person makes the password first, in
  the calendar, and types it on the device.
- **Made to be typed:** 20 letters and digits that can't be mistaken for
  each other, 100 random bits, compared without dashes and capitals. It is
  shown once. At most 50 devices per person.
- **It opens CalDAV and nothing else**: not the pages, not the REST API,
  not MCP, not the files. The name typed next to it has to be the person's
  email address.
- **Guests can have one.** It shows what is shared with them, as the pages
  do. Folder sync stays with members.
- **It ends** as in ADR 83: when the person removes the device (in the
  calendar or in the settings), signs out everywhere, or leaves.

### CalDAV, in tiny-calendar

- **Our own handlers, not `dav-server`** (the plan's open point). The
  methods needed are few, and access is decided by the same `Reader` as
  everywhere else. `roxmltree` reads the requests; it knows no external
  entities.
- **Basic auth only.** A session cookie doesn't count at `/dav/`, so no
  page of another app can write there (ADR 59). If tiny-auth can't be
  asked, the answer is 503: a 401 would make phones ask for a new
  password.
- **What is there:** calendars the person can read. Those of which they see
  only taken times are left out, as are other people's private events.
  Due tasks, absences and holidays stay on the pages.
- **A sync token per calendar** is the number of its last change
  (ADR 79), so a program fetches only what changed. A token we can't
  answer is refused as `valid-sync-token`, and the program starts afresh.
- **The program's names for events are kept** (`dav_names`), since a phone
  finds its event under the address it chose. Events made here are called
  after their uid.
- **What a program sends is stored as it came** (ADR 78), so its own
  fields survive. A write needs the present `ETag` if the program names
  one, else 412. The answer carries no `ETag`, so that the program reads
  back what we made of it.
- **Alarms of others stay away.** In a colleague's calendar that one can
  only read, events come without them, with an `ETag` and a token of their
  own.
- **Not possible from a device:** making, renaming, recolouring or
  deleting calendars, and moving events by `MOVE`. A tap on a phone must
  not delete a team's calendar. iPhones ask for a list of tasks when an
  account is added; the answer is 403.
- **`/devices` explains the setup** for iPhone, Mac, Android and
  Thunderbird, and says that Outlook can only subscribe (ADR 91).

## Considered

- **`dav-server`:** built around files; access per event, tokens and
  names would have been written around it.
- **A password for the whole suite:** a phone's backup or a program's
  settings would then hold a key to invoices and contacts.
- **OAuth:** calendar programs support it for the large providers only.
- **No CalDAV, only feeds:** read-only, and up to a day late.

## Consequences

- Programs ask every few minutes. The calendar remembers tiny-auth's
  answer for a minute, as with sessions, so a removed device can go on for
  that long. Without tiny-auth phones keep what they have and try again.
- Phones fetch; nothing is pushed. An iPhone looks when the calendar is
  opened, and otherwise as its settings say.
- Checked with the Calendar app of iOS 27.2 in the simulator, against a
  calendar without sign-in: setting up, and adding, changing and deleting
  events. Signing in is covered by tests only. macOS, DAVx⁵ and
  Thunderbird have not been tried (backlog).
