#!/usr/bin/env bash
# Start the suite's apps in dev mode (TINY_DEV=1), all in this terminal:
#
#   scripts/dev.sh                  # every app, auth off
#   scripts/dev.sh --with-auth      # every app plus tiny-auth, auth enforced
#   scripts/dev.sh --phone          # like --with-auth, and a phone in the same
#                                   # network can open the apps (see below)
#   scripts/dev.sh crm wiki         # only these apps
#                                   # (crm projects orders time wiki files mail calendar
#                                   # books auth)
#
# Builds once, then runs the binaries side by side with their output
# prefixed by app. Ctrl+C stops them all. Data stays in the usual
# local databases in the repo root (tiny-crm.db, …, gitignored); file
# contents in tiny-files-data/ (no S3 needed in dev).
#
# With --with-auth, tiny-auth runs on 3003 with admin@example.com as the
# first admin; the sign-in link appears in its UI and dev toolbar
# (ADR 19/21). Without it, every app runs with auth off.
#
# With --phone, every app gets a name of its own as in production, such as
# books.192-168-1-20.sslip.io: a public service that answers with the address
# in the name. TINY_PHONE_IP picks another address of this computer,
# TINY_PHONE_DOMAIN another domain whose names all lead there, for a router
# that blocks such answers. Whoever
# is in the same network can sign in as the admin while this runs, because
# the sign-in page shows the code, so use it only in a network of your own
# and with made-up data.
set -euo pipefail

cd "$(dirname "$0")/.."

# app  port  package
APPS=(
  "crm 3000 tiny-crm"
  "projects 3001 tiny-projects"
  "orders 3002 tiny-orders"
  "wiki 3005 tiny-wiki"
  "files 3006 tiny-files"
  "time 3004 tiny-time"
  "mail 3007 tiny-mail"
  "calendar 3008 tiny-calendar"
  "books 3009 tiny-books"
)
AUTH="auth 3003 tiny-auth"

usage() {
  sed -n '2,29p' "$0" | sed 's/^# \{0,1\}//'
  exit "${1:-0}"
}

with_auth=0
phone=0
wanted=()
for arg in "$@"; do
  case "$arg" in
    --with-auth) with_auth=1 ;;
    --phone) with_auth=1 phone=1 ;;
    -h | --help) usage ;;
    -*) echo "unknown option: $arg" >&2; usage 2 ;;
    *) wanted+=("$arg") ;;
  esac
done

selected=()
for entry in "${APPS[@]}"; do
  name=${entry%% *}
  if [ ${#wanted[@]} -eq 0 ] || [[ " ${wanted[*]-} " == *" $name "* ]]; then
    selected+=("$entry")
  fi
done
if [ "$with_auth" = 1 ] || [[ " ${wanted[*]-} " == *" auth "* ]]; then
  with_auth=1
  selected=("$AUTH" ${selected[@]+"${selected[@]}"})
fi
# Known names come from APPS (plus auth), so a new app needs only its row.
known=""
for entry in "${APPS[@]}" "$AUTH"; do
  known="$known ${entry%% *}"
done
for w in "${wanted[@]-}"; do
  [ -z "$w" ] && continue
  case "$known " in
    *" $w "*) ;;
    *) echo "unknown app: $w (known:$known)" >&2; exit 2 ;;
  esac
