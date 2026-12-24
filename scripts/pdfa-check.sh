#!/usr/bin/env bash
# Check the invoice PDFs as PDF/A-3 and ZUGFeRD with the Mustang
# validator (veraPDF for PDF/A, plus the embedded XML), ADR 42. Java
# runs only in a container; the app never needs it.
#
#   scripts/pdfa-check.sh              # renders the samples, checks them
#   scripts/pdfa-check.sh some.pdf …   # checks the given files
#
# Downloads (once) the Mustang CLI into .cache/mustang, at a fixed version
# and checked against the SHA-256 below before Java runs it. Needs Docker.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/docker-work.sh

# To update: change version and sum together. The sum is the
# SHA-256 GitHub records for the release asset (`digest` in
# api.github.com/repos/<owner>/<repo>/releases/tags/<tag>); the
# publisher ships no checksum file.
MUSTANG_VERSION=2.27.0
MUSTANG_SHA=731ec37f62048202ca28b0d05c4e66ec96363acd547ae0c39fec1d979a83bb70
# Tag and digest of the multi-platform index, as the registry reports it;
# update them together.
IMAGE=eclipse-temurin:21.0.13.1_2-jre@sha256:29a28010cbba870b62ada5c495c258393aef8476c9ba886059de4901024bbd6b
CACHE=.cache/mustang
JAR="$CACHE/Mustang-CLI-$MUSTANG_VERSION.jar"
mkdir -p "$CACHE"

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

# fetch FILE URL SHA: downloads FILE unless it is there. Downloaded or
# cached, it must have the SHA-256 before anything reads it.
fetch() {
  local file=$1 url=$2 sha=$3 from=$1 got
  if [ ! -f "$file" ]; then
    from="$file.part"
    curl -fsSL --retry 3 -o "$from" "$url"
  fi
  got="$(sha256 "$from")"
  if [ "$got" != "$sha" ]; then
    echo "pdfa-check: $from has SHA-256 $got, expected $sha; not used (delete it to download again)" >&2
    exit 1
  fi
  [ "$from" = "$file" ] || mv "$from" "$file"
}

fetch "$JAR" "https://github.com/ZUGFeRD/mustangproject/releases/download/core-$MUSTANG_VERSION/Mustang-CLI-$MUSTANG_VERSION.jar" "$MUSTANG_SHA"

if [ "$#" -eq 0 ]; then
  CARGO_INCREMENTAL=0 cargo test -q -p tiny-orders --test einvoice_cases >/dev/null
  set -- target/einvoice-samples/*.pdf
fi

docker_work "$IMAGE" "$JAR" "$@"

REPORTS=target/pdfa-reports
rm -rf "$REPORTS" && mkdir -p "$REPORTS"
failed=0
for pdf in "$@"; do
  name=$(basename "$pdf" .pdf)
  docker run --rm -v "$WORK:/work" -w /work "$IMAGE" \
    java -Xmx1g -jar "$JAR" --no-notices --action validate --source "$pdf" > "$REPORTS/$name.xml" 2>"$REPORTS/$name.log" || true
  status=$(grep -o '<summary status="[a-z]*"' "$REPORTS/$name.xml" | tail -1 | sed 's/.*status="//; s/"//' || true)
  printf '%-24s %s\n' "$name" "${status:-no result}"
  if [ "$status" != "valid" ]; then
    failed=1
    # No result at all: say why instead of leaving an empty report.
    [ -n "$status" ] || sed 's/^/    /' "$REPORTS/$name.log" | tail -5
  fi
done
exit $failed
