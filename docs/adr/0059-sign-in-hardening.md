# 59. Sign-in hardening: same-origin writes, invitations with a role, link requests per client address

- Status: accepted
- Date: 2026-12-21
- Amends: [ADR 17](0017-stack-auth.md), [ADR 22](0022-auth-and-ingest-hardening.md), [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md), [ADR 37](0037-groups-capabilities-guests.md), [ADR 45](0045-files-attachments-versions-trash.md)
- Amended by: [ADR 68](0068-secrets-tokens-and-who-may-use-them.md), [ADR 73](0073-more-of-fundament.md)

## Context

A code review of the stack auth found three gaps:

1. **Nothing but `SameSite=Lax` stood between another origin and a
   write.** The session cookie is set for the suite's cookie domain
   (ADR 23), so every host under it is the same *site*, and `Lax`
   only stops other sites. No state-changing route checked where a
   request came from. One app's page, or any other host on the
   domain, could post to another app with the user's session: remove
   a user in tiny-auth, delete a folder in tiny-files. ADR 45 even
   relied on it: the attachments panel posts uploads from a record
   page straight to tiny-files.
2. **Every invitation made a member.** Accepting an invitation
   created the account with the `member` role, whatever the inviter
   meant. A guest (ADR 37) had to be invited as a member and demoted
   afterwards, and was a member for as long as that took.
3. **Link requests were limited per email only.** ADR 22 capped them
   at 5 per email per 15 minutes and left limits per address to the
   edge. Requests for addresses without an account are not stored, so
   one client could ask without end, and could use up the 5 requests
   of anyone whose email it knew, over and over. There are no
   passwords, so there was no shared counter with password failures;
   the counter of wrong codes (`code_failures`) was already separate.

## Decision

**Writes come from the app's own pages**

- `tiny_core::security::is_same_origin_request` decides: when the
  browser sends `Sec-Fetch-Site`, it must be `same-origin`
  (`same-site`, `cross-site` and `none` are refused, and an `Origin`
  that looks right doesn't outvote it). Without that header (older
  browsers, and pages served over plain http on a host that isn't
  localhost), `Origin` must name the host the request was sent to:
  `X-Forwarded-Host`, else `Host`, as for sign-in redirects (ADR 23);
  the scheme is compared when `X-Forwarded-Proto` says which one the
  browser used. With neither header the request is refused.
- `tiny_auth_client::auth_mw` applies it to every request with an
  unsafe method (anything but GET, HEAD, OPTIONS, TRACE) that carries
  the session cookie and no bearer token, before the session is
  looked up. The answer is 403, as JSON with code
  `cross-origin-refused` on `/api/` and `/mcp`, and an audit line
  `request.cross_origin_refused`. Every app mounts this middleware, so
  no app can leave the check out.
- Exempt, because they don't ride on the cookie: bearer tokens (API
  and MCP clients, the stack secret; a bearer token decides even when
  a cookie comes along), health and static files, public pages
  (`with_open_prefix`), and routes mounted outside the middleware that
  check a token or signature of their own. Auth off (dev mode) checks
  nothing.
- tiny-auth is its own session authority and doesn't use `auth_mw`.
  It mounts `tiny_core::security::same_origin_mw` on its pages and the
  shared suite routes, for every unsafe request with or without a
  cookie: that covers signing in as well, so no other origin can make
  a browser redeem a link. Its REST API is not covered; it accepts
  bearer tokens only.
- One exception by design: `AuthClient::with_suite_writes("/attach/")`
  in tiny-files. The attachment forms (ADR 45) are posted from the
  other apps' record pages, so those routes also accept an `Origin`
  that is exactly the public origin of an app in the registry
  (`TINY_<ID>_PUBLIC_URL`), which is the list tiny-files already uses
  for `return_to`. Another host on the cookie domain doesn't pass.

**An invitation carries its role**

- `magic_tokens.role` (tiny-auth migration 0007, `NOT NULL DEFAULT
  'member'`): invitations from before the migration, and sign-in
  links, read `member`. Accepting an invitation creates the account
  with the stored role; the role of an existing account is never
  changed by a link.
- `POST /api/v1/admin/invites` takes an optional `role`; the invite
  form on `/admin` has a role picker with `member` preselected. Both
  go through `service::invite`, which refuses an unknown role
  (`role-invalid`), an existing account (`invite-user-exists`) and a
  role above the inviter's own (403).
