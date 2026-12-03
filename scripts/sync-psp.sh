#!/usr/bin/env bash
# Re-vendor deploy/palworld from upstream psp-palworld-server.
#
#   scripts/sync-psp.sh            # re-vendor at the currently pinned commit
#   scripts/sync-psp.sh <commit>   # re-vendor at (and re-pin to) <commit>
#
# Refuses to run when deploy/palworld carries local modifications, so an
# accidental fork of the game image can never happen silently.
set -euo pipefail

REPO_URL="https://github.com/oMaN-Rod/psp-palworld-server.git"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="$ROOT/deploy/palworld"
PIN_FILE="$TARGET/PSP_SOURCE.md"

current_pin() {
    sed -n 's/^| Pinned commit | `\([0-9a-f]*\)` |$/\1/p' "$PIN_FILE"
}

OLD_PIN="$(current_pin)"
NEW_PIN="${1:-$OLD_PIN}"
if [[ ! "$NEW_PIN" =~ ^[0-9a-f]{40}$ ]]; then
    echo "error: '$NEW_PIN' is not a full 40-hex commit sha" >&2
    exit 1
fi

# A re-pin needs the doc updated; refuse when the tree is dirty so the two
# always move together.
if ! git -C "$ROOT" diff --quiet "$TARGET" || ! git -C "$ROOT" diff --cached --quiet "$TARGET"; then
    echo "error: deploy/palworld has local modifications; commit or revert them first" >&2
    exit 1
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
git clone --quiet "$REPO_URL" "$WORK/upstream"
git -C "$WORK/upstream" checkout --quiet "$NEW_PIN"

echo "re-vendoring at $NEW_PIN (was $OLD_PIN)"
mkdir -p "$TARGET"
for entry in Dockerfile docker-compose.yml scripts .dockerignore .gitattributes .gitignore; do
    rm -rf "$TARGET/$entry"
    cp -r "$WORK/upstream/$entry" "$TARGET/$entry"
done

# Update the pin in PSP_SOURCE.md and the Rust constants.
sed -i "s/$OLD_PIN/$NEW_PIN/g" "$PIN_FILE"
sed -i "s/$OLD_PIN/$NEW_PIN/g" "$ROOT/backend/omnipal-core/src/config/model.rs"

echo "done. Diff-check and update UE4SS_VERSION notes if upstream moved it:"
echo "  git -C $ROOT diff deploy/palworld backend/omnipal-core/src/config/model.rs"
