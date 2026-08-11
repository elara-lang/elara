#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET_DIR="${TARGET_DIR:-$REPO_ROOT/target}"
SRC_DIR="$TARGET_DIR/release"
PREFIX="${PREFIX:-$HOME/.local}"
DEST="${PREFIX%/}/bin"

for bin in elara elarac; do
    if [ ! -x "$SRC_DIR/$bin" ]; then
        echo "error: missing binary: $SRC_DIR/$bin" >&2
        echo "hint:  run make build-linux first" >&2
        exit 1
    fi
done

install_binary() {
    local src="$1"
    local name="$2"
    if [ -w "$DEST" ] || { [ ! -e "$DEST" ] && [ -w "$PREFIX" ]; }; then
        install -D -m 755 "$src" "$DEST/$name"
    else
        sudo install -D -m 755 "$src" "$DEST/$name"
    fi
}

install_binary "$SRC_DIR/elara" elara
install_binary "$SRC_DIR/elarac" elarac