- Who may invite is unchanged: admins, by session; the stack secret
  still isn't accepted (ADR 24). `service::grantable_roles` gives the
  inviter's own role and those below it, which for an admin is all
  three. It feeds the picker and the check, so the rule already holds
  should inviting ever be opened to others.
- Audit: `user.invited` (email, role, by) and `user.created` when the
  invitation is accepted.

**Link requests per client address**

- 20 sign-in link requests per client address per 15 minutes
  (`MAX_LINK_REQUESTS_PER_CLIENT`), counted in the web form and in
  `POST /api/v1/request-link` before the email is looked at, so every
  request counts whether or not the address has an account. Over the
  limit the form shows "too many sign-in links were requested from
  your network" and the API answers 429 with code
  `link-requests-throttled`. The refusal is the same for every email,
  so it says nothing about accounts, and it is said out loud because
  an office behind one address shares the limit and should know why
  no mail comes.
- The limit of 5 per email (ADR 22) stays as it was: silent, and only
  for addresses with an account, since only those get a token row.
- Neither limit touches `code_failures`, and a refused request issues
  no token and retires none: asking for links never stops someone's
  current link or code from working.
- The counters are one row per address in `link_request_clients`
  (migration 0008): rows of ended windows are deleted with each
  request, a request over the limit changes nothing, and at most
  10,000 addresses have a row. Past that, addresses without a row
  share one counter, so the table is bounded whatever addresses
  arrive.
- The client address is the socket peer. When the peer is loopback or
  a private address (the reverse proxy on the same machine or the
  stack's network), it is the last entry of `X-Forwarded-For`, the one
  that proxy wrote; a client connecting from a public address is
  counted by that address whatever it sends. IPv6 counts by /64.
  tiny-auth is served with connection info for this
  (`tiny_auth::into_service`).

## Considered

- **A CSRF token in every form.** Needs a token in each of the
  suite's forms and htmx requests and a place to keep it; the browser
  already states the origin of every state-changing request.
- **Accepting `Sec-Fetch-Site: none`.** It means "not started by a
  page" (typed address, bookmark), which never produces a POST from
  our pages. Refused.
- **Comparing `Origin` with the app's configured public URL.** An app
  doesn't know its own id or URL in the middleware; the host the
  browser asked for is in the request, and a page can't forge it.
- **Checking in dev mode too.** With auth off there is no session to
  protect, and dev mode only runs on loopback (ADR 24).
- **Keeping the per-address counters in memory.** Simpler, but a new
  field in tiny-auth's `AppState` breaks every test that builds one,
  across crates, and the counters would reset with each release.
- **Refusing silently, like the limit per email.** People who share an
  address would be told a link is on its way and get none.
- **An invitations table.** Invitations are magic tokens with purpose
  `invite` (ADR 17); one column does it.

## What didn't work

- **Same-origin for every route.** The first version of the check
  refused every cookie write that wasn't same-origin. That is what the
  review asked for, and it would have broken the attachments panel:
  its upload and remove forms are posted from the CRM's or the
  project app's pages to tiny-files (ADR 45), which is cross-origin by
  design. No test showed it, since tiny-files' attachment tests run
  with auth off; reading the forms' targets did. Hence
  `with_suite_writes`, and a test with a signed-in session.

## Consequences

- A script or tool that sent the session cookie with a write now gets
  403. It must send the same token as `Authorization: Bearer`, which
  every app has always accepted. Test clients send `Origin`.
- A reverse proxy that rewrites `Host` must pass `X-Forwarded-Host`
  (and `X-Forwarded-Proto`), as ADR 23 already asks for sign-in
  redirects; otherwise browsers that send no `Sec-Fetch-Site` are
  refused. The Caddy setup of ADR 27 does.
- The attachment forms depend on `TINY_<ID>_PUBLIC_URL` being right on
  tiny-files, as `return_to` already did.
- GET requests are not checked: a route that changes state on GET is
  not protected by this, nor is one app protected from a script
  injected into its own pages.
- Someone with many addresses can still use up the 5 requests of an
  email they know; the owner gets up to 5 mails per 15 minutes and can
  sign in with the newest. Wrong codes for someone else's email still
  block code sign-in for that email for an hour (ADR 22); the link
  keeps working.
- When tiny-auth is reached directly from a private network, a client
  there can pick its own `X-Forwarded-For` and so avoid the limit per
  address. The limit per email still holds.
- More than 10,000 client addresses within 15 minutes share one
  counter of 20: under such a flood new addresses may be refused.
- The REST contract grew: `InviteInput.role` (optional). The 400 for
  inviting an existing account now carries the code
  `invite-user-exists`.
