# 68. Secrets, tokens and who may use them

- Status: accepted
- Date: 2026-12-24
- Amends: [ADR 17](0017-stack-auth.md), [ADR 18](0018-order-sources.md), [ADR 21](0021-explicit-dev-mode.md), [ADR 22](0022-auth-and-ingest-hardening.md), [ADR 32](0032-email-tickets.md), [ADR 34](0034-tiny-wiki.md), [ADR 59](0059-sign-in-hardening.md)

## Context

The review of 2026-12-21 left these open:

- `AuthClient::from_env()` returned a client with auth **off** when
  `TINY_AUTH_URL` was missing. Only a separate check in each `main.rs`
  kept such an app from starting; a new binary that forgets it would be
  open to everyone.
- The stack secret was accepted on every public address, had no minimum
  length and could only be changed by stopping the whole suite.
- Anyone who knew a person's email could use up their five sign-in link
  requests, and each request ended the link before it.
- Everyone signed in could start an order sync. Changing a source's
  address kept the stored token, so whoever may edit sources could have
  it sent to a server of their own. An ingest token could not be
  replaced.
- Wiki share tokens were stored as they are and listed to guests: every
  copy of the database held working public links.
- A mail to one mailbox joined a conversation of another when it named
  one of its message ids, whoever sent it.

## Decision

**Auth client.** Without `TINY_AUTH_URL` the client is off only with
`TINY_DEV=1`. Otherwise it is *closed*: nobody is signed in and nothing
passes. Tests that want no auth ask for `AuthClient::disabled()`.

**Stack secret**

- At least 32 characters outside dev mode; the apps refuse to start
  with less, as they do with the public placeholder.
- **Not from outside.** A request that came through a reverse proxy
  (`X-Forwarded-For`, `-Host`, `-Proto` or `Forwarded`) is never a stack
  call, even with the right secret. The audit log gets
  `stack_secret.refused_from_outside`. Apps therefore call each other at
  their internal addresses (`TINY_<APP>_URL`), as compose sets them up.
- **Rotation**: `TINY_STACK_SECRET_PREVIOUS` is a second secret that is
  accepted but never sent. Changing the secret without failed calls
  between apps takes three restarts: the new one as `_PREVIOUS`
  everywhere; then swap the two; then remove the old one. When all apps
  restart together, the last two are enough.
- **No scope per app** (decided 2026-12-24). It would need a secret per
  pair of apps or signed tokens, and the plan runs all apps of an org in
  one process ([instance-readiness](../plans/instance-readiness.md),
  H2), which would hold every app's secret anyway.

**Sign-in link requests.** The five requests in 15 minutes count per
email *and* client address. One email gets at most 20 mails in that time
whoever asks. A request from another address no longer ends the link a
person is waiting for; only the older six-digit codes stop working, so
there is still one code to guess at a time.

**Order sources (tiny-orders)**

- Syncing, over REST, MCP and the pages, needs `orders.sources.manage`,
  as setting up a source does. Other apps may still do it.
- The stored fetch token belongs to the server it was entered for: when
  scheme, host or port of the address change without a new token, it is
  cleared.
- `POST /api/v1/sources/{id}/rotate-token`, or the button on the page,
  makes a new ingest token. The old one stops working at once.

**Wiki share links.** The database keeps the token's SHA-256. The link
is shown once, when it is made. Links from before keep working: their
tokens are hashed at the next start. The list of a page's links is for
members, not guests.

**Mail threading.** Within a mailbox nothing changes. A mail joins a
ticket of **another** mailbox only when its sender is the requester,
already takes part in it, or belongs to the team. Otherwise it starts a
ticket, or waits in triage, where it arrived.

## Consequences

- A stack secret shorter than 32 characters must be replaced before
  updating.
- A deployment whose apps reach each other through the public addresses
  stops working; it must use the internal ones.
- Scripts that used the stack secret from outside need a person's token.
- 20 requests from different addresses can still keep one email without
  a mail for up to 15 minutes. Counting without that bound would let
  anyone fill a person's inbox.
- A lost share link can't be looked up any more: revoke it and make a
  new one. After going back to the release before, share links answer
  404 until the newer version runs again.
