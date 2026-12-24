# 14. Local deployment: one parameterized Dockerfile + docker compose

- Status: accepted
- Date: 2026-12-18
- Amended by: [ADR 22](0022-auth-and-ingest-hardening.md)

## Context

With three mutually-linked apps, running the suite locally meant
three `cargo run` processes with the right `TINY_*_URL` env vars —
error-prone and not how a small team would deploy it. Users may also
run only a subset of apps.

## Decision

- **One parameterized `Dockerfile`** for all apps: a multi-stage build
  (`rust:1-bookworm` builder → `debian:bookworm-slim` runtime) with
  `ARG APP`; the builder compiles only that workspace package
  (`cargo build --release --locked -p ${APP}`). BuildKit cache mounts
  share the cargo registry and target dir across per-app builds.
  The runtime image carries `ca-certificates` (rustls HTTPS to real
  external APIs), `curl` (healthchecks) and `libsqlite3-0`.
- **`docker-compose.yml`** runs the three apps as services that find
  each other **by service name** on the compose network
  (`TINY_CRM_URL=http://crm:3000` etc.) — the same env-var wiring as
  local processes, just with DNS names. SQLite files live in **named
  volumes** (`/data`), so data survives container recreation.
- **No `depends_on` health-gating**: the apps link to each other
  mutually (circular), and the availability design (ADR 6/11) already
  handles peers that are not up yet — dependent UI appears within one
  cache window (~5s). Healthchecks exist for observability
  (`docker compose ps`), not for startup ordering.
- **Demo external orders API**: a `mock-external` service
  (python http.server serving `docker/mock-external/orders`, the
  ADR 13 contract) is wired into tiny-orders via
  `TINY_EXTERNAL_ORDERS_URL=http://mock-external:9000`. It is not
  published to the host; remove it and point the env var at a real
  API for real use.
- **Subset deployments** work by starting only the services you need
  (`docker compose up crm`) — unavailable apps are hidden by the
  picker and dependent UI (ADR 11), no compose changes required.
- **Two URL families per app** (learned during verification): server-
  to-server calls use the internal service names (`TINY_*_URL`), while
  app-picker hrefs must be browser-reachable (`TINY_*_PUBLIC_URL`,
  defaulting to the internal URL). Every service sets the *complete*
  peer set via YAML anchors — the registry defaults point at
  127.0.0.1, which inside a container is the app itself, so any
  missing peer URL silently hides that app from the picker.
- **BuildKit cache mounts need `sharing=locked`** when compose builds
  the apps concurrently (parallel cargo processes otherwise corrupt
  the shared registry), and binaries must be copied *out* of the
  cache-mounted target dir within the same RUN step — cache mounts
  are not part of the stage snapshot, so `COPY --from=builder` cannot
  read them directly.

## Consequences

- `docker compose up --build` is the one-command demo; `docker compose
  up crm` runs a single app.
- First build compiles Rust in the builder (minutes); subsequent
  builds reuse BuildKit caches.
- `.dockerignore` excludes `target/` and local `*.db` files — local
  data is never baked into images, and build contexts stay small.
- Container ports must bind `0.0.0.0` (`TINY_ADDR`), unlike local
  processes which default to `127.0.0.1` — set per service in compose.
  *Amended by ADR 22*: the host side publishes on `127.0.0.1` only, and
  the apps refuse to start with compose's placeholder stack secret
  unless `TINY_DEV=1`. *Extended by ADR 27*: `deploy/compose.prod.yml`
  adds Caddy for TLS and the production settings; the image runs as a
  non-root user.
