# 23. Single sign-on across hostnames: shared cookie domain, Secure by default, forwarded headers

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 17](0017-stack-auth.md)
- Amended by: [ADR 30](0030-internationalization.md)

## Context

ADR 17 assumed every app lives on one host with different ports, where
a host-only cookie set by tiny-auth reaches all apps. Behind a reverse
proxy each app gets its own subdomain (`crm.example.com`,
`auth.example.com`, …, ADR 27), and a host-only cookie from
`auth.example.com` never reaches `crm.example.com`: every app would
send the user back to sign in. Three more things broke behind a proxy:

- The cookie was only `Secure` if `TINY_COOKIE_SECURE=1` was set by
  hand, so an https deployment sent the session cookie without it by
  default.
- Apps built the "come back here" URL for the login redirect from the
  `Host` header and a hard-coded `http`, which is the proxy's internal
  view, not what the browser sees.
- The login form dropped an absolute `next` (another suite app's URL),
  so after signing in the user landed on tiny-auth instead of the app
  they came from.

## Decision

- **`TINY_COOKIE_DOMAIN`** (tiny-auth): when set, the session cookie
  gets `Domain=<value>` and is sent to every subdomain. The value is
  normalized (trimmed, leading dot dropped, lowercased), and tiny-auth
  refuses to start if its own public host isn't inside that domain:
  a cookie the browser would reject is a startup error, not a silent
  sign-in loop. The same domain scopes the `tiny_lang` cookie that
  every app sets from the language switch (ADR 30), so production sets
  `TINY_COOKIE_DOMAIN` on every app, not only tiny-auth
  (`deploy/compose.prod.yml`).
- **`Secure` follows the public URL.** The cookie is `Secure` when
  `TINY_AUTH_PUBLIC_URL` is https; `TINY_COOKIE_SECURE=1|0` overrides
  it either way. `HttpOnly` and `SameSite=Lax` stay.
- **Forwarded headers for the return URL.** The auth middleware builds
  `next` from `X-Forwarded-Proto` (only `https` or `http` are accepted)
  and `X-Forwarded-Host`, falling back to `Host` and `http`. The result
  still has to pass `sanitize_next` (exact origin match against the
  suite's public URLs, ADR 22), so a forged header can't create an open
  redirect.
- **The login form keeps a suite `next`.** The form uses the same
  `sanitize_next` as redeem, so an absolute URL of a suite app survives
  the round trip.

## Considered

- **A token hand-off**, so apps on unrelated domains could share a
  session: not needed.

## Consequences

- One sign-in covers all apps under one parent domain. Apps on
  unrelated domains still can't share a session.
- Every subdomain of the cookie domain receives the session cookie.
  Don't host untrusted content on other subdomains of that domain, or
  pick a dedicated domain for the suite.
- `X-Forwarded-*` are trusted for building the redirect target only.
  The proxy must set them (Caddy does); nothing security-relevant
  depends on them beyond that, because of the origin allow-list.

## History

- 2026-12-19: accepted.
- 2026-12-19 (ADR 30): `TINY_COOKIE_DOMAIN` also scopes the language
  cookie, so it is set on every app.
