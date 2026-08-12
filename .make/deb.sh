#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../elara" && pwd)"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET_DIR="${TARGET_DIR:-$REPO_ROOT/target}"
SRC_DIR="$TARGET_DIR/release"
HEADER="$ROOT_DIR/include/elara.h"
DIST_DIR="$REPO_ROOT/dist"
STAGE="$DIST_DIR/deb-root"

PACKAGE_NAME="${PACKAGE_NAME:-elara}"
VERSION="${VERSION:-1.0.0}"
ARCH="$(dpkg --print-architecture 2>/dev/null || echo amd64)"
MAINTAINER="${MAINTAINER:-$(git -C "$REPO_ROOT" config user.email 2>/dev/null || echo "unknown@localhost")}"
MAINTAINER_NAME="${MAINTAINER_NAME:-$(git -C "$REPO_ROOT" config user.name 2>/dev/null || echo "Unknown")}"
DESCRIPTION="${DESCRIPTION:-Elara programming language toolchain}"

for bin in elara elarac; do
    if [ ! -x "$SRC_DIR/$bin" ]; then
        echo "error: missing binary: $SRC_DIR/$bin" >&2
        echo "hint:  run make build-linux first" >&2
        exit 1
    fi
done

for lib in libelara.a libelara.so; do
    if [ ! -f "$SRC_DIR/$lib" ]; then
        echo "error: missing library: $SRC_DIR/$lib" >&2
        echo "hint:  run make build-linux first" >&2
        exit 1
    fi
done

if [ ! -f "$HEADER" ]; then
    echo "error: missing header: $HEADER" >&2
    exit 1
fi

if ! command -v dpkg-deb >/dev/null 2>&1; then
    echo "error: dpkg-deb not found (install dpkg)" >&2
    exit 1
fi

rm -rf "$STAGE"
trap 'rm -rf "$STAGE"' EXIT

install -D -m 755 "$SRC_DIR/elara" "$STAGE/usr/bin/elara"
install -D -m 755 "$SRC_DIR/elarac" "$STAGE/usr/bin/elarac"
install -D -m 644 "$SRC_DIR/libelara.a" "$STAGE/usr/lib/libelara.a"
install -D -m 755 "$SRC_DIR/libelara.so" "$STAGE/usr/lib/libelara.so"
install -D -m 644 "$HEADER" "$STAGE/usr/include/elara.h"
mkdir -p "$STAGE/DEBIAN"

cat >"$STAGE/DEBIAN/control" <<EOF
Package: ${PACKAGE_NAME}
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Maintainer: ${MAINTAINER_NAME} <${MAINTAINER}>
Description: ${DESCRIPTION}
EOF

OUT="$DIST_DIR/${PACKAGE_NAME}_${VERSION}_${ARCH}.deb"
mkdir -p "$DIST_DIR"
dpkg-deb --root-owner-group --build "$STAGE" "$OUT"
rm -rf "$STAGE"
trap - EXIT

echo "Package ready: $OUT"
echo "Install manually with: sudo dpkg -i $OUT"
