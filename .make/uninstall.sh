#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
DEST="${PREFIX%/}/bin"

remove_binary() {
    local target="$DEST/$1"
    if [ ! -e "$target" ]; then
        return 0
    fi
    if [ -w "$DEST" ] || [ -w "$target" ]; then
        rm -f "$target"
    else
        sudo rm -f "$target"
    fi
}

remove_binary elara
remove_binary elarac
