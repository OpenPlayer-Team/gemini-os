#!/usr/bin/env bash
set -euo pipefail
cd /mnt/d/dev/OS/GeminiOS
VERSION="0.5.0"
BUILD_DIR="/mnt/d/dev/OS/GeminiOS/build"
ISO_ROOT="$BUILD_DIR/iso_root"
ISO="$BUILD_DIR/gemini-os-${VERSION}-x86_64.iso"
LIMINE_DIR="$BUILD_DIR/limine/limine-binary"
TARGET="x86_64-unknown-none"

echo "==> Staging ISO tree"
rm -rf "$ISO_ROOT"
mkdir -p "$ISO_ROOT/boot/limine" "$ISO_ROOT/EFI/BOOT"
cp "target/$TARGET/release/gemini-kernel" "$ISO_ROOT/boot/gemini-kernel"
cp "target/$TARGET/release/user-selftest" "$ISO_ROOT/boot/user-selftest.elf"
cp "target/$TARGET/release/user-fault" "$ISO_ROOT/boot/user-fault.elf"
cp "target/$TARGET/release/ai-service" "$ISO_ROOT/boot/ai-service.elf"
cp boot/limine.conf "$ISO_ROOT/boot/limine/limine.conf"
cp "$LIMINE_DIR/limine-bios.sys" "$LIMINE_DIR/limine-bios-cd.bin" "$LIMINE_DIR/limine-uefi-cd.bin" "$ISO_ROOT/boot/limine/"
cp "$LIMINE_DIR/BOOTX64.EFI" "$LIMINE_DIR/BOOTIA32.EFI" "$ISO_ROOT/EFI/BOOT/"
echo "==> ISO tree staged"

echo "==> Creating hybrid ISO"
rm -f "$ISO"
xorriso -as mkisofs -R -r -J -V "GEMINI_OS" \
    -b boot/limine/limine-bios-cd.bin \
    -no-emul-boot -boot-load-size 4 -boot-info-table -hfsplus \
    -apm-block-size 2048 --efi-boot boot/limine/limine-uefi-cd.bin \
    -efi-boot-part --efi-boot-image --protective-msdos-label \
    "$ISO_ROOT" -o "$ISO"
"$LIMINE_DIR/limine" bios-install "$ISO"
rm -rf "$ISO_ROOT"

echo "==> ISO created: $ISO"
ls -la "$ISO"
sha256sum "$ISO"
