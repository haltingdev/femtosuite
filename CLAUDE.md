# Tiny

- A suite of small Rust apps in one Cargo workspace: axum, sqlx with
  SQLite, Askama and HTMX. Start with [README.md](README.md); decisions
  are in [docs/adr/](docs/adr/README.md), larger changes start as a plan in
  [docs/plans/](docs/plans/README.md), open work is in
  [docs/BACKLOG.md](docs/BACKLOG.md).
- A settled decision gets an ADR in the same change; keep the ADR index,
  the README and the backlog current.
- Before you call work done, run `scripts/ci.sh` (or the steps that fit:
  `fmt clippy test`; `deny unused` after touching dependencies; `compose`,
  `editor`) and fix what it finds. Don't skip the git hooks, and silence a
  lint only with `#[expect(..., reason = "...")]`
  ([ADR 61](docs/adr/0061-same-checks-for-people-agents-and-ci.md)).
- Never commit keys or `.env` files. Code and docs are English.
