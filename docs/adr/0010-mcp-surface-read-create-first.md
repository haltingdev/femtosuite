# 10. MCP surface: read/create first, update/delete later

- Status: accepted
- Date: 2026-12-18

## Context

Each app exposes an MCP endpoint (rmcp, streamable HTTP at `/mcp`) so
AI assistants can work with suite data. The first CRUD round prioritized
the web UI and REST API.

## Decision

MCP servers expose **read and create tools** now (list/get/create +
interop tools like `list_linked_tasks`). **Update/delete MCP tools are
a deliberate follow-up** — the REST API and client crates already have
full PUT/DELETE, so MCP mutations can be added mechanically later
following the same contract types and `validate()` pattern (ADR 4).

## Consequences

- AI assistants can inspect and create data today; mutations go through
  the REST API or web UI until the follow-up lands.
- When added, MCP update/delete tools reuse the contract crates'
  `Update*` types — no new validation logic.
- Tracked in the README roadmap ("MCP update/delete tools").
