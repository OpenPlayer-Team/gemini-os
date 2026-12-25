#!/usr/bin/env bash
# Automated QEMU boot test for GEMINI-OS 0.1.0 (x86_64, Limine).
#
# Usage:
#   tests/boot_qemu.sh              # legacy BIOS boot (SeaBIOS)
#   tests/boot_qemu.sh uefi         # UEFI boot (OVMF/EDK2 on Q35)
#
# The chosen ISO is booted headless, the serial log is captured under
# build/logs/ and the boot markers are verified with a hard timeout.
# Exit status 0 means every check passed.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)"
FW="${1:-${GEMINI_FW:-bios}}"

case "$FW" in
    bios)
        DEFAULT_LOG="$ROOT/build/logs/qemu-boot.log"
        EXPECT_FW="Firmware: x86 BIOS"
        ;;
    uefi)
        DEFAULT_LOG="$ROOT/build/logs/qemu-boot-uefi.log"
        EXPECT_FW="Firmware: EFI64"
        ;;
    *)
        echo "error: firmware must be 'bios' or 'uefi' (got '$FW')" >&2
        exit 2
        ;;
esac

ISO="${GEMINI_ISO:-$ROOT/build/gemini-os-${VERSION}-x86_64.iso}"
LOG="${QEMU_LOG:-$DEFAULT_LOG}"
QEMU_BIN="${QEMU:-qemu-system-x86_64}"
TIMEOUT="${QEMU_TIMEOUT:-60}"

if ! command -v "$QEMU_BIN" >/dev/null 2>&1; then
    echo "error: '$QEMU_BIN' not found; install QEMU (see docs/BUILD.md)" >&2
    exit 2
fi
if [ ! -f "$ISO" ]; then
    echo "error: ISO not found at $ISO; run scripts/build-iso.sh first" >&2
    exit 2
fi

find_first() {
    for candidate in "$@"; do
        if [ -f "$candidate" ]; then
            printf '%s\n' "$candidate"
            return 0
        fi
    done
    return 1
}

QEMU_ARGS=(-cdrom "$ISO" -boot d -display none -vga std -monitor none -nic none -no-reboot)
if [ "$FW" = "uefi" ]; then
    OVMF_CODE="${OVMF_CODE:-$(find_first \
        /usr/share/OVMF/OVMF_CODE_4M.fd \
        /usr/share/OVMF/OVMF_CODE.fd \
        /usr/share/edk2/ovmf/OVMF_CODE.fd \
        /usr/share/edk2/x64/OVMF_CODE.4m.fd \
        /usr/share/qemu/edk2-x86_64-code.fd || true)}"
    OVMF_VARS="${OVMF_VARS:-$(find_first \
        /usr/share/OVMF/OVMF_VARS_4M.fd \
        /usr/share/OVMF/OVMF_VARS.fd \
        /usr/share/edk2/ovmf/OVMF_VARS.fd \
        /usr/share/edk2/x64/OVMF_VARS.4m.fd \
        /usr/share/qemu/edk2-x86_64-vars.fd || true)}"
    if [ -z "$OVMF_CODE" ] || [ -z "$OVMF_VARS" ] || [ ! -f "$OVMF_CODE" ] || [ ! -f "$OVMF_VARS" ]; then
        echo "error: OVMF firmware not found for the UEFI test" >&2
        echo "       install the 'ovmf' package or set OVMF_CODE and OVMF_VARS" >&2
        exit 2
    fi
    mkdir -p "$ROOT/build"
    cp "$OVMF_VARS" "$ROOT/build/ovmf-vars.fd"
    QEMU_ARGS=(-machine q35 -m 512M "${QEMU_ARGS[@]}"
        -drive "if=pflash,format=raw,unit=0,readonly=on,file=$OVMF_CODE"
        -drive "if=pflash,format=raw,unit=1,file=$ROOT/build/ovmf-vars.fd")
else
    QEMU_ARGS=(-m 256M "${QEMU_ARGS[@]}")
fi

mkdir -p "$(dirname "$LOG")"
rm -f "$LOG"

echo "==> Booting $ISO in QEMU [${FW}] (timeout ${TIMEOUT}s, serial log: $LOG)"
"$QEMU_BIN" "${QEMU_ARGS[@]}" -serial "file:$LOG" &
QEMU_PID=$!

cleanup() {
    if kill -0 "$QEMU_PID" 2>/dev/null; then
        kill "$QEMU_PID" 2>/dev/null || true
        wait "$QEMU_PID" 2>/dev/null || true
    fi
}
trap cleanup EXIT

boot_ok=0
timed_out=0
deadline=$((SECONDS + TIMEOUT))
while kill -0 "$QEMU_PID" 2>/dev/null; do
    if grep -aq "GEMINI-OS:BOOT_OK" "$LOG" 2>/dev/null; then
        boot_ok=1
        sleep 0.2
        break
    fi
    if [ "$SECONDS" -ge "$deadline" ]; then
        timed_out=1
        break
    fi
    sleep 0.2
done
if [ "$boot_ok" -eq 0 ] && kill -0 "$QEMU_PID" 2>/dev/null; then
    if grep -aq "GEMINI-OS:BOOT_OK" "$LOG" 2>/dev/null; then
        boot_ok=1
    fi
fi
cleanup
trap - EXIT

failures=0
check_has() {
    if grep -aFq -- "$1" "$LOG" 2>/dev/null; then
        echo "  PASS  contains: $1"
    else
        echo "  FAIL  missing:  $1"
        failures=$((failures + 1))
    fi
}
check_has_not() {
    if grep -aFq -- "$1" "$LOG" 2>/dev/null; then
        echo "  FAIL  unexpected: $1"
        failures=$((failures + 1))
    else
        echo "  PASS  absent:   $1"
    fi
}

echo "==> Checking serial log"
check_has "GEMINI-OS:BOOT_OK version=${VERSION} arch=x86_64 mode=console"
check_has "Limine handoff: Limine"
check_has "protocol base revision 6"
check_has "Kernel cmdline: gemini.mode=console"
check_has "$EXPECT_FW"
check_has "Serial COM1: 16550 UART, 115200 8N1, loopback passed"
check_has "Framebuffer: "
check_has "32 bpp RGB"
check_has "HHDM: direct map offset 0x"
check_has "Memory map: "
check_has "MiB usable"
check_has "Kernel: GEMINI-OS ${VERSION} x86_64, panic handler active"
check_has "Interrupts: masked"
check_has_not "GEMINI-OS:PANIC"
check_has_not "GEMINI-OS:BOOT_FAIL"
check_has_not "WARN:"
check_has_not "loopback FAILED"

if [ "$timed_out" -eq 1 ]; then
    echo "==> TIMEOUT: no BOOT_OK marker within ${TIMEOUT}s"
fi

echo
echo "===== serial log ($LOG) ====="
if [ -s "$LOG" ]; then
    # Strip CR and ANSI escape sequences (OVMF writes its console to COM1).
    tr -d '\r' < "$LOG" | sed -E 's/\x1b\[[0-9;?]*[A-Za-z]//g'
else
    echo "(empty serial log)"
fi
echo "============================="

if [ "$failures" -ne 0 ] || [ "$boot_ok" -ne 1 ]; then
    echo "RESULT: QEMU boot test FAILED [${FW}] ($failures failed checks, boot_ok=$boot_ok, timed_out=$timed_out)"
    exit 1
fi
echo "RESULT: QEMU boot test PASSED [${FW}] (${VERSION}, x86_64)"
