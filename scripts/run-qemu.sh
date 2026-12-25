#!/usr/bin/env bash
# Boot the GEMINI-OS ISO in QEMU with a raw ATA disk as primary master and an
# Intel e1000 NIC on QEMU user-mode networking. Extra arguments are passed to
# qemu-system-x86_64. Set QEMU=... to override the emulator binary,
# GEMINI_ISO=... / GEMINI_DISK=... to change the images and
# GEMINI_HOSTFWD_PORT=... (default 18080) to change the host port forwarded to
# the in-guest HTTP service on TCP 8080. A missing disk image is created blank
# (1 MiB); run `format` in the GEMINI-OS terminal before file commands.
# The guest gets 10.0.2.15/24 via DHCP (gateway 10.0.2.2, DNS 10.0.2.3).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)"
ISO="${GEMINI_ISO:-$ROOT/build/gemini-os-${VERSION}-x86_64.iso}"
DISK="${GEMINI_DISK:-$ROOT/build/gemini-disk-${VERSION}.img}"
QEMU_BIN="${QEMU:-qemu-system-x86_64}"
HOSTFWD_PORT="${GEMINI_HOSTFWD_PORT:-18080}"

if ! command -v "$QEMU_BIN" >/dev/null 2>&1; then
    echo "error: '$QEMU_BIN' not found; install QEMU (see docs/BUILD.md)" >&2
    exit 1
fi
if [ ! -f "$ISO" ]; then
    echo "error: ISO not found at $ISO; run scripts/build-iso.sh first" >&2
    exit 1
fi
if [ ! -f "$DISK" ]; then
    echo "Disk image not found at $DISK; creating a blank 1 MiB image."
    GEMINI_DISK="$DISK" "$ROOT/scripts/make-disk.sh" >/dev/null
fi

QEMU_ARGS=(
    -m 512M
    -cdrom "$ISO" -boot d
    -drive "file=$DISK,format=raw,if=none,id=gd"
    -device "ide-hd,drive=gd,bus=ide.0,unit=0"
    -vga std -serial stdio
    -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:${HOSTFWD_PORT}-:8080"
    -device "e1000,netdev=n0,romfile="
)

echo "Booting $ISO with $QEMU_BIN (kernel serial log on stdio, framebuffer in a window when a display is available)"
echo "Disk: $DISK (ATA primary master, raw)"
echo "Network: e1000 user mode, DHCP 10.0.2.15/24, http://127.0.0.1:${HOSTFWD_PORT}/ -> guest TCP 8080"

if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
    exec "$QEMU_BIN" "${QEMU_ARGS[@]}" "$@"
else
    echo "No graphical display detected: using -display none (serial console only)."
    exec "$QEMU_BIN" -display none "${QEMU_ARGS[@]}" "$@"
fi