done
[ ${#selected[@]} -gt 0 ] || { echo "no apps selected" >&2; exit 2; }

# A port that is taken would make that app exit at once; say who has it.
busy=0
for entry in "${selected[@]}"; do
  read -r name port _ <<<"$entry"
  if pid=$(lsof -nP -iTCP:"$port" -sTCP:LISTEN -t 2>/dev/null | head -1) && [ -n "$pid" ]; then
    echo "port $port ($name) is in use by: $(ps -o command= -p "$pid" | cut -c1-80) (pid $pid)" >&2
    busy=1
  fi
done
if [ "$busy" = 1 ]; then
  echo "Stop those first, or start only the other apps, e.g. scripts/dev.sh wiki projects" >&2
  exit 1
fi

packages=()
for entry in "${selected[@]}"; do
  read -r _ _ package <<<"$entry"
  packages+=(-p "$package")
done
echo "building: $(printf '%s ' "${packages[@]}" | sed 's/-p //g')"
cargo build "${packages[@]}"
target_dir=$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')

export TINY_DEV=1
if [ "$with_auth" = 1 ]; then
  export TINY_AUTH_URL=http://127.0.0.1:3003
  # The public placeholder secret; apps accept it only with TINY_DEV=1 (ADR 22).
  export TINY_STACK_SECRET=${TINY_STACK_SECRET:-dev-secret}
  export TINY_ADMIN_EMAIL=${TINY_ADMIN_EMAIL:-admin@example.com}
fi

host=127.0.0.1
domain=""
if [ "$phone" = 1 ]; then
  host=${TINY_PHONE_IP:-}
  if [ -z "$host" ] && command -v ipconfig >/dev/null; then
    host=$(ipconfig getifaddr "$(route -n get default 2>/dev/null | awk '/interface:/ { print $2 }')" || true)
  elif [ -z "$host" ]; then
    host=$(hostname -I 2>/dev/null | awk '{ print $1 }' || true)
  fi
  [ -n "$host" ] || { echo "no network address found; set TINY_PHONE_IP" >&2; exit 1; }
  domain=${TINY_PHONE_DOMAIN:-${host//./-}.sslip.io}
  # Others can reach the apps now, so not the public placeholder.
  TINY_STACK_SECRET=$(openssl rand -hex 32)
  export TINY_STACK_SECRET TINY_COOKIE_DOMAIN="$domain"
  # Without dev mode tiny-files wants to be told where files go.
  export TINY_FILES_DIR="${TINY_FILES_DIR:-tiny-files-data}"
  for entry in "${APPS[@]}" "$AUTH"; do
    read -r name port _ <<<"$entry"
    id=$(printf '%s' "$name" | tr '[:lower:]' '[:upper:]')
    export "TINY_${id}_URL=http://$host:$port" "TINY_${id}_PUBLIC_URL=http://$name.$domain:$port"
  done
fi

# Stop every app on Ctrl+C, on error, or when one of them exits.
trap 'trap - INT TERM EXIT; kill 0 2>/dev/null; wait 2>/dev/null' INT TERM EXIT

colors=(36 33 35 32 34 31 96)
pids=()
i=0
for entry in "${selected[@]}"; do
  read -r name port package <<<"$entry"
  color=${colors[$((i % ${#colors[@]}))]}
  label=$(printf '%-8s' "$name")
  (
    if [ "$phone" = 1 ]; then
      export TINY_ADDR="$host:$port" TINY_SHUTDOWN_DELAY_SECS=0
      # Dev mode refuses an address others can reach (ADR 24). Only
      # tiny-auth needs it here, to show the code instead of mailing it;
      # the others run as in production, with the sign-in enforced.
      if [ "$name" = auth ]; then export TINY_DEV_ALLOW_REMOTE=1; else unset TINY_DEV; fi
    fi
    "$target_dir/debug/$package" 2>&1 | while IFS= read -r line; do
      printf '\033[%sm%s\033[0m %s\n' "$color" "$label" "$line"
    done
  ) &
  pids+=($!)
  i=$((i + 1))
done

echo
for entry in "${selected[@]}"; do
  read -r name port _ <<<"$entry"
  if [ "$phone" = 1 ]; then
    printf '  %-8s http://%s.%s:%s\n' "$name" "$name" "$domain" "$port"
  else
    printf '  %-8s http://127.0.0.1:%s\n' "$name" "$port"
  fi
done
if [ "$with_auth" = 1 ]; then
  echo "  sign in as ${TINY_ADMIN_EMAIL}: the link and the code show on tiny-auth's page"
else
  echo "  auth is off (TINY_DEV=1); use --with-auth to sign in"
fi
echo "  Ctrl+C stops all"
echo

# Return as soon as any app stops, so a crash doesn't go unnoticed
# (a poll, since macOS's bash 3.2 has no `wait -n`).
while :; do
  for pid in "${pids[@]}"; do
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "an app stopped; stopping the others" >&2
      exit 1
    fi
  done
  sleep 1
done
