#!/usr/bin/env bash
# Boot the GEMINI-OS ISO in QEMU.
# Extra arguments are passed to qemu-system-x86_64. Set QEMU=... to override
# the emulator binary, or GEMINI_ISO=... to use a different ISO.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)"
ISO="${GEMINI_ISO:-$ROOT/build/gemini-os-${VERSION}-x86_64.iso}"
QEMU_BIN="${QEMU:-qemu-system-x86_64}"

if ! command -v "$QEMU_BIN" >/dev/null 2>&1; then
    echo "error: '$QEMU_BIN' not found; install QEMU (see docs/BUILD.md)" >&2
    exit 1
fi
if [ ! -f "$ISO" ]; then
    echo "error: ISO not found at $ISO; run scripts/build-iso.sh first" >&2
    exit 1
fi

echo "Booting $ISO with $QEMU_BIN (kernel serial log on stdio, framebuffer in a window when a display is available)"

if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
    exec "$QEMU_BIN" -m 512M -cdrom "$ISO" -boot d -vga std -nic none -serial stdio "$@"
else
    echo "No graphical display detected: using -display none (serial console only)."
    exec "$QEMU_BIN" -m 512M -cdrom "$ISO" -boot d -display none -vga std -nic none -serial stdio "$@"
fi
