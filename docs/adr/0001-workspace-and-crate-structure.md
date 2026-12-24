# 1. Workspace & per-app crate triplets

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 28](0028-shared-web-helpers-and-module-layout.md)

## Context

The suite is several small connected apps that must share
infrastructure (errors, config, db) and integrate with each other
through typed, compile-time-checked calls — including from a future
smartphone app.

## Decision

One Cargo workspace. Shared infrastructure lives in `tiny-core`
(errors, config, db, health shape); the design language lives in
`tiny-ui`. Every app is three crates:

- `tiny-<app>-api` — contract types only, plus `validate()` on inputs
  (see ADR 4). No server code.
- `tiny-<app>-client` — typed HTTP client for the REST API. Other apps
  and future mobile clients depend on this, never on hand-rolled JSON.
- `tiny-<app>` — the application: lib target (`app() -> Router`,
  `migrator()`, `spawn_ephemeral()` for in-process tests) + thin
  `main.rs` binary.

## Consequences

- Adding an app is mechanical: follow the triplet pattern (README
  "Adding the next app").
- Interop is compile-time-checked; contract changes break dependents at
  build time, not at runtime.
- The lib/bin split lets integration tests boot real servers on
  ephemeral ports.
