#!/usr/bin/env bash
# Build the GEMINI-OS x86_64 kernel and a bootable hybrid ISO (BIOS + UEFI)
# with Limine. Outputs the ISO, its SHA256 file and a small manifest in build/.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

LIMINE_VERSION="12.12.0"
LIMINE_SHA256="112c67884dcd7c9d3c2305fa039776915ac1bd7d3eb971cb3e744ebb9218ad30"
LIMINE_URL="https://github.com/Limine-Bootloader/Limine/releases/download/v${LIMINE_VERSION}/limine-binary.tar.xz"

TARGET="x86_64-unknown-none"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1 | tr -d '\r')"
if [ -z "$VERSION" ]; then
    echo "error: cannot read workspace version from Cargo.toml" >&2
    exit 1
fi

BUILD_DIR="$ROOT/build"
LIMINE_ARCHIVE="$BUILD_DIR/limine/limine-binary.tar.xz"
LIMINE_DIR="$BUILD_DIR/limine/limine-binary"
ISO_ROOT="$BUILD_DIR/iso_root"
ISO_NAME="gemini-os-${VERSION}-x86_64.iso"
ISO="$BUILD_DIR/$ISO_NAME"
MANIFEST="$BUILD_DIR/gemini-os-${VERSION}-x86_64.manifest.txt"
XORRISO_BIN="${XORRISO:-xorriso}"

require() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "error: missing required command '$1'" >&2
        echo "       see docs/BUILD.md for the toolchain list" >&2
        exit 1
    fi
}

require cargo
require curl
require tar
require sha256sum
require make
require cc
require "$XORRISO_BIN"

# --- Limine bootloader (pinned version, verified SHA256) -------------------
mkdir -p "$BUILD_DIR/limine"
if [ ! -f "$LIMINE_ARCHIVE" ]; then
    echo "==> Downloading Limine ${LIMINE_VERSION}"
    curl -fsSL -o "$LIMINE_ARCHIVE.part" "$LIMINE_URL"
    mv "$LIMINE_ARCHIVE.part" "$LIMINE_ARCHIVE"
fi
echo "==> Verifying Limine archive checksum"
echo "${LIMINE_SHA256}  ${LIMINE_ARCHIVE}" | sha256sum -c - >/dev/null

# The official archive ships prebuilt host tools for Windows. Prefer them on
# MSYS/MinGW; on Linux and macOS build the POSIX host tool from source.
LIMINE_TOOL="$LIMINE_DIR/limine"
if [ ! -x "$LIMINE_TOOL" ] || [ ! -f "$LIMINE_DIR/limine-bios.sys" ]; then
    echo "==> Extracting and building the Limine host tool"
    rm -rf "$LIMINE_DIR"
    tar -xJf "$LIMINE_ARCHIVE" -C "$BUILD_DIR/limine"
    case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*)
        LIMINE_TOOL="$LIMINE_DIR/limine-tool-windows-x86/limine.exe"
        ;;
    *)
        make -C "$LIMINE_DIR" >/dev/null
        LIMINE_TOOL="$LIMINE_DIR/limine"
        ;;
    esac
fi
for f in limine-bios.sys limine-bios-cd.bin limine-uefi-cd.bin BOOTX64.EFI BOOTIA32.EFI; do
    if [ ! -f "$LIMINE_DIR/$f" ]; then
        echo "error: Limine archive is missing $f" >&2
        exit 1
    fi
done

# --- Kernel ----------------------------------------------------------------
echo "==> Building gemini-kernel ${VERSION} for ${TARGET}"
cargo build --locked --release -p gemini-kernel --target "$TARGET"

KERNEL="$ROOT/target/$TARGET/release/gemini-kernel"
if [ ! -f "$KERNEL" ]; then
    echo "error: kernel binary not found at $KERNEL" >&2
    exit 1
fi

# --- Ring 3 test processes (separate ELF64 executables) --------------------
echo "==> Building Ring 3 user test processes for ${TARGET}"
# rust-lld runs as a native Windows binary on MSYS and needs a Windows path.
native_path() {
    if command -v cygpath >/dev/null 2>&1; then
        cygpath -m "$1"
    else
        printf '%s' "$1"
    fi
}
USER_LINKER="$(native_path "$ROOT/services/user-selftest/linker.ld")"
if [ ! -f "$USER_LINKER" ]; then
    echo "error: user linker script not found at $USER_LINKER" >&2
    exit 1
