# 73. More of fundament: drain on shutdown, logging, environment, upload staging; SMTP stays ours

- Status: accepted
- Date: 2026-12-25
- Extends: [ADR 72](0072-public-repository.md)
- Amends: [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md), [ADR 27](0027-production-on-a-vps.md), [ADR 59](0059-sign-in-hardening.md), [ADR 70](0070-job-leases.md)
- Plan: [instance-readiness.md](../plans/instance-readiness.md), item 2

## Context

ADR 72 took from fundament (v0.7.0) what does the same job as code of
ours without changing what an instance does, and left five pieces for
later because each of them does change something an operator can
notice: serving with a drain on shutdown, logging, reading the
environment, SMTP sending and upload staging. The apps had no graceful
shutdown at all: no signal handler, so a container ignored SIGTERM and
was killed after Docker's ten seconds, requests and all.

## Decision

Four pieces are taken, one is not.

### 1. Serving with a drain on shutdown (taken)

Every app serves through `tiny_core::serve::serve`, a thin layer over
`fundament_core::serve`. On SIGTERM or Ctrl-C an app

1. answers `/api/v1/health` with **503** and
   `{"status": "draining", "app": …}` at once (healthy it still answers
   200 and `{"status": "ok", "app": …}`);
2. keeps serving for `TINY_SHUTDOWN_DELAY_SECS` (default 5; 0 with
   `TINY_DEV=1`, where nothing watches the health check), so a proxy
   can move traffic away;
3. stops accepting, lets requests in flight finish and closes idle
   connections, for at most `TINY_SHUTDOWN_GRACE_SECS` (default 15);
