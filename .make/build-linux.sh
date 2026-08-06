#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../elara" && pwd)"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET_DIR="${TARGET_DIR:-$REPO_ROOT/target}"
CARGO="${CARGO:-cargo}"

echo "Building elara (release)..."
$CARGO build --release --manifest-path "$ROOT_DIR/Cargo.toml"
$CARGO rustc --release --bin elara --manifest-path "$ROOT_DIR/Cargo.toml" -- -C link-arg=-Wl,--export-dynamic

for artifact in \
    "$TARGET_DIR/release/elara" \
    "$TARGET_DIR/release/elarac" \
    "$TARGET_DIR/release/libelara.a" \
    "$TARGET_DIR/release/libelara.so"
do
    if [ ! -f "$artifact" ]; then
        echo "Missing release artifact: $artifact" >&2
        exit 1
    fi
done

echo "Done: $TARGET_DIR/release/elara"
