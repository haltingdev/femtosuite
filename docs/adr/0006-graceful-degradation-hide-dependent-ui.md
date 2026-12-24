# 6. Graceful degradation: hide dependent UI, preserve links

- Status: accepted
- Date: 2026-12-18

## Context

When one app is down, the other app's UI must not show empty pickers,
blank columns, or warning clutter — and must not stall on timeouts.
Editing a record while its peer is down must never silently destroy
link data.

## Decision

- Each app's link wrapper (`CrmLink`, `ProjectsLink`) exposes
  `is_available()`: a health check against the peer's
  `/api/v1/health`, **cached for 5 seconds** (one fast failed check per
  cache window, not a timeout per page render).
- The web UI **hides** dependent UI when the peer is down:
  - tiny-projects hides CRM columns (all task tables) and CRM pickers
    (create/edit forms) when tiny-crm is down.
  - tiny-crm hides the "Linked tasks" section when tiny-projects is
    down.
- **Link preservation**: edit forms rendered while the peer is down
  include hidden inputs carrying the existing link ids, so saving
  never clears them. (Pickers absent from a POST would otherwise
  parse as "no link".)
- When the peer returns, the UI reappears within one cache window.

## Consequences

- A down peer costs ~1ms per page (connection refused) instead of 2s
  timeouts; hung peers cost one timeout per 5s window.
- Users see a clean, smaller UI rather than broken-looking empty
  fields; no warning banners to dismiss.
- Availability is eventually consistent (5s TTL) — acceptable for a
  UI hint, not used for correctness decisions.