fi
# The precompiled `core` for x86_64-unknown-none uses the kernel code model,
# so only relocation-model and the low-half linker script are overridden.
RUSTFLAGS="-C relocation-model=static -C link-arg=-T$USER_LINKER" \
    cargo build --locked --release -p gemini-user-selftest --target "$TARGET"
AI_LINKER="$(native_path "$ROOT/services/ai-service/linker.ld")"
if [ ! -f "$AI_LINKER" ]; then
    echo "error: user linker script not found at $AI_LINKER" >&2
    exit 1
fi
RUSTFLAGS="-C relocation-model=static -C link-arg=-T$AI_LINKER" \
    cargo build --locked --release -p gemini-ai-service --target "$TARGET"
for name in user-selftest user-fault ai-service; do
    if [ ! -f "$ROOT/target/$TARGET/release/$name" ]; then
        echo "error: user binary not found at target/$TARGET/release/$name" >&2
        exit 1
    fi
    file "$ROOT/target/$TARGET/release/$name" | grep -q 'ELF 64-bit LSB executable' || {
        echo "error: $name is not an ELF64 executable" >&2
        exit 1
    }
done

# --- ISO staging -----------------------------------------------------------
echo "==> Staging ISO tree"
rm -rf "$ISO_ROOT"
mkdir -p "$ISO_ROOT/boot/limine" "$ISO_ROOT/EFI/BOOT"
cp "$KERNEL" "$ISO_ROOT/boot/gemini-kernel"
cp "$ROOT/target/$TARGET/release/user-selftest" "$ISO_ROOT/boot/user-selftest.elf"
cp "$ROOT/target/$TARGET/release/user-fault" "$ISO_ROOT/boot/user-fault.elf"
cp "$ROOT/target/$TARGET/release/ai-service" "$ISO_ROOT/boot/ai-service.elf"
cp boot/limine.conf "$ISO_ROOT/boot/limine/limine.conf"
cp "$LIMINE_DIR/limine-bios.sys" "$LIMINE_DIR/limine-bios-cd.bin" \
   "$LIMINE_DIR/limine-uefi-cd.bin" "$ISO_ROOT/boot/limine/"
cp "$LIMINE_DIR/BOOTX64.EFI" "$LIMINE_DIR/BOOTIA32.EFI" "$ISO_ROOT/EFI/BOOT/"

# --- ISO creation (same flags as the Limine x86_64 template) ---------------
echo "==> Creating hybrid ISO"
rm -f "$ISO"
"$XORRISO_BIN" -as mkisofs -R -r -J -V "GEMINI_OS" \
    -b boot/limine/limine-bios-cd.bin \
    -no-emul-boot -boot-load-size 4 -boot-info-table -hfsplus \
    -apm-block-size 2048 --efi-boot boot/limine/limine-uefi-cd.bin \
    -efi-boot-part --efi-boot-image --protective-msdos-label \
    "$ISO_ROOT" -o "$ISO"
"$LIMINE_TOOL" bios-install "$ISO"

rm -rf "$ISO_ROOT"

# --- Checksums and manifest ------------------------------------------------
if [ ! -s "$ISO" ]; then
    echo "error: ISO was not created" >&2
    exit 1
fi
(cd "$BUILD_DIR" && sha256sum "$ISO_NAME" > "${ISO_NAME}.sha256")
SHA256="$(sha256sum "$ISO" | awk '{ print $1 }')"
SIZE_BYTES="$(wc -c < "$ISO" | tr -d ' ')"
BUILT_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"

cat > "$MANIFEST" <<EOF
artifact: ${ISO_NAME}
version: ${VERSION}
target: x86_64 (Limine protocol, base revision 6)
bootloader: Limine ${LIMINE_VERSION}
iso_filesystem: ISO 9660 + Rock Ridge + Joliet + El Torito (BIOS/UEFI) + HFS+
size_bytes: ${SIZE_BYTES}
sha256: ${SHA256}
built_utc: ${BUILT_UTC}
EOF

echo
echo "==> Build complete"
echo "    artifact : build/${ISO_NAME}"
echo "    version  : ${VERSION}"
echo "    size     : ${SIZE_BYTES} bytes"
echo "    sha256   : ${SHA256}"
echo "    checksum : build/${ISO_NAME}.sha256"
echo "    manifest : build/gemini-os-${VERSION}-x86_64.manifest.txt"
echo
echo "Run locally with: ./scripts/run-qemu.sh   (or ./tests/boot_qemu.sh)"
