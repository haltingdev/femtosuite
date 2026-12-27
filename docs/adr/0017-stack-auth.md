# 17. Stack auth: dedicated tiny-auth app, magic links + codes, fail closed

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 21](0021-explicit-dev-mode.md) (dev-mail mode), [ADR 22](0022-auth-and-ingest-hardening.md), [ADR 23](0023-sso-across-hostnames.md), [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md) (the stack secret is no operator credential any more), [ADR 68](0068-secrets-tokens-and-who-may-use-them.md), [ADR 83](0083-device-passwords.md) and [ADR 92](0092-calendar-on-phones-caldav.md) (a password per device, for one purpose)

## Context

Each org/team/company runs their own isolated stack, so auth is per
stack — no shared/cross-stack auth for now. Requirements:

- Passwordless: magic links **and** 6-digit codes (codes must support
  macOS/iOS autofill via `autocomplete="one-time-code"`).
- Account creation beyond the initial admin is **invite-only**.
- One login must cover web UI, REST API, and MCP of every app in the
  stack, plus machine-to-machine inter-app calls.
- Unlike data interop (ADR 6), auth must **fail closed**: if the auth
  authority is down, requests are rejected, not served anonymously.

## Decision

- **Dedicated `tiny-auth` app** (port 3003, crate triplet
  `tiny-auth-api` / `tiny-auth-client` / `tiny-auth`) is the stack's
  auth authority. It owns users, sessions, and magic tokens
  (SQLite, like every app) and exposes:
  - REST: `POST /api/v1/request-link`, `POST /api/v1/redeem`,
    `GET /api/v1/session`, `POST /api/v1/logout`, admin:
    `GET /api/v1/admin/users`, `POST /api/v1/admin/invites`.
  - Web: `/login` (email form + code form), `/redeem?token=…`,
    `/logout`, `/admin` (user list + invite form).
  - `GET /api/v1/health` stays **open** — the app picker's
    availability checks (ADR 11) depend on it.
- **Initial admin** via `TINY_ADMIN_EMAIL`: on boot with an empty user
  table, the admin is created and sent a one-time magic link. SMTP via
  `TINY_SMTP_*`; without SMTP the mail is logged and shown in the web
  UI (dev mode) so local development needs no mail server.
- **Magic tokens**: random 32-byte hex token (URL) + 6-digit code,
  both stored as SHA-256 hashes, ~15 min expiry, single-use
  (`used_at`), purpose `login` | `invite`. Redeem by token OR
  email+code. Invite-purpose redeem creates a member user if none
  exists. Request-link responses are identical whether or not the
  email exists (no account enumeration).
  *Amended by ADR 22*: codes lock after 5 wrong guesses per token and
  10 per email per hour, a new request retires older codes, requests
  are capped at 5 per email per 15 minutes, and `GET /redeem` only
  shows a confirm page — the sign-in is a POST.
- **Session cookie `tiny_session`** (HttpOnly, SameSite=Lax, Path=/,
  ~30 days, `Secure` only when `TINY_COOKIE_SECURE=1`). Cookies ignore
  port, so one host-only cookie on localhost covers all app ports —
  this is how one login covers the whole stack. Raw tokens exist only
  in cookies/emails; the DB stores hashes.
- **Enforcement** via one axum middleware from `tiny-auth-client`
  mounted in every app (crm/projects/orders):
  - Open: `/api/v1/health`, `/static/*`.
  - Machine-to-machine: `Authorization: Bearer <TINY_STACK_SECRET>`
    (same value on all apps in the stack; inter-app client wrappers
    apply it automatically from env).
  - Otherwise: validate the cookie/bearer token against tiny-auth's
    `GET /api/v1/session` with a short cache (positive ~60 s,
    negative ~5 s). **Fail closed** on unreachable auth.
  - Failures: 401 JSON for `/api/*` and `/mcp`; redirect browsers to
    `{TINY_AUTH_PUBLIC_URL}/login?next=<full-url>` (next validated
    against relative paths + suite app public URLs; *amended by ADR 22*:
    origins are compared exactly — scheme, host, port — not by
    prefix).
- **Opt-in per process**: without `TINY_AUTH_URL` the middleware is
  disabled with a loud warning (local dev without the auth app).
- **Roles**: `admin` (user management, invites) and `member`
  (ADR 37 adds `guest`). The
  stack secret acts as an operator credential for admin API routes.
  *Superseded by ADR 24*: the admin API accepts sessions only; apps get
  the caller's identity and role, and admins can change roles, revoke
  sessions and remove users. *Amended by ADR 23*: the cookie can be
  shared across subdomains and is `Secure` when the public URL is https.

## Consequences

- One login covers web + API + MCP across all apps; a future
  smartphone app uses the same session token as a bearer token.
- Auth is a hard dependency at runtime: if tiny-auth is down, users
  cannot use the apps (by design). Health checks and M2M calls with
  the stack secret keep working.
- The positive validation cache (60 s) means a just-logged-out session
  can still pass for up to a minute on apps that already validated it.
- Follow-ups: TLS for SMTP, `X-Forwarded-Proto` for next-URL building,
  per-user app entitlements (selective app enablement) can build on
  the session's user identity.