4. waits up to 5 s for a mail that is being sent (tiny-auth's sign-in
   mail, a round of tiny-crm's outbox), then gives back every job lease
   the process holds (ADR 70) and takes no new one.

The server tells handlers the peer address itself, so
`tiny_auth::into_service` (ADR 59) is gone; a test checks that the
sign-in limit still counts by client address.

The health check learns about the shutdown from the request (an
extension the server adds), not from a global: several apps in one
process each have their own state, and an app served any other way
(tests) is simply never draining.

### 2. Logging (taken)

`tiny_core::telemetry::init_tracing()` installs fundament's subscriber.
fundament's lines don't show their target, and "audit" was a target. So
every event logged to a named target now says so in a field as well:
`log="audit"` on audit events (ADR 24), `log="mail"` on the mail
poller's. The targets stay, for `RUST_LOG` filters such as
`RUST_LOG=warn,audit=info`. A test (`crates/tiny-core/tests/log_fields.rs`)
fails when an event has a target without the field.

### 3. Environment (taken)

`tiny_core::config` reads through `fundament_core::config::Env`:
`get`, `env_or`, `service_url`, `parse_or`. **An empty variable counts
as unset.** Callers keep passing the full name (`"TINY_DB"`) rather
than a prefix plus a short name, so a variable is found by searching
for it.

Switches stay ours (`config::flag`, `config::dev_mode`): only `1` turns
one on. fundament's `Env::flag` also accepts `true`, `yes` and `on`;
`TINY_DEV` turns sign-in off, and nothing but the documented value may
do that.

### 4. SMTP from fundament-mail (not taken)

fundament-mail 0.7.0 builds lettre with the `ring` crypto provider and
the bundled Mozilla roots. Cargo adds features up across a build, so
with it rustls would have both `ring` and `aws-lc-rs` switched on, and
then rustls refuses to pick a default provider by itself: tiny-mail's
IMAP connection (`ClientConfig::with_platform_verifier()`) would panic
on its first TLS handshake unless every binary installed a provider at
start. No test of ours makes a real TLS connection, so nothing would
catch a binary that forgot. lettre itself would have kept aws-lc-rs and
the platform's roots, but the trap for everything else outweighs
sharing some two hundred lines.

On top of that come the differences that were known before: a login
over `tls=none` to a remote host is refused, a numeric host no longer
counts as stack-local, and other replies count as a refused login.

Nothing about sending mail changes. In particular a mailbox is still
marked "needs reconnect" exactly as before: when the text of the SMTP
error contains `535` or `authentication` (any case).

### 5. Upload staging (taken, without the sniffing)

tiny-files stages uploads with `fundament_files::upload::stage`. It
does what our loop did and creates the temporary file readable by the
process's user only (0600).

The content type is still sniffed by tiny-files. fundament's `sniff`
gives the same types for our tests, but it names HTML and XML
`text/plain` where ours says `text/html` and `text/xml`, and it builds
on an older `infer` that knows fewer formats. That would change the
type shown for files. Neither is a safety matter: tiny-files never
renders either (attachment, `nosniff`, a sandboxing CSP).

## What an operator can notice

**Stopping and updating**

- An app reacts to SIGTERM. With the defaults a stop takes about 5 s,
  up to 25 s with slow requests or mail; before, it took Docker's 10 s
  and cut everything off. The production overlay sets
  `stop_grace_period: 30s`. Whoever stops the apps another way must
  allow as long, or set the two variables.
- `/api/v1/health` answers 503 with `status: "draining"` during a stop.
  Each such answer also shows up as an `ERROR … response failed …
  503` line from the request trace; that is the drain, not a fault.
- A job lease of a stopping process is free at once, not after up to
  60 s.
- The apps speak HTTP/1.1 only, as before, and fundament's server
  offers nothing else. New: a connection that sends no complete request
  head within 130 s is closed, idle keep-alive connections included.
- A request that runs longer than the grace period (a very large
  download, an open MCP stream) is cut at its end.

**Logs**

- Lines no longer show the module or target they come from
  (`INFO tiny_crm: …` is now `INFO …`). Audit lines are found by
  `log="audit"` (was: `audit:` after the level), the mail poller's by
  `log="mail"`.
- Colour codes are written only to a terminal; container logs are
  plain text.
- `TINY_LOG_FORMAT=json` writes one JSON object per line. `RUST_LOG`
  works as before (default `info`).

**Empty variables**

Before, these used an empty value as it was; now empty means the
default:

| Variable | Empty now means |
|---|---|
| `TINY_DB` | the app's default file (`sqlite:tiny-<app>.db`) |
| `TINY_ADDR` | the app's default loopback address |
| `TINY_CRM_URL`, `TINY_PROJECTS_URL`, `TINY_ORDERS_URL`, `TINY_WIKI_URL`, `TINY_FILES_URL`, `TINY_TIME_URL` | the peer's default `http://127.0.0.1:<port>` |
| `TINY_AUTH_URL` | unchanged for sign-in (empty was already unset); the app picker's link now falls back to the default instead of an empty link |
| `TINY_<APP>_PUBLIC_URL` (all seven, `TINY_AUTH_PUBLIC_URL` and `TINY_CRM_PUBLIC_URL` among them) | the app's `TINY_<APP>_URL`, or its default |
| `TINY_SMTP_FROM` | `tiny-auth@localhost` |
| `TINY_SMTP_USER`, `TINY_SMTP_PASS` | no login, unless both are set (before: both present but empty meant a login with an empty user and password) |
| `TINY_MAIL_DIR` | `mail` |
| `TINY_INVOICE_TZ` | `Europe/Berlin` for invoice dates (before: an error line and UTC) |
| `TINY_TZ` | skipped silently (before: a warning, then skipped) |
| `TINY_BREVO_URL` (dev mode only) | the real API address |

A value of only spaces is not empty and is used as before.
`TINY_SESSION_TTL_DAYS`, `TINY_TOKEN_TTL_MINUTES` and
`TINY_INVITE_TTL_HOURS` fall back to their defaults for an unreadable
value as before, and now say so in a warning. Every other variable
already treated empty as unset.

**Uploads**

- Staged uploads are named `upload-<uuid>` (was `tiny-files-<token>`)
  and are readable by the app's user only.

## Considered

- **Stopping jobs before the leases are given back:** would need a stop
  signal through every job loop. The jobs end with the process a moment
  later and must be safe to cut anyway (ADR 70).
- **Closing the database pools at the end:** a job that is still
  running would log errors on its way out, and SQLite recovers its
  write-ahead log on the next open.
- **Keeping the module in log lines with a formatter of our own:** then
  the subscriber would not be fundament's, and the piece would not be
  taken at all.
- **Short names with a `TINY` prefix** (`Env::prefixed("TINY").get("DB")`):
  the full name in the code is worth more than the saved prefix.
- **Installing aws-lc-rs as the default provider in every binary** to
  make room for fundament-mail: see 4. It becomes easy once
  fundament-mail leaves the provider and the roots to its user.

## Consequences

- `fundament-files` joins the build (seven more crates, for
  encryption we don't use).
- A new named log target needs its `log` field; the test says so.
- A new background job that sends mail or must not be cut takes
  `tiny_core::serve::busy()` for that stretch; one that holds a lease
  needs nothing.
- What the hosting platform sees changes (the health check's 503 and
  `draining`, how long a stop takes, the log format): it has to be told
  before this is released.
- SMTP remains code of ours with a looser rule for "needs reconnect"
  than fundament's (a refused recipient whose reply mentions
  "authentication" pauses the mailbox). Tightening it is a change of
  its own.
