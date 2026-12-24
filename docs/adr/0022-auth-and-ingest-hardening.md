# 22. Auth and ingest hardening: bounded code guessing, POST redeem, exact redirect origins, no credential spread

- Status: accepted
- Date: 2026-12-18
- Amends: [ADR 14](0014-docker-compose-deployment.md), [ADR 17](0017-stack-auth.md), [ADR 18](0018-order-sources.md)
- Amended by: [ADR 68](0068-secrets-tokens-and-who-may-use-them.md)

## Context

A security review of the stack auth (ADR 17), order sources (ADR 18)
and the compose setup (ADR 14) found these gaps:

1. **6-digit codes could be brute-forced.** There was no attempt limit
   and no rate limit, and every new link request added another valid
   code for the same email, multiplying an attacker's odds.
2. **Open redirect.** `sanitize_next` matched allowed origins by string
   prefix (`http://127.0.0.1:3000.evil.com` passed), and the web redeem
   accepted `/\evil.com`, which browsers treat like `//evil.com`.
3. **Account enumeration in the web UI.** The notice after a link
   request named the email for known accounts only, and sending real
   mail made known emails measurably slower to answer.
4. **Credentials in production logs.** Bootstrap logged the admin's
   sign-in mail (link and code) in SMTP mode.
5. **Opening a magic link signed you in.** Mail security scanners fetch
   links in incoming mail and burned the single-use token, and a
   crafted link could sign a victim into the attacker's account.
6. **A public master key.** Compose fell back to the placeholder stack
   secret, which passes every app's auth check and acts as operator on
   tiny-auth, and published all ports on every host interface.
7. **Ingest tokens spread, and sources could read internal URLs.** Every
   REST and MCP source listing returned the ingest token (so it landed
   in agent transcripts), and sync errors echoed the response body of
   whatever URL a source pointed at.
8. **Unbounded session cache.** Every unique bearer value, garbage
   included, got a cache entry and a call to tiny-auth.
9. Secrets were compared with `==`; two concurrent redeems could both
   use one token; expired sessions were never deleted.

## Decision

- **Bounded code guessing** (tiny-auth migration 0002):
  - each magic token counts wrong code guesses for its email; at
    `MAX_ATTEMPTS_PER_TOKEN` (5) its code stops working (the link
    keeps working);
  - wrong guesses are also recorded per email; past
    `MAX_CODE_FAILURES` (10) within 60 minutes, code sign-in for that
    email is refused with "too many wrong codes";
  - a new request retires the email's older unused tokens of the same
    purpose, so only one code is guessable at a time;
  - link requests are capped at `MAX_LINK_REQUESTS` (5) per email per
    15 minutes; requests over the cap send nothing and get the same
    response as any other (anti-enumeration).
- **Exact redirect origins**: `tiny_core::security` parses `next` and
  compares scheme, host and port exactly with tiny-auth's and the
  suite apps' public URLs; URLs with userinfo are rejected. Relative
  paths must start with one `/` and contain no backslashes or control
  characters. The web redeem's `next` override goes through the same
  check and otherwise falls back to the `next` stored with the link.
- **No enumeration in the web UI**: one notice text for known and
  unknown emails. With real SMTP, login mails are sent in the
  background, so the response time doesn't reveal whether the account
  exists (delivery failures are logged).
- **Bootstrap logs the sign-in mail only in dev mode.** With SMTP it
  logs only that the link was sent.
- **Redeem by POST**: `GET /redeem?token=…` renders a confirm page
  with a "Sign in" button that POSTs the token to `/redeem`. The link
  format in mails is unchanged.
- **No public master key**: every binary refuses to start when
  `TINY_STACK_SECRET` is the compose placeholder
  (`dev-stack-secret-change-me`) unless `TINY_DEV=1`. Compose publishes
  ports on `127.0.0.1` only.
- **Ingest tokens are returned once**: `OrderSource.ingest_token` is
  `Option`, filled only in the create response (like an API key).
  List, get, update and the MCP `list_sources` tool omit it. The web
  sources page still shows it to signed-in users.
- **Sync doesn't echo responses**: fetches don't follow redirects;
  error bodies and decode details are logged server-side, and the sync
  report carries only the status code or "response is not a JSON
  array of orders".
- **Bounded session cache**: bearer values that aren't shaped like our
  tokens (64 lowercase hex characters) are rejected without a call or a
  cache entry; the cache holds at most 10,000 entries (expired ones are
  dropped first, then the cache is cleared).
- **Small fixes**: constant-time comparison (`ct_eq`) for the stack
  secret and ingest tokens; `mark_token_used` only succeeds on an
  unused token (`UPDATE … WHERE used_at IS NULL`), so a concurrent
  second redeem fails; expired sessions are deleted opportunistically.

## Considered

- **IP-based rate limiting in tiny-auth**: belongs at the edge (CDN or
  reverse proxy) in front of tiny-auth.
- **Blocking private address ranges for fetch sources**: would break
  the compose demo (`http://mock-external:9000`); left to deployment
  network policy.

## Consequences

- Guessing a code is bounded to about 10 guesses per email per hour
  against one live code.
- Signing in by link takes one extra click.
- A user who requests two links can only use the newest one.
- The REST contract changed: `ingest_token` is absent outside the
  create response. API clients that read it from list/get must store
  it at creation. Token rotation is still a follow-up (ADR 18).
- A source can still be aimed at internal addresses; it just can't
  read them back.
- Compose without a `.env` now needs `TINY_DEV=1` (as the local demo
  already did for dev mail) or a real `TINY_STACK_SECRET`.
- Not covered here and still open from the review: single sign-on
  across hostnames (host-only cookie, `http://` in `next`), passing
  user identity and roles to apps, user offboarding, `TINY_DEV`
  allowed on non-loopback binds, and order provenance per source.
