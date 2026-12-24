# 52. The suite is licensed under the AGPL

- Status: accepted
- Date: 2026-12-21
- Applied by: [ADR 72](0072-public-repository.md) (`AGPL-3.0-only`; issues only, no outside code yet)

## Context

The market for paid small-business suites is crowded. Settled on
2026-12-21: the suite becomes open source under the GNU Affero General
Public License, version 3.

Today the repository is private and has no licence file, while
`Cargo.toml` still says `license = "MIT"`.

## Decision

- **AGPL version 3 for the whole workspace.** Whoever runs a modified
  version for others over a network has to offer them its source.
- **Every instance shows where its source is**: a link to the source of
  the running version, in every app.
- **The licence covers the code, not the name.** The name and logo are a
  separate question (ADR 53).

## Consequences

- MIT stays wrong in `Cargo.toml` until the change ships. Nothing is
  published before that.
- Dependencies, bundled fonts, styles and scripts have to be compatible
  with the AGPL and keep their notices.
- Selling a version under another licence needs the rights to all the
  code. Rules for outside contributions have to be settled before the
  first one is accepted.
- Paid hosting and support stay possible.

## Open

- "Version 3 only" or "version 3 or later" (`AGPL-3.0-only` or
  `AGPL-3.0-or-later`).
- Contributions: a contributor agreement, or a sign-off (DCO) only.
