# 19. Dev toolbar: suite-wide dev-mode indicator with the latest sign-in link

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 21](0021-explicit-dev-mode.md) (activation)

## Context

Local development pain points: (1) it's not obvious at a glance that
a process runs with dev settings (auth disabled, dev-mail mode);
(2) getting a fresh magic sign-in link required knowing the login-page
dev-mode box or reading logs — and log links expire after 15 minutes
(ADR 17). A persistent, visible place for dev information and future
dev tools was needed.

## Decision

- **Dev toolbar**: a fixed bottom bar injected into every HTML page,
  implemented in **tiny-ui** (like the app picker) so all suite apps
  share one implementation and cannot drift.
- **Activation**: explicit opt-in per process via **`TINY_DEV=1`**
  (independent of auth state; compose stays off by default — the
  toolbar can display magic links, which are credentials).
- **Content**:
  - a "DEV MODE" badge + the app name (the indicator);
  - per-app **items** (links) passed at construction — currently the
    health endpoint (all apps), `/sources` (orders), `/admin` (auth);
  - an **extra-HTML slot** apps update at runtime via
    `DevToolbar::set_extra_html`. tiny-auth publishes the **latest
    dev-mode magic link + code** there (on every `request_link` in
    dev-mail mode, including the bootstrap link) and clears it when
    the link is redeemed.
- **Mechanism**: an axum middleware (`tiny_ui::dev_toolbar_mw`)
  injects the rendered bar before `</body>` on `text/html` responses
  only. JSON APIs, static assets, and HTMX partials (no `</body>`)
  pass through untouched; disabled toolbars cost one env check.
- **Safety**: the extra-HTML slot is raw HTML by design; user input
  embedded in it (the email) is HTML-escaped by the publisher
  (tiny-auth), covered by a regression test.

## Consequences

- Fresh sign-in links are always visible at the bottom of any
  tiny-auth page in dev mode — no log diving, no expiry surprise.
- Future dev tools (query console, seed-data buttons, feature flags)
  plug in as items or extra-HTML without touching app templates.
- The middleware buffers HTML response bodies (dev mode only);
  responses without `</body>` are passed through unmodified.
- `TINY_DEV=1` must be set per process; running only some apps with
  it yields a toolbar only on those apps' pages.
