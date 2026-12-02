#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

if [ ! -x target/release/elara ] || [ ! -x target/release/elarac ] || [ ! -f target/release/libelara.a ]; then
    make build-linux
fi

unset ELARA_PATH
export ELARA_SYS_INI=""

TMP="$(mktemp -d)"
cleanup() {
    rm -rf "$TMP"
}
trap cleanup EXIT

for f in demos/0[1-8]_*.ela; do
    out_src="$(./target/release/elara --lib demos "$f")"
    ./target/release/elarac -o "$TMP/$(basename "$f" .ela).elac" "$f"
    out_bin="$(./target/release/elara --lib demos "$TMP/$(basename "$f" .ela).elac")"
    if [ "$out_src" != "$out_bin" ]; then
        echo "source/AOT mismatch for $f" >&2
        exit 1
    fi
done

CC="${CC:-cc}"
"$CC" -std=c99 -Wall -Wextra -Werror -Ielara/include demos/09_c_ffi_sandbox_host.c target/release/libelara.a -lm -lpthread -ldl -o "$TMP/elara_ffi_demo"
"$TMP/elara_ffi_demo" >/dev/null

mkdir -p "$TMP/elara_native"
"$CC" -shared -fPIC -Ielara/include demos/10_native_library.c -o "$TMP/elara_native/native_demo.so"
native_output="$(./target/release/elara --lib "$TMP/elara_native" demos/10_native_library.ela)"
if [ "$native_output" != "native value=42 message=hello, Elara" ]; then
    echo "unexpected native demo output: $native_output" >&2
    exit 1
fi

if sandbox_output="$(./target/release/elara --sandbox --lib "$TMP/elara_native" demos/10_native_library.ela 2>&1 >/dev/null)"; then
    echo "sandbox unexpectedly loaded native_demo" >&2
    exit 1
fi
case "$sandbox_output" in
    *"Module not found: 'native_demo'"*) ;;
    *)
        echo "unexpected sandbox error: $sandbox_output" >&2
        exit 1
        ;;
esac

printf '%s\n' "All 10 Elara demos passed (source + AOT .elac + C99 FFI + native library)"
