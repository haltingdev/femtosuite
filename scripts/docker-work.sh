# Sourced by scripts that run a Java validator in Docker (kosit.sh,
# pdfa-check.sh). The container needs to see the files to check. Docker
# Desktop shares most of the disk, but colima shares only the home
# folder, and a checkout on another volume (or reached through a link
# from home) is then invisible: the container finds no files.
#
#   docker_work IMAGE FILE…   sets WORK to a folder the container can
#                             mount, holding FILE… at the same relative
#                             paths: the checkout itself when Docker sees
#                             it, otherwise a copy under ~/.cache.

docker_work() {
  local image=$1
  shift
  if docker run --rm -v "$PWD:/work" "$image" test -f /work/Cargo.toml >/dev/null 2>&1; then
    WORK=$PWD
    return
  fi
  WORK="$HOME/.cache/tiny-docker-work/$(basename "$0" .sh)"
  echo "Docker can't see $PWD; checking a copy in $WORK" >&2
  rm -rf "$WORK" && mkdir -p "$WORK"
  local f
  for f in "$@"; do
    mkdir -p "$WORK/$(dirname "$f")"
    cp -R "$f" "$WORK/$f"
  done
  # A folder Docker can't see is mounted empty, so look for a file.
  if ! docker run --rm -v "$WORK:/work" "$image" test -e "/work/$1" >/dev/null 2>&1; then
    echo "Docker can't see $WORK either; share it with your Docker VM" >&2
    return 1
  fi
}
