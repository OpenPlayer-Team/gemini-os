#!/usr/bin/env bash
# Thin wrapper: the QEMU desktop screenshot test is implemented in Python so
# it runs identically on Linux, macOS and Windows/MSYS hosts.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec python3 "$ROOT/tests/desktop_qemu.py" "$@"
