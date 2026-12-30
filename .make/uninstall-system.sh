#!/usr/bin/env bash
set -euo pipefail

PREFIX=/usr/local exec "$(cd "$(dirname "$0")" && pwd)/uninstall.sh"
