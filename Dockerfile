# syntax=docker/dockerfile:1
# Tiny suite app image — ONE parameterized Dockerfile for every app.
# The compose file builds each service with a different APP arg:
#   docker build --build-arg APP=tiny-crm -t tiny-crm .
#
# The builder compiles only the requested workspace package; BuildKit
# cache mounts share the cargo registry and target dir across the
# per-app builds, so building all three apps is barely slower than one.

ARG APP=tiny-crm

# Same version as rust-toolchain.toml, so the build needs no download.
FROM rust:1.100.1-bookworm AS builder
ARG APP
WORKDIR /build

# sqlx links the system SQLite (libsqlite3-sys); install headers.
RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config libsqlite3-dev \
    && rm -rf /var/lib/apt/lists/*

# Full workspace source (Cargo.lock included -> --locked builds).
# .dockerignore keeps target/ and local *.db files out of the context.
COPY . .

# Cache mounts share the cargo registry and target dir across the
# per-app builds. sharing=locked is REQUIRED: compose builds the three
# apps concurrently, and without it the parallel cargo processes
# corrupt the shared registry (half-unpacked crates).
# The binary is copied OUT of the cache-mounted target dir into /out:
# cache mounts are not part of the stage snapshot, so a later
# COPY --from=builder cannot read from them.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/build/target,sharing=locked \
    cargo build --release --locked -p ${APP} \
    && mkdir -p /out \
    && cp /build/target/release/${APP} /out/app

FROM debian:bookworm-slim AS runtime

# ca-certificates: rustls HTTPS to real external APIs and SMTP TLS.
# curl:          container healthchecks.
# libsqlite3-0:  runtime SQLite library.
# tzdata:        IANA zones for invoice dates (TINY_INVOICE_TZ, ADR 26).
# sqlite3:       consistent online backups (deploy/backup.sh, ADR 27).
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl libsqlite3-0 sqlite3 tzdata \
    && rm -rf /var/lib/apt/lists/*

# Run as an unprivileged user (fixed uid/gid 10001, so volume
# ownership is predictable on the host for backups). /data is created
# owned by it; a fresh named volume mounted there inherits that owner.
RUN groupadd --system --gid 10001 tiny \
    && useradd --system --uid 10001 --gid tiny --home-dir /data --shell /usr/sbin/nologin tiny \
    && mkdir -p /data \
    && chown tiny:tiny /data

COPY --from=builder /out/app /usr/local/bin/app
WORKDIR /data
USER tiny:tiny

# The commit the image was built from: every page links its source
# (AGPL, ADR 52). `docker build --build-arg GIT_SHA=$(git rev-parse HEAD)`.
ARG GIT_SHA=unknown
ENV TINY_GIT_SHA=${GIT_SHA}
LABEL org.opencontainers.image.revision="${GIT_SHA}" \
      org.opencontainers.image.licenses="AGPL-3.0-only"

# Per-service configuration (TINY_ADDR, TINY_DB, peer TINY_*_URL) is
# set in docker-compose.yml; the binary reads it from the environment.
CMD ["/usr/local/bin/app"]
