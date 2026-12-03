# syntax=docker/dockerfile:1
# The OmniPal panel: one executable serving the web UI and the API, running
# game servers as psp-palworld-server containers through the host's Docker
# daemon (socket mounted at /var/run/docker.sock).
#
#   docker build -t omnipal:latest .
#   docker compose up -d
#
# The image starts as root so deploy/docker-entrypoint.sh can map the
# `omni` user onto PUID/PGID and the host docker group (same model as
# psp-palworld-server's own image), then drops to omni for the panel.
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
COPY backend/opctl/Cargo.toml backend/opctl/Cargo.toml
# Pre-build the dependency graph against stub sources so later source-only
# changes reuse the cached dependency artifacts. Every workspace member must
# be present (cargo resolves the full member list), so each gets a stub.
RUN mkdir -p backend/omnipal-core/src backend/omnipal-server/src backend/omnipal-api/src backend/opctl/src \
    && echo "" > backend/omnipal-core/src/lib.rs \
    && echo "" > backend/omnipal-server/src/lib.rs \
    && echo "" > backend/omnipal-api/src/lib.rs \
    && echo "fn main() {}" > backend/omnipal-api/src/main.rs \
    && echo "fn main() {}" > backend/opctl/src/main.rs \
    && cargo build --release --locked --bin omnipal --bin opctl \
    && rm -rf backend/omnipal-core/src backend/omnipal-server/src backend/omnipal-api/src backend/opctl/src \
           target/release/omnipal target/release/opctl
COPY backend/omnipal-core/src backend/omnipal-core/src
COPY backend/omnipal-server/src backend/omnipal-server/src
COPY backend/omnipal-api/src backend/omnipal-api/src
COPY backend/opctl/src backend/opctl/src
# openapi.json is include_str!'d from api/router.rs, so it must exist for the
# build even though src/ above is replaced by dummies in the deps stage.
COPY backend/omnipal-api/openapi.json backend/omnipal-api/openapi.json
# The build script lives at the crate root, outside src/, so it needs its own
# COPY (touching it would create an empty file and fail cargo's auto-detect).
COPY backend/omnipal-api/build.rs backend/omnipal-api/build.rs
COPY --from=ui /frontend/build frontend/build
RUN touch backend/omnipal-core/src/lib.rs backend/omnipal-server/src/lib.rs backend/omnipal-api/src/lib.rs backend/omnipal-api/src/main.rs backend/opctl/src/main.rs frontend/build/index.html \
    && cargo build --release --locked --bin omnipal --bin opctl

FROM debian:bookworm-slim AS runtime
# Docker's static CLI (pinned, checksum-verified): the panel drives the host
# daemon through the mounted socket, so no daemon is installed here. psp's own
# image provides everything the game needs. curl is for the healthcheck,
# util-linux provides setpriv for the entrypoint's user drop.
ARG DOCKER_CLI_VERSION=27.5.1
ARG DOCKER_CLI_SHA256=4f798b3ee1e0140eab5bf30b0edc4e84f4cdb53255a429dc3bbae9524845d640
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates libstdc++6 curl util-linux \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home omni \
    && mkdir -p /data /opt/psp-palworld-server /tmp/docker-cli \
    && curl -fsSL "https://download.docker.com/linux/static/stable/x86_64/docker-${DOCKER_CLI_VERSION}.tgz" \
        -o /tmp/docker-cli/docker.tgz \
    && echo "${DOCKER_CLI_SHA256}  /tmp/docker-cli/docker.tgz" | sha256sum -c - \
    && tar -xzf /tmp/docker-cli/docker.tgz -C /tmp/docker-cli docker/docker \
    && install -m 0755 /tmp/docker-cli/docker/docker /usr/local/bin/docker \
    && rm -rf /tmp/docker-cli \
    && docker --version \
    && chown -R omni:omni /data
# The vendored psp-palworld-server tree: the build context for the
# omnipal-palworld image the panel builds when missing.
COPY --chown=omni:omni deploy/palworld /opt/psp-palworld-server
COPY --from=build /build/target/release/omnipal /usr/local/bin/omnipal
COPY --from=build /build/target/release/opctl /usr/local/bin/opctl
COPY deploy/docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh
# (chmod in a RUN step: `COPY --chmod` needs BuildKit, and plain `docker
# build` on minimal installs still ships the legacy builder.)
RUN chmod 0755 /usr/local/bin/docker-entrypoint.sh
ENV DATA_DIR=/data \
    PSP_DIR=/opt/psp-palworld-server \
    OMNI_PORT=17754 \
    PUID=1000 PGID=1000
WORKDIR /data
EXPOSE 17754
# Healthcheck covers the panel only: game containers report their own state.
HEALTHCHECK --interval=30s --timeout=3s --start-period=15s \
    CMD curl -fsS http://127.0.0.1:17754/health || exit 1
ENTRYPOINT ["/usr/local/bin/docker-entrypoint.sh"]
CMD ["omnipal"]
