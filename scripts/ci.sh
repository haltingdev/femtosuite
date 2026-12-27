#!/usr/bin/env bash
# CI checks for the tiny suite. Run locally from anywhere:
#   scripts/ci.sh            # all checks
#   scripts/ci.sh compose    # one check: fmt | clippy | build | test | sync | compose | editor
#                            # | licences | deny | unused | secrets | workflows | shell | staged
# The GitHub Actions workflow (.github/workflows/ci.yml) runs the same
# steps, so a green local run means a green pipeline. The check tools
# come from scripts/tools.sh at fixed versions.
set -euo pipefail

cd "$(dirname "$0")/.."

# Formatting as rustfmt.toml sets it (wide lines, 140 columns).
step_fmt() {
  cargo fmt --all --check
}

# Lints (levels in Cargo.toml), warnings included: a new warning fails the run. Silence a
# lint where it's wrong with `#[expect(..., reason = "...")]`.
step_clippy() {
  cargo clippy --workspace --all-targets --locked -- -D warnings
}

step_build() {
  cargo build --workspace --all-targets --locked
}

step_test() {
  cargo test --workspace --locked
}

# Folder sync with the real client (ADR 84): the rclone that DriveCraft
# bundles syncs a folder with tiny-files, signed in through tiny-auth.
step_sync() {
  local rclone
  rclone="$(scripts/tools.sh path rclone)"
  TINY_TEST_RCLONE="$rclone" cargo test --locked -p tiny-files --test sync -- --ignored
}

# Validates the production overlay (ADR 27) the way deploy/ uses it:
# deploy/env.example plus placeholders for the values the overlay
# requires (`${VAR:?}`), so a missing or misspelled variable, a broken
# anchor or a bad `!reset` fails here instead of on the server.
step_compose() {
  local env
  env="$(mktemp)"
  trap 'rm -f "$env"' RETURN
  cat deploy/env.example - >"$env" <<'EOF'
TINY_STACK_SECRET=ci-check-only-not-a-secret
TINY_ADMIN_EMAIL=admin@example.com
TINY_SMTP_HOST=smtp.example.com
TINY_SMTP_FROM=tiny@example.com
TINY_FILES_S3_BUCKET=ci-check
TINY_FILES_S3_ENDPOINT=https://s3.example.com
TINY_FILES_S3_ACCESS_KEY_ID=ci-check
TINY_FILES_S3_SECRET_ACCESS_KEY=ci-check-only
EOF
  docker compose -f docker-compose.yml config -q
  docker compose -f docker-compose.yml -f deploy/compose.prod.yml \
    --env-file "$env" config -q
  echo "compose: base and production overlay are valid"
}

# The wiki's rich editor (ADR 34): its link plugin keeps `[[…]]` intact,
# and the vendored bundle in crates/tiny-wiki/assets matches its source.
step_editor() {
  (
    cd crates/tiny-wiki/editor
    npm ci --ignore-scripts --no-audit --no-fund
    npm test
    npm run build
  )
  git diff --exit-code -- crates/tiny-wiki/assets/editor.js crates/tiny-wiki/assets/editor.css \
    || { echo "editor: the vendored bundle is stale; run npm run build in crates/tiny-wiki/editor" >&2; return 1; }
  echo "editor: round trip ok, bundle up to date"
}

# Known vulnerabilities, licences, sources and bans of every dependency
# (deny.toml). Needs the network for the advisory database.
# The licence texts of everything an app ships (every app serves them at
# /static/licences.txt) match the dependencies. Reads the editor's
# node_modules, so it runs after `editor`, or after `npm ci` there.
step_licences() {
  [ -d crates/tiny-wiki/editor/node_modules ] \
    || (cd crates/tiny-wiki/editor && npm ci --ignore-scripts --no-audit --no-fund)
  node scripts/licences.mjs --check
}

step_deny() {
  local deny
  deny="$(scripts/tools.sh path cargo-deny)"
  "$deny" --all-features --locked check
}

# Dependencies no code uses. A false alarm goes into that crate's
# [package.metadata.cargo-machete] with a reason.
step_unused() {
  local machete
  machete="$(scripts/tools.sh path cargo-machete)"
  "$machete" .
}

# Secrets in the whole history (.gitleaks.toml holds the exceptions).
step_secrets() {
  local gitleaks
  gitleaks="$(scripts/tools.sh path gitleaks)"
  "$gitleaks" git . --redact --no-banner --verbose
}

# Workflows: mistakes (actionlint) and security (zizmor: actions pinned by
# commit, least permissions, no injected expressions).
step_workflows() {
  local actionlint zizmor shellcheck
  actionlint="$(scripts/tools.sh path actionlint)"
  zizmor="$(scripts/tools.sh path zizmor)"
  shellcheck="$(scripts/tools.sh path shellcheck)"
  "$actionlint" -shellcheck "$shellcheck" -ignore SC2129
  "$zizmor" --offline --no-progress .github
}

# Every shell script, found by its first line; Ansible templates aren't shell yet.
step_shell() {
  local shellcheck
  shellcheck="$(scripts/tools.sh path shellcheck)"
  git grep -lIE --untracked '^#!.*[/ ](ba)?sh$' -- ':!*.j2' ':!*.md' | xargs "$shellcheck" --severity=warning
}

# The pre-commit hook: only what takes seconds.
step_staged() {
  local gitleaks
  gitleaks="$(scripts/tools.sh path gitleaks)"
  "$gitleaks" git . --staged --redact --no-banner --verbose
  if ! git diff --cached --quiet --diff-filter=d -- '*.rs'; then
    step_fmt
  fi
}

if [ $# -eq 0 ]; then
  step_fmt
  step_clippy
  step_build
  step_test
  step_sync
  step_deny
  step_unused
  step_secrets
  step_workflows
  step_shell
  step_compose
  step_editor
  step_licences
else
  for step in "$@"; do
    case "$step" in
      fmt | clippy | build | test | sync | compose | editor | licences | deny | unused | secrets | workflows | shell | staged) "step_$step" ;;
      *) echo "unknown step: $step (fmt | clippy | build | test | sync | compose | editor | licences | deny | unused | secrets | workflows | shell | staged)" >&2; exit 2 ;;
    esac
  done
fi
