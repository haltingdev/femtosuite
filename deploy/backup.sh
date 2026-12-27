#!/usr/bin/env bash
# Consistent online backups of the SQLite databases (ADR 27; tiny-crm's
# includes the raw mail, ADR 65), plus the tiny-files bucket (ADR 36).
#
# Each app container writes a snapshot with `VACUUM INTO` (safe while
# the app is running, unlike copying the .db file under WAL), the
# snapshot is copied out to BACKUP_DIR with a timestamp, and snapshots
# older than KEEP_DAYS are deleted. Run it from cron on the VPS, e.g.
#   15 3 * * * cd /opt/tiny && deploy/backup.sh >> /var/log/tiny-backup.log 2>&1
# and ship BACKUP_DIR off the machine (restic/rclone to S3-compatible
# storage) — a backup on the same disk doesn't survive losing the VPS.
#
# The snapshots hold everything: accounts, sessions, mail, invoices.
# Encrypt every copy that leaves the machine, e.g. with an rclone
# `crypt` remote on top of the storage remote, or restic (which always
# encrypts), and keep that key away from the storage.
set -euo pipefail
# Snapshots are for the backup user only, whatever the caller's umask.
umask 077

BACKUP_DIR=${BACKUP_DIR:-/var/backups/tiny}
KEEP_DAYS=${KEEP_DAYS:-14}
COMPOSE=(docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env)
ENV_FILE=deploy/.env
# Pinned: `latest` would run whatever was pushed last with the bucket's
# key. Update tag and digest together (the digest of the multi-platform
# index, as the registry reports it for the tag).
RCLONE_IMAGE=rclone/rclone:1.76.1@sha256:62dae32d3bf7a5d665b6bdb184ae8a154f94a4ef3481de0172d9f25768166134
stamp=$(date -u +%Y%m%dT%H%M%SZ)
mkdir -p "$BACKUP_DIR"
# Also for a folder (and the snapshots in it) from before the umask above.
chmod go-rwx "$BACKUP_DIR"

# Prints the value of one key in deploy/.env. The file is read, never
# run as shell: a value there must not be able to execute anything.
# Understands what compose does for a plain `KEY=value` line: optional
# `export`, one pair of quotes, a ` # comment` after an unquoted value;
# the last line for a key wins.
env_value() {
  local key=$1 line value=""
  while IFS= read -r line || [ -n "$line" ]; do
    line=${line%$'\r'}
    line=${line#"${line%%[![:space:]]*}"}
    line=${line#export }
    case $line in "$key="*) ;; *) continue ;; esac
    value=${line#*=}
    case $value in
      \"*) value=${value#\"} value=${value%%\"*} ;;
      \'*) value=${value#\'} value=${value%%\'*} ;;
      *)
        value=${value%%[[:space:]]#*}
        value=${value%"${value##*[![:space:]]}"}
        ;;
    esac
  done <"$ENV_FILE"
  printf '%s' "$value"
}

for pair in crm:tiny-crm projects:tiny-projects orders:tiny-orders auth:tiny-auth wiki:tiny-wiki files:tiny-files time:tiny-time mail:tiny-mail calendar:tiny-calendar books:tiny-books; do
  service=${pair%%:*}
  db=${pair#*:}
  snapshot="/data/${db}.backup.db"
  "${COMPOSE[@]}" exec -T "$service" rm -f "$snapshot"
  "${COMPOSE[@]}" exec -T "$service" sqlite3 "/data/${db}.db" "VACUUM INTO '${snapshot}'"
  "${COMPOSE[@]}" cp "${service}:${snapshot}" "${BACKUP_DIR}/${db}-${stamp}.db"
  "${COMPOSE[@]}" exec -T "$service" rm -f "$snapshot"
  # `cp` keeps the mode the file had in the container, not our umask.
  chmod 600 "${BACKUP_DIR}/${db}-${stamp}.db"
  # Verify the copy opens and is intact before trusting it.
  if command -v sqlite3 >/dev/null; then
    [ "$(sqlite3 "${BACKUP_DIR}/${db}-${stamp}.db" 'PRAGMA integrity_check;')" = "ok" ] \
      || { echo "integrity check failed for ${db}" >&2; exit 1; }
  fi
  echo "backed up ${db} -> ${BACKUP_DIR}/${db}-${stamp}.db"
done

# tiny-files contents (ADR 36): a mirror of the bucket. Blobs are named
# by their SHA-256 and never change, so each run copies only new ones;
# blobs of deleted files stay in the mirror, which is what restoring an
# older database snapshot needs. Prune it by hand if it grows too big.
bucket=""
if [ -f "$ENV_FILE" ]; then bucket=$(env_value TINY_FILES_S3_BUCKET); fi
if [ -n "$bucket" ]; then
  endpoint=$(env_value TINY_FILES_S3_ENDPOINT)
  [ -n "$endpoint" ] || { echo "set TINY_FILES_S3_ENDPOINT in deploy/.env" >&2; exit 1; }
  region=$(env_value TINY_FILES_S3_REGION)
  mkdir -p "${BACKUP_DIR}/tiny-files-blobs"
  # The key pair goes to docker in its environment and on to rclone by
  # name (`-e NAME` without a value), so it never shows in `ps`.
  RCLONE_S3_ACCESS_KEY_ID=$(env_value TINY_FILES_S3_ACCESS_KEY_ID) \
  RCLONE_S3_SECRET_ACCESS_KEY=$(env_value TINY_FILES_S3_SECRET_ACCESS_KEY) \
    docker run --rm -v "${BACKUP_DIR}/tiny-files-blobs:/backup" \
    -e RCLONE_S3_PROVIDER=Other \
    -e RCLONE_S3_ENDPOINT="$endpoint" \
    -e RCLONE_S3_REGION="${region:-us-east-1}" \
    -e RCLONE_S3_ACCESS_KEY_ID \
    -e RCLONE_S3_SECRET_ACCESS_KEY \
    "$RCLONE_IMAGE" copy ":s3:${bucket}" /backup --checksum
  # Spot check: a few blobs must still match the hash they are named by.
  # Only blobs: thumbnails (thumb/…) are named by the hash of their picture.
  find "${BACKUP_DIR}/tiny-files-blobs" -type f -path '*/sha256/*' | shuf -n 5 2>/dev/null | while read -r blob; do
    [ "$(sha256sum "$blob" | cut -d' ' -f1)" = "$(basename "$blob")" ] \
      || { echo "blob ${blob} does not match its hash" >&2; exit 1; }
  done
  echo "backed up files bucket -> ${BACKUP_DIR}/tiny-files-blobs"
fi

# tiny-crm-mail-*: raw mail archives from before ADR 65.
find "$BACKUP_DIR" \( -name 'tiny-*.db' -o -name 'tiny-crm-mail-*.tar.gz' \) -mtime +"$KEEP_DAYS" -delete
