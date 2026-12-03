# syntax=docker/dockerfile:1
# The OmniPal panel: one executable serving the web UI and the API, running
# game servers as psp-palworld-server containers through the host's Docker
# daemon (socket mounted at /var/run/docker.sock).
#
#   docker build -t omnipal:latest .
#   docker compose up -d
FROM node:22-bookworm-slim AS ui
WORKDIR /frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/ ./
RUN cp vite.config.example.ts vite.config.ts && npm run build

FROM rust:1.90-bookworm AS build
WORKDIR /build
ENV OMNI_SKIP_FRONTEND_BUILD=1
COPY Cargo.toml Cargo.lock ./
COPY backend/omnipal-core/Cargo.toml backend/omnipal-core/Cargo.toml
COPY backend/omnipal-server/Cargo.toml backend/omnipal-server/Cargo.toml
COPY backend/omnipal-api/Cargo.toml backend/omnipal-api/Cargo.toml
# Pre-build the dependency graph against stub sources so later source-only
# changes reuse the cached dependency artifacts. uesave-rs is vendored from
# git and its Cargo.toml lives in the lockfile, so stub the workspace first
# and let cargo fetch the rest.
RUN mkdir -p backend/omnipal-core/src backend/omnipal-server/src backend/omnipal-api/src \
    && echo "" > backend/omnipal-core/src/lib.rs \
    && echo "" > backend/omnipal-server/src/lib.rs \
    && echo "" > backend/omnipal-api/src/lib.rs \
    && echo "fn main() {}" > backend/omnipal-api/src/main.rs \
    && cargo fetch --locked \
    && cargo build --release --locked --bin omnipal --bin opctl \
    && rm -rf backend/omnipal-core/src backend/omnipal-server/src backend/omnipal-api/src target/release/omnipal target/release/opctl
COPY backend/omnipal-core/src backend/omnipal-core/src
COPY backend/omnipal-server/src backend/omnipal-server/src
COPY backend/omnipal-api/src backend/omnipal-api/src
# openapi.json is include_str!'d from api/router.rs, so it must exist for the
# build even though src/ above is replaced by dummies in the deps stage.
COPY backend/omnipal-api/openapi.json backend/omnipal-api/openapi.json
# The build script lives at the crate root, outside src/, so it needs its own
# COPY (touching it would create an empty file and fail cargo's auto-detect).
COPY backend/omnipal-api/build.rs backend/omnipal-api/build.rs
COPY --from=ui /frontend/build frontend/build
RUN touch backend/omnipal-core/src/lib.rs backend/omnipal-server/src/lib.rs backend/omnipal-api/src/lib.rs backend/omnipal-api/src/main.rs frontend/build/index.html \
    && cargo build --release --locked --bin omnipal --bin opctl

FROM debian:bookworm-slim AS runtime
# docker CLI + ca-certificates for the panel's docker calls (game containers
# run through the host daemon); curl for the healthcheck. psp's own image
# provides everything the game needs.
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates libstdc++6 curl docker-cli \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home omni \
    && mkdir -p /data /opt/psp-palworld-server \
    && chown -R omni:omni /data
# The vendored psp-palworld-server tree: the build context for the
# omnipal-palworld image the panel builds when missing.
COPY --chown=omni:omni deploy/palworld /opt/psp-palworld-server
COPY --from=build /build/target/release/omnipal /usr/local/bin/omnipal
COPY --from=build /build/target/release/opctl /usr/local/bin/opctl
ENV DATA_DIR=/data \
    PSP_DIR=/opt/psp-palworld-server \
    OMNI_PORT=17754
WORKDIR /data
USER omni
EXPOSE 17754
# Healthcheck covers the panel only: game containers report their own state.
HEALTHCHECK --interval=30s --timeout=3s --start-period=15s \
    CMD curl -fsS http://127.0.0.1:17754/health || exit 1
ENTRYPOINT ["/usr/local/bin/omnipal"]
