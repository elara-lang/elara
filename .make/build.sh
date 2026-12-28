#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../elara" && pwd)"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET_DIR="${TARGET_DIR:-$REPO_ROOT/target}"
CARGO="${CARGO:-cargo}"

echo "Building elara (debug)..."
$CARGO build --manifest-path "$ROOT_DIR/Cargo.toml"
echo "Done: $TARGET_DIR/debug/elara"
