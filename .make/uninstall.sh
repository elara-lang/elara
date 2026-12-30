#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
PREFIX="${PREFIX%/}"

remove_path() {
    local target="$1"
    if [ ! -e "$target" ]; then
        return 0
    fi
    local dest_dir
    dest_dir="$(dirname "$target")"
    if [ -w "$dest_dir" ] || [ -w "$target" ]; then
        rm -f "$target"
    else
        sudo rm -f "$target"
    fi
}

remove_path "$PREFIX/bin/elara"
remove_path "$PREFIX/bin/elarac"
remove_path "$PREFIX/lib/libelara.a"
remove_path "$PREFIX/lib/libelara.so"
remove_path "$PREFIX/include/elara.h"
