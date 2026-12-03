#!/usr/bin/env bash
# Package the panel as a single self-contained binary. The web UI is built
# automatically (frontend/build) and embedded by the Rust build script.
#
# FEATURES="desktop" also builds in the `--desktop` Tauri window mode; the
# resulting binary then needs webkit2gtk-4.1 at runtime (Linux).
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
FEATURES=${FEATURES:-}
if [[ -n "$FEATURES" ]]; then
  cargo build --release --locked --features "$FEATURES"
else
  cargo build --release --locked
fi
mkdir -p dist/omnipal
cp target/release/omnipal README.md LICENSE .env.example dist/omnipal/
cp deploy/config.example.toml deploy/omnipal.service dist/omnipal/
tar -czf dist/omnipal-linux.tar.gz -C dist omnipal
