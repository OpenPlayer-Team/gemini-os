#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

LIMINE_VERSION="12.12.0"
LIMINE_ARCHIVE_SHA256="c79f417dbda8f431c6907f1306da83205fe4200130d7d5011786d290e860ff40"
BUILD_DIR="$ROOT/build"
LIMINE_ARCHIVE="$BUILD_DIR/limine-binary.tar.gz"
LIMINE_URL="https://github.com/Limine-Bootloader/Limine/releases/download/v${LIMINE_VERSION}/limine-binary.tar.gz"
LIMINE_DIR="$BUILD_DIR/limine"
ISO_ROOT="$BUILD_DIR/iso-root"
ISO_PATH="$BUILD_DIR/gemini-os-x86_64.iso"
KERNEL="$ROOT/target/x86_64-unknown-none/release/gemini-os-kernel"

for tool in cargo rustup curl sha256sum tar make xorriso; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "Missing required tool: $tool" >&2
        exit 1
    }
done

rustup target add x86_64-unknown-none
cargo build --release --target x86_64-unknown-none
test -s "$KERNEL"

mkdir -p "$BUILD_DIR"
curl --fail --location --retry 3 "$LIMINE_URL" --output "$LIMINE_ARCHIVE"
echo "$LIMINE_ARCHIVE_SHA256  $LIMINE_ARCHIVE" | sha256sum --check

rm -rf "$LIMINE_DIR" "$ISO_ROOT"
mkdir -p "$LIMINE_DIR" "$ISO_ROOT/boot/limine" "$ISO_ROOT/EFI/BOOT"
tar -xzf "$LIMINE_ARCHIVE" -C "$LIMINE_DIR"

find_file() {
    local name="$1"
    find "$LIMINE_DIR" -type f -name "$name" -print -quit
}

BIOS_SYS="$(find_file limine-bios.sys)"
BIOS_CD="$(find_file limine-bios-cd.bin)"
UEFI_CD="$(find_file limine-uefi-cd.bin)"
UEFI_BOOT="$(find_file BOOTX64.EFI)"

for path in "$BIOS_SYS" "$BIOS_CD" "$UEFI_CD" "$UEFI_BOOT"; do
    if [[ -z "$path" || ! -s "$path" ]]; then
        echo "Limine v${LIMINE_VERSION} archive is missing a required boot file: $path" >&2
        exit 1
    fi
done

LIMINE_FILES_DIR="$(dirname "$BIOS_SYS")"
make -C "$LIMINE_FILES_DIR"
LIMINE_TOOL="$LIMINE_FILES_DIR/limine"
if [[ -z "$LIMINE_TOOL" || ! -x "$LIMINE_TOOL" ]]; then
    echo "Could not build the Limine host utility." >&2
    exit 1
fi

install -m 0644 "$KERNEL" "$ISO_ROOT/boot/kernel.elf"
install -m 0644 "$ROOT/boot/limine/limine.conf" "$ISO_ROOT/boot/limine/limine.conf"
install -m 0644 "$BIOS_SYS" "$ISO_ROOT/boot/limine/limine-bios.sys"
install -m 0644 "$BIOS_CD" "$ISO_ROOT/boot/limine/limine-bios-cd.bin"
install -m 0644 "$UEFI_CD" "$ISO_ROOT/boot/limine/limine-uefi-cd.bin"
install -m 0644 "$UEFI_BOOT" "$ISO_ROOT/EFI/BOOT/BOOTX64.EFI"

xorriso -as mkisofs \
    -R -r -J \
    -b boot/limine/limine-bios-cd.bin \
    -no-emul-boot -boot-load-size 4 -boot-info-table \
    --efi-boot boot/limine/limine-uefi-cd.bin \
    -efi-boot-part --efi-boot-image --protective-msdos-label \
    "$ISO_ROOT" -o "$ISO_PATH"

"$LIMINE_TOOL" bios-install "$ISO_PATH"
test -s "$ISO_PATH"
echo "ISO created: $ISO_PATH"
