# 61. The same checks for people, agents and CI

- Status: accepted
- Date: 2026-12-21

## Context

Most of the code is now written by agents, often several at once. Review
by reading no longer catches everything, so what a tool can check, a tool
should check: before the commit where it is quick, in CI always. Our
Rust repositories each had some of this and none had all.

Here, `scripts/ci.sh` and a pinned Rust version existed. Nothing looked at
dependencies, secrets or the workflows, and the actions were pinned by
tag only.

## Decision

- **`scripts/ci.sh` is the one list of checks.** CI calls its steps, so
  do people and agents. New next to formatting, Clippy and tests:
  - `deny`: advisories, licences and sources of dependencies (cargo-deny);
  - `unused`: dependencies no code uses (cargo-machete);
  - `secrets`: the whole history (gitleaks);
  - `workflows`: mistakes (actionlint) and security (zizmor);
  - `shell`: ShellCheck.
- **`scripts/tools.sh` fixes the tools' versions and SHA-256** and
  installs them from the GitHub releases into `~/.cache/dev-tools`. The
  file is shared with our other repositories.
- **Git hooks in `.githooks`**, turned on once per clone by
  `scripts/setup.sh`: staged secrets and formatting before a commit,
  Clippy before a push. Tests stay in CI.
- **Claude Code runs `scripts/setup.sh` at the start of a session**
  (`.claude/settings.json`), so an agent's fresh clone has the hooks. It
  may not read `.env` and key files or skip hooks with `--no-verify`.
- **Lints in `Cargo.toml`** instead of flags: no `unsafe`, no `dbg!`,
  `todo!` or `unimplemented!`, and every silenced lint says why.
- **Actions are pinned by commit, tokens are read-only** and not left in
  the checkout. Dependabot raises actions and crates once a week, seven
  days after a release.
- **Advisories are checked every Monday** too, since new ones appear
  without a change here.

## Considered

- **mise for the tools**: asks its own server or the GitHub API for each
  release. In the cloud containers agents work in both are blocked, so
  it could not install anything there. Plain release downloads work.
- **The pre-commit framework**: needs Python and fetches each hook's
  repository; two short shell scripts do the same.
- **A shared workflow in one repository**: each repository
  would need access to it, and agents couldn't run it locally.
- **`clippy::pedantic` and `restriction` as groups**: hundreds of
  findings, few of them mistakes.
- **Forbidding `unwrap()`**: 45 places here, nearly all
  `lock().unwrap()` on a mutex, where a panic is the usual answer to a
  poisoned lock.

## Consequences

- The first run found three advisories, none reachable, each excepted in
  `deny.toml` with its reason: SQLite before 3.54 (sqlx 0.8), and two in
  quick-xml 0.38, which Typst uses for citation styles.
- It found no secret in the history, and four unused dependencies, now
  removed.
- The hooks are a convenience; whoever skips them meets the same checks
  in CI.
- A new tool version is a change to `scripts/tools.sh` in every
  repository that shares it.
