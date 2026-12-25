#!/usr/bin/env bash
# Create the GEMINI-OS raw disk image used by QEMU as primary master (1 MiB).
# The image is blank (unformatted): run `format` inside the GEMINI-OS terminal.
# Outputs the image, its .sha256 file and a small manifest in build/.
#
# Usage: scripts/make-disk.sh [--force]
# Set GEMINI_DISK=... to choose another output path.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)"
DISK="${GEMINI_DISK:-$ROOT/build/gemini-disk-${VERSION}.img}"
SIZE_BYTES=1048576
FORCE=0

case "${1:-}" in
    "") ;;
    --force) FORCE=1 ;;
    *)
        echo "usage: scripts/make-disk.sh [--force]" >&2
        exit 2
        ;;
esac

mkdir -p "$(dirname "$DISK")"

if [ -f "$DISK" ] && [ "$FORCE" -ne 1 ]; then
    echo "Disk image already exists: $DISK"
    echo "Use --force to recreate it (this erases the filesystem inside)."
else
    echo "==> Creating blank disk image ($SIZE_BYTES bytes)"
    truncate -s "$SIZE_BYTES" "$DISK"
fi

DISK_DIR="$(dirname "$DISK")"
DISK_NAME="$(basename "$DISK")"
(cd "$DISK_DIR" && sha256sum "$DISK_NAME" > "${DISK_NAME}.sha256")
SHA256="$(sha256sum "$DISK" | awk '{ print $1 }')"
SIZE_ACTUAL="$(wc -c < "$DISK" | tr -d ' ')"
CREATED_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
MANIFEST=""

if [ "$FORCE" -eq 1 ] || [ "$DISK" = "$ROOT/build/gemini-disk-${VERSION}.img" ]; then
    MANIFEST="$ROOT/build/gemini-disk-${VERSION}.manifest.txt"
    cat > "$MANIFEST" <<EOF
artifact: gemini-disk-${VERSION}.img
version: ${VERSION}
format: raw disk image (attached as ATA primary master)
geometry: ${SIZE_ACTUAL} bytes (2048 sectors of 512 bytes, 1024 KiB)
filesystem: none (blank; run 'format' in the GEMINI-OS terminal, GemFS v1)
size_bytes: ${SIZE_ACTUAL}
sha256: ${SHA256}
created_utc: ${CREATED_UTC}
EOF
fi

echo
echo "==> Disk image ready"
echo "    image    : $DISK"
echo "    size     : ${SIZE_ACTUAL} bytes"
echo "    sha256   : ${SHA256}"
echo "    checksum : ${DISK}.sha256"
if [ -n "$MANIFEST" ]; then
    echo "    manifest : $MANIFEST"
fi
