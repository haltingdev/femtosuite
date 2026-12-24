# 72. A public repository: AGPL applied, website split off, built on fundament

- Status: accepted
- Date: 2026-12-24
- Applies: [ADR 52](0052-agpl-license.md)
- Amends: [ADR 31](0031-visual-style-daylight.md), [ADR 70](0070-job-leases.md)

## Context

ADR 52 decided the AGPL and left open "only" or "or later", the rules
for contributions, and how the repository gets ready for strangers. The
repository held the public website next to the apps, its history named
things that are nobody else's business, and `Cargo.toml` still said MIT.

## Decision

1. **`AGPL-3.0-only`** for the whole workspace: `LICENSE`, `license` in
   `Cargo.toml`, the image label. "Or later" would hand the choice of
   future terms to somebody else.
2. **Every page links the source of the commit it runs**, at its foot
   (`tiny_ui::source_footer`): the app pages, the sign-in page and the
   wiki's public pages. The image carries the commit (`GIT_SHA` build
   argument, `TINY_GIT_SHA`); whoever runs a changed version points
   `TINY_SOURCE_URL` at their own source.
3. **Issues are welcome, code from others not yet**
   (`CONTRIBUTING.md`). All rights stay in one hand, so the licence
   question stays open to us. Weaknesses are reported privately
   (`SECURITY.md`).
4. **The licence covers the code, not the name or logo** (ADR 53).
5. **The website lives in its own private repository** and is not under
   the AGPL. Colours and icons there are copies of tiny-ui's; nothing
   here depends on it.
6. **The public repository starts with one commit.** The old history
   stays in the private repository it was written in. It is called
   `femtosuite` (ADR 53); crates, images and `TINY_*` keep their names
   until the rename has its plan.
7. **Nothing here names where or by whom the suite is hosted.** The
   docs say "a VPS", "S3-compatible object storage" and "the hosting
   platform"; no provider is a default in code or compose files.
8. **The suite builds on [fundament](https://github.com/haltingdev/fundament)**
   (MIT or Apache-2.0, by git tag) where it does the same job as code
   of ours: running migrations, the job lease's SQL, random tokens and
   their hashes, a few security helpers. That needed sqlx 0.9.

## Considered

- **Keeping the history, rewriting it to drop the website:** rewritten
  commits stay reachable by their hash on GitHub, and the history names
  hosts and other projects in many more places than one folder.
- **`AGPL-3.0-or-later`:** see 1.
- **A contributor agreement or sign-off from the start:** nobody has
  asked to contribute yet; a rule is easier to write for a real case.
- **Taking all of fundament at once** (its `serve` with a drain on
  shutdown, settings, logging, SMTP, upload checks): each changes what
  an instance does (log lines, empty variables, which SMTP servers are
  accepted, HTTP/1 only), so each is decided on its own
  ([backlog](../BACKLOG.md)). Its sign-in throttle, same-origin check,
  session cookie and file store don't fit: ours are stricter or do
  more (counters in the database, `Domain=` on the cookie, streaming of
  large files).

## Consequences

- A dependency's licence has to fit the AGPL; `deny.toml` lists the
  allowed ones, [NOTICE.md](../../NOTICE.md) the bundled assets. Their
  full texts are in `crates/tiny-ui/assets/licences.txt`
  (`scripts/licences.mjs`), which every app serves and links at the
  foot of each page; `scripts/ci.sh licences` keeps it current.
- fundament is a git dependency: `deny.toml` allows that one source,
  and a build needs to reach it.
- A lease is taken over once `expires_at` is in the past, no longer at
  the very instant it is reached (ADR 70).
- The repository stays private until a last check and an explicit yes.
