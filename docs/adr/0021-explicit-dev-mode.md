# 21. Explicit dev mode: TINY_DEV is the only dev indicator

- Status: accepted
- Date: 2026-12-18
- Amends: [ADR 17](0017-stack-auth.md), [ADR 19](0019-dev-toolbar.md)
- Amended by: [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md) (loopback-only bind), [ADR 30](0030-internationalization.md), [ADR 67](0067-file-contents-per-instance.md), [ADR 68](0068-secrets-tokens-and-who-may-use-them.md)

## Context

Dev behavior was previously **inferred from missing configuration**:
without `TINY_SMTP_HOST`, tiny-auth automatically entered "dev mode"
(mails logged + shown in the web UI / dev toolbar). That made dev
mode invisible and accidental — a misconfigured deployment would
silently leak sign-in links into pages and logs instead of failing
loudly. The dev toolbar (ADR 19) already used an explicit `TINY_DEV=1`
flag; the mail behavior should follow the same rule.

## Decision

**`TINY_DEV=1` is the single, explicit dev-mode switch.** Nothing
else implies dev behavior:

- **Mailer** (tiny-auth) has three explicit states:
  - `TINY_SMTP_HOST` set → **SMTP**: real delivery.
  - no SMTP **and** `TINY_DEV=1` → **Dev**: mails logged + returned
    for display (login-page box, admin page, dev-toolbar link slot).
  - neither → **Disabled**: `send()` fails with a clear error;
    startup warns loudly ("mail delivery is DISABLED…").
- All dev-mail display behaviors (login page box, admin invite box,
  dev-toolbar link publishing, startup hints) gate on
  `Mailer::is_dev()` — i.e. on `TINY_DEV=1` — never on SMTP absence.
- **Anti-enumeration preserved** (ADR 17): a delivery failure is
  logged loudly but the response is identical for known and unknown
  emails (`request_link` returns "no mail sent"); bootstrap logs an
  explicit error when the admin link can't be delivered.
- `TINY_DEV=1` **with** SMTP configured → real mail wins; no UI
  display of links (the toolbar still shows as an indicator, without
  the link slot).
- **Auth fail-closed at startup** (extends ADR 17's opt-in): app
  binaries (crm/projects/orders) run `tiny_auth_client::startup_auth_guard()`
  — without `TINY_AUTH_URL` they **refuse to start** unless
  `TINY_DEV=1` explicitly permits auth-off local dev. Embedded /
  in-process use (tests) keeps the lenient path but logs an
  error-level warning. tiny-auth itself is the authority and is
  exempt.
- **Compose**: a shared `x-dev-mode` anchor interpolates
  `TINY_DEV: ${TINY_DEV:-}` into every service, so the flag passes
  via `.env` (`echo TINY_DEV=1 > .env`), the shell
  (`TINY_DEV=1 docker compose up`), or a per-service override.
  Default is off.
- **Other dev tools** sit behind the same switch: the pseudo-locale
  (`TINY_PSEUDO_LOCALE=1`, ADR 30) only takes effect together with
  `TINY_DEV=1`. ADR 24 keeps dev mode on loopback binds.

## Consequences

- A deployment without SMTP and without `TINY_DEV` cannot deliver
  sign-in links — by design, and loudly (startup warning + error
  logs), instead of silently leaking links into pages.
- Local dev requires explicit flags: `TINY_DEV=1` (auth-off allowed,
  dev mail, toolbar; plus `TINY_ADMIN_EMAIL` for the bootstrap admin)
  or a full `TINY_AUTH_URL` + `TINY_STACK_SECRET` setup. Running an
  app binary with neither fails fast with a clear message instead of
  silently serving unprotected.

## History

- 2026-12-18: accepted.
- 2026-12-19 (ADR 24): with `TINY_DEV=1`, apps refuse a non-loopback
  bind unless `TINY_DEV_ALLOW_REMOTE=1`, because dev mode disables auth.
- 2026-12-19 (ADR 30): the pseudo-locale needs `TINY_DEV=1`, so the
  one dev switch also covers this tool.
