# 11. App picker lists only available apps

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 97](0097-switching-apps-off.md) (admins switch apps off)

## Context

Users may deploy only a subset of suite apps (e.g. CRM without
Projects) — planned as explicit "enable select apps" config later. Even
today, an app can be absent or down. The app picker (ADR 8) originally
listed every app in the registry unconditionally, linking to dead URLs
for absent apps. Field-level degradation (ADR 6) already treated
"not deployed" exactly like "down" (unreachable → hidden), but the
picker had no availability check at all.

## Decision

- `tiny_core::availability::is_available(url)` — a shared, cached
  health checker (GET `{url}/api/v1/health`, 1s timeout, results
  cached per URL for 5s). "Not deployed" and "down" are the same
  signal: unreachable.
- The picker (`tiny_ui::app_picker`) lists **only available apps**;
  the current app is always listed and never health-checked (it is
  serving the request by definition — this also avoids false
  negatives when an app's public URL differs from its bind address).
- When explicit app-enablement config lands later, it filters the
  registry *in addition to* this availability check — the two
  mechanisms compose; availability stays the runtime truth.

## Consequences

- A deployment with only some apps enabled shows a clean picker with
  just those apps; no dead links, no config needed today.
- Picker latency on open: instant for refused connections (the common
  not-deployed case); at most one 1s timeout per unreachable app per
  5s cache window for hung apps.
- Availability is eventually consistent (5s TTL) — an app that just
  came up appears within one window; one that just died disappears
  within one window.
