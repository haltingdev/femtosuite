#!/usr/bin/env bash
# Validate the e-invoice samples with the official KoSIT validator and
# the XRechnung configuration (ADR 41). Java runs only in a container;
# the app never needs it.
#
#   scripts/kosit.sh              # writes the samples, then validates them
#   scripts/kosit.sh some.xml …   # validates the given files
#
# Downloads (once) into .cache/kosit: the validator JAR and the XRechnung
# configuration from the KoSIT GitHub releases, each at a fixed version
# and checked against the SHA-256 below before Java runs it. Needs Docker.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/docker-work.sh

# To update one: change version and sum together. The sums are the
# SHA-256 GitHub records for the release asset (`digest` in
# api.github.com/repos/<owner>/<repo>/releases/tags/<tag>); the
# publishers ship no checksum file.
VALIDATOR_VERSION=1.6.3
VALIDATOR_SHA=799e64befca97d4080e03608c80b85dd5a5ecc5f4ae4f35d1116ec2855b9a7c9
CONFIG_TAG=v2026-08-31
CONFIG_ZIP=xrechnung-3.0.2-validator-configuration-2026-08-31.zip
CONFIG_SHA=2530cd107c414511c5d0462ec10f886910395abfca820db82e83d70bf01221a8
# Tag and digest of the multi-platform index, as the registry reports it;
# update them together.
IMAGE=eclipse-temurin:21.0.13.1_2-jre@sha256:29a28010cbba870b62ada5c495c258393aef8476c9ba886059de4901024bbd6b

CACHE=.cache/kosit
JAR="$CACHE/validator-$VALIDATOR_VERSION-standalone.jar"
CONFIG="$CACHE/config-$CONFIG_TAG"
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
    echo "kosit: $from has SHA-256 $got, expected $sha; not used (delete it to download again)" >&2
    exit 1
  fi
  [ "$from" = "$file" ] || mv "$from" "$file"
}

fetch "$JAR" "https://github.com/itplr-kosit/validator/releases/download/v$VALIDATOR_VERSION/validator-$VALIDATOR_VERSION-standalone.jar" "$VALIDATOR_SHA"
if [ ! -f "$CONFIG/scenarios.xml" ]; then
  fetch "$CACHE/$CONFIG_ZIP" "https://github.com/itplr-kosit/validator-configuration-xrechnung/releases/download/$CONFIG_TAG/$CONFIG_ZIP" "$CONFIG_SHA"
  rm -rf "$CONFIG" && mkdir -p "$CONFIG"
  unzip -q "$CACHE/$CONFIG_ZIP" -d "$CONFIG"
fi

if [ "$#" -eq 0 ]; then
  CARGO_INCREMENTAL=0 cargo test -q -p tiny-orders --test einvoice_cases >/dev/null
  set -- target/einvoice-samples/*.xml
fi

docker_work "$IMAGE" "$JAR" "$CONFIG" "$@"

REPORTS=target/kosit-reports
rm -rf "$REPORTS" && mkdir -p "$REPORTS" "$WORK/$REPORTS"
status=0
docker run --rm -v "$WORK:/work" -w /work "$IMAGE" \
  java -jar "$JAR" -s "$CONFIG/scenarios.xml" -r "$CONFIG" -o "$REPORTS" -h "$@" || status=$?
# Reports written into a copy (see docker-work.sh) come back here.
[ "$WORK" = "$PWD" ] || cp -R "$WORK/$REPORTS/." "$REPORTS/"
exit $status
