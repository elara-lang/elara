#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET_DIR="${TARGET_DIR:-$REPO_ROOT/target}"
SRC_DIR="$TARGET_DIR/release"
HEADER="$REPO_ROOT/elara/include/elara.h"
PREFIX="${PREFIX:-$HOME/.local}"
PREFIX="${PREFIX%/}"

require_artifact() {
    local path="$1"
    local kind="$2"
    if [ ! -e "$path" ]; then
        echo "error: missing $kind: $path" >&2
        echo "hint:  run make build-linux first" >&2
        exit 1
    fi
}

for bin in elara elarac; do
    require_artifact "$SRC_DIR/$bin" binary
    if [ ! -x "$SRC_DIR/$bin" ]; then
        echo "error: missing binary: $SRC_DIR/$bin" >&2
        echo "hint:  run make build-linux first" >&2
        exit 1
    fi
done

require_artifact "$SRC_DIR/libelara.a" library
require_artifact "$SRC_DIR/libelara.so" library
require_artifact "$HEADER" header

run_install() {
    local mode="$1"
    local src="$2"
    local dest="$3"
    local dest_dir
    dest_dir="$(dirname "$dest")"
    if [ -w "$dest_dir" ] || { [ ! -e "$dest_dir" ] && [ -w "$PREFIX" ]; } || { [ ! -e "$PREFIX" ] && [ -w "$(dirname "$PREFIX")" ]; }; then
        install -D -m "$mode" "$src" "$dest"
    else
        sudo install -D -m "$mode" "$src" "$dest"
    fi
}

run_install 755 "$SRC_DIR/elara" "$PREFIX/bin/elara"
run_install 755 "$SRC_DIR/elarac" "$PREFIX/bin/elarac"
run_install 644 "$SRC_DIR/libelara.a" "$PREFIX/lib/libelara.a"
run_install 755 "$SRC_DIR/libelara.so" "$PREFIX/lib/libelara.so"
run_install 644 "$HEADER" "$PREFIX/include/elara.h"
