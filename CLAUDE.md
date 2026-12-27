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
- Plan switching off from the start: every new app gets its switch, and
  every new area that not everyone needs gets one too, with what the other
  apps show while it is off
  ([ADR 97](docs/adr/0097-switching-apps-off.md), README "Adding an app").
- Never commit keys or `.env` files. Code and docs are English.
