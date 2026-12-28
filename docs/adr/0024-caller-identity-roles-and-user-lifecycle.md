# 24. Caller identity in apps, admin-only configuration, audit log, user lifecycle

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 17](0017-stack-auth.md), [ADR 18](0018-order-sources.md), [ADR 21](0021-explicit-dev-mode.md)
- Amended by: [ADR 30](0030-internationalization.md), [ADR 32](0032-email-tickets.md), [ADR 37](0037-groups-capabilities-guests.md), [ADR 51](0051-org-settings-and-app-settings.md), [ADR 73](0073-more-of-fundament.md)

## Context

After ADR 17 the apps knew *that* a request was authenticated, not
*who* made it. Consequences found in review:

- Any signed-in member could create, edit or delete order sources,
  including their ingest tokens and fetch credentials, which is
  operator configuration.
- The stack secret, meant for machine-to-machine calls between apps,
  also passed tiny-auth's admin checks. Anyone holding it (every app's
  environment) could create users and invites.
- Nothing recorded who changed what.
- Users could be invited but not demoted, signed out or removed, so a
  departing colleague kept access until their sessions expired, and
  an invite lasted only as long as a sign-in link (15 minutes).
- Dev mode (ADR 21) disables auth; nothing stopped it from running on
  a public interface.

## Decision

- **`Caller` in every request.** The auth middleware
  (`tiny-auth-client`) puts a `Caller` into the request extensions:
  `User(User)` for a session, `Stack` for the stack secret,
  `AuthDisabled` when auth is off (dev). `tiny_auth_client::require_admin`
  allows admins (and `AuthDisabled`) and answers 403 for members and
  for `Stack`; a missing caller is 401.
- **Display preferences travel with the caller** (ADR 30). Users carry
  an optional `locale` and `time_zone`. The session response includes
  them, so every app's auth middleware gets them with the caller at no
  extra cost and passes them on as internal headers
  (`x-tiny-user-locale`, `x-tiny-user-tz`). The middleware strips
  client-sent copies first: only the validated session may set them.
- **Admin-only configuration.** In tiny-orders, everything on order
  sources (list page, create, edit, delete, manual sync, REST create /
  update / delete) requires an admin. Reading orders and invoices stays
  open to members. ADR 37 adds a `guest` role and turns admin-only
  checks into capabilities that admins can grant to groups.
- **The stack secret is not an admin credential.** tiny-auth's admin
  API accepts sessions only. Machine calls between apps don't need to
  manage users.
- **The stack secret may read the user directory.** tiny-auth's
  `GET /api/v1/users` (id, email, name, no roles) accepts the stack
  secret as well as an admin session, for background jobs in other
  apps (ADR 32). The admin endpoints still refuse it.
- **Own settings need the own session.** `PUT /api/v1/me/locale` lets a
  signed-in user change their own language. The suite's language
  switch uses it; it isn't an admin action and doesn't accept the stack
  secret.
- **Third-party credentials are encrypted** (ADR 32). Mailbox
  passwords, OAuth client secrets and refresh tokens are admin-only
  configuration like order sources, but they are secrets of
  third-party accounts:
  - encrypted at rest with ChaCha20-Poly1305 under
    `TINY_CRM_SECRET_KEY` (at least 32 characters; the key is derived
    with SHA-256);
  - each value is bound to its row and field (associated data), so a
    ciphertext can't be copied to another mailbox;
  - write-only: the UI and API only show `has_*` flags; a blank form
    field keeps the stored value;
  - without the key no secret can be saved, and tiny-crm refuses to
    start when stored secrets exist and the key is missing or wrong.
- **Roles meet data.** Mailboxes can limit who sees their tickets
  (`everyone` or `members`). Admins still see everything; the stack
  secret still sees all data (no other app reads tickets yet). The rule
  lives in one SQL helper, not in handlers (ADR 32). Before this, a
  role only gated configuration.
- **Audit log.** The middleware logs every non-read request
  (`POST/PUT/PATCH/DELETE`) as `tracing` target `audit`, event
  `request.write`, with caller, method, path and status. tiny-auth logs
  `user.role_changed`, `user.removed` and `user.sessions_revoked`.
  tiny-crm logs `mailbox.created`, `mailbox.updated`,
  `mailbox.deleted`, `mailbox.secret_changed`,
  `mailbox.secret_cleared`, `mailbox.members_changed`,
  `mailbox.oauth_connected`, `mailbox.login_failed`, `mailbox.tested`,
  `ticket.created_from_mail`, `ticket.mail_received`,
  `contact.created_from_mail`, `message.queued`, `message.sent`,
  `message.send_failed` and `message.retried` (ADR 32).
- **User lifecycle** (tiny-auth admin page and API):
  - change a user's role: `PUT /api/v1/admin/users/{id}`;
  - sign a user out everywhere:
    `POST /api/v1/admin/users/{id}/revoke-sessions`;
  - remove a user: `DELETE /api/v1/admin/users/{id}` (sessions and
    unused tokens go with them, in one transaction);
  - the last admin can't be demoted or removed;
  - the admin page hides these actions on your own row.
- **Invites last longer.** Invite links are valid for
  `TINY_INVITE_TTL_HOURS` (default 72); sign-in links keep
  `TINY_TOKEN_TTL_MINUTES` (default 15).
- **Dev mode stays on loopback.** With `TINY_DEV=1`, each app refuses
  to start on a non-loopback `TINY_ADDR` unless
  `TINY_DEV_ALLOW_REMOTE=1`. Compose sets that, because the containers
  bind `0.0.0.0` but publish only on the host's `127.0.0.1` (ADR 22).
  `scripts/dev.sh --phone` sets it for tiny-auth alone (2026-12-28), to
  try the apps on a phone in the same network: the other apps then run
  without dev mode, and the script says who can sign in meanwhile.

## Considered

- **Hashing mailbox passwords**: they are needed in clear to log in to
  the provider, so they are encrypted instead
  ([email-tickets plan](../plans/email-tickets.md)).

## Consequences

- Apps cache sessions for up to 60 s (ADR 17). A role change or
  revocation takes effect in the apps within that window, in tiny-auth
  immediately.
- Audit events go to the normal log stream. Keeping them is the
  operator's job (log shipping is on the backlog).
- Role checks live in each app's handlers. A new admin-only feature
  must call `require_admin`; the tests in `ingest_auth.rs` show the
  expected 403 matrix.

## History

- 2026-12-19: accepted.
- 2026-12-19 (ADR 30): users got a saved locale and time zone, passed
  to apps with the caller; `PUT /api/v1/me/locale` added.
- 2026-12-19 (ADR 32): mailbox credentials encrypted at rest; per-mailbox
  ticket visibility, the first role rule on data; the stack secret may
  read the user directory, because background mail fetching has no
  session; mailbox and message audit events.
