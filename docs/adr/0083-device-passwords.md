# 83. tiny-auth: device passwords

- Status: accepted
- Date: 2026-12-27
- Plan: [files-sync.md](../plans/files-sync.md), step 2 (S4); shared with [calendar.md](../plans/calendar.md) (K10)
- Extends: [ADR 17](0017-stack-auth.md), [ADR 59](0059-sign-in-hardening.md)
- Extended by: [ADR 92](0092-calendar-on-phones-caldav.md) (the purpose `calendar`, with a password to type, for guests too)

## Context

A program that syncs files, and later a calendar on a phone, works
without its person for months. It can't follow a sign-in link, and it
speaks HTTP Basic. A session would end after 30 days and open the whole
suite.

## Decision

- **One password per device, made by tiny-auth, for one purpose.** The
  only purpose so far is `files`. An app asks with the purpose it is for,
  so a password for files opens nothing else, and it is no session: the
  pages, the REST API and MCP don't take it.
- **The person never sees or types it.** The program starts a request
  and opens a page of tiny-auth, where the signed-in person allows it
  with a click. The program then collects the password, once. It is made
  at that moment and kept as a hash.
- **The page says what is at stake**: the program's name, what it will be
  able to do and as whom, and to allow only what one just started
  oneself. Somebody could start a request and send a colleague the link.
  A request ends after 20 minutes. The link holds only the page's token;
  the token that collects the password goes to the program alone.
- **Members and admins only.** Guests are refused on the page, and a
  password stops working when its person becomes a guest.
- **The list is in the person's settings**, with name, purpose, when it
  was added and last used, and a button to remove each. "Sign out
  everywhere" and removing a person remove their devices too: whoever
  presses it means every access.
- **Only the apps ask tiny-auth** (`/api/v1/device-requests`,
  `/device-requests/poll`, `/device-check`, with the stack secret). They
  remember a right password for a minute, so a removed device is out
  within a minute, and a wrong one for ten.
- **Limits per client and 15 minutes:** 20 requests, 60 wrong passwords.
  A right password works even then, so nobody can lock out a colleague
  behind the same address.
- Audit: `device_request.approved`, `device_request.denied`,
  `device_request.throttled`, `device.added`, `device.removed`,
  `device_password.throttled`.

## Considered

- **A password to copy**, shown once: what K10 had in mind. It ends up in
  notes and chats. Calendar programs without a browser step will need it;
  it can be added to the same table and list.
- **OAuth device flow:** the clients we build for don't speak it.
- **A session token**, as API and MCP clients use: it ends, and it opens
  every app.

## Consequences

- When tiny-auth can't be reached, the app answers 503, not 401. A client
  would take a 401 for a removed device and ask its person to sign in.
- The calendar needs a new purpose, its texts, and the shown password.
