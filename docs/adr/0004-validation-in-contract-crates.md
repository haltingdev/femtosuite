# 4. Validation lives in the contract crates

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 30](0030-internationalization.md) (error codes, no configuration)

## Context

The same entity can be created/updated through three interfaces — REST
API, web forms, MCP tools. Validation logic duplicated per interface
drifts apart (e.g. tiny-crm originally validated inline per interface).

## Decision

Input types (`Create*`, `Update*`) live in the `*-api` contract crate
and carry a `validate()` method. **All** interfaces call it: REST
handlers, web form handlers, MCP tools. Web-form-only concerns (e.g.
parsing a dollar string into cents) stay in the web layer; everything
else is validated by the contract type.

- `validate()` returns `ValidationError { code, args }`, not an English
  sentence. The code is stable and doubles as the translation key: the
  web UI translates it, and the REST API answers
  `{"error": "<English text>", "code": "<code>"}` (ADR 30).
- Each contract crate carries its own copy of `ValidationError`, so
  contracts still depend on nothing suite-specific.
- Contract crates don't read configuration (environment variables).
  Defaults that depend on the server, like a deal's default currency,
  are filled in by the server: an empty value in the contract means
  "the server's default".

## Consequences

- One validation rule changes in one place; all interfaces behave
  identically.
- Contract crates stay dependency-light (no server code), so clients —
  including a future mobile app — can reuse the same validation.
- Aligning an older app to this pattern is a mechanical refactor
  (move inline checks into `validate()`).

## History

- 2026-12-18: accepted; `validate()` returned English sentences.
- 2026-12-19 (ADR 30): errors became codes so the UI can translate
  them. Contracts stopped reading configuration; the server fills in
  its defaults.
