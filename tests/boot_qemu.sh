#!/usr/bin/env bash
# Automated QEMU boot + interactive terminal test for GEMINI-OS 0.3.0 (x86_64).
#
# Usage:
#   tests/boot_qemu.sh              # legacy BIOS boot (SeaBIOS)
#   tests/boot_qemu.sh uefi         # UEFI boot (OVMF/EDK2 on Q35)
#
# The chosen ISO is booted headless and the serial log is captured under
# build/logs/. Once GEMINI-OS:BOOT_OK appears, the test drives the PS/2
# keyboard through the QEMU monitor (sendkey):
#   1. "geminix" + Backspace + Enter      -> Console input "gemini" (unknown command)
#   2. "hlp", Left, Left, "e" + Enter     -> left-arrow editing runs "help"
#   3. "elp", Home, "h", End + Enter      -> Home/End run "help" again
#   4. real commands: mem, echo alpha beta, ticks, uptime, version
#   5. Up/Up/Down/Down history browsing, then "history"
#   6. "clear" + help/mem/uptime, optional screendump
#   7. 30 empty lines overflow the 45-row grid, then "ticks" still works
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
KEY_TIMEOUT="${QEMU_KEY_TIMEOUT:-20}"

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

QEMU_ARGS=(-cdrom "$ISO" -boot d -display none -vga std -nic none -no-reboot)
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

# Start QEMU with a telnet monitor on localhost so the test can inject PS/2
# keys with `sendkey`. The port is random by default; set QEMU_MONITOR_PORT to
# force one.
PORT="${QEMU_MONITOR_PORT:-0}"
start_qemu() {
    local attempt
    for attempt in 1 2 3; do
        if [ "$PORT" -eq 0 ] || [ -z "${QEMU_MONITOR_PORT:-}" ]; then
            PORT=$(( 20000 + RANDOM % 20000 ))
        fi
        "$QEMU_BIN" "${QEMU_ARGS[@]}" \
            -monitor "telnet:127.0.0.1:$PORT,server=on,wait=off" \
            -serial "file:$LOG" &
        QEMU_PID=$!
        sleep 0.5
        if kill -0 "$QEMU_PID" 2>/dev/null; then
            return 0
        fi
        wait "$QEMU_PID" 2>/dev/null || true
        if [ -n "${QEMU_MONITOR_PORT:-}" ]; then
            break
        fi
    done
    echo "error: cannot start QEMU (monitor port $PORT busy?)" >&2
    return 1
}

monitor_send() {
    local cmd="$1"
    exec 3<>"/dev/tcp/127.0.0.1/$PORT" 2>/dev/null || return 1
    printf '%s\r\n' "$cmd" >&3
    sleep 0.05
    exec 3>&-
}

# Send a list of QEMU key names (for example: type_keys h i ret).
type_keys() {
    local key
    for key in "$@"; do
        monitor_send "sendkey $key" || true
        sleep 0.10
    done
}

# Wait until a literal string appears in the serial log (up to KEY_TIMEOUT).
wait_log() {
    local needle="$1"
    local deadline=$((SECONDS + KEY_TIMEOUT))
    while [ "$SECONDS" -lt "$deadline" ]; do
        if grep -aqF -- "$needle" "$LOG" 2>/dev/null; then
            return 0
        fi
        sleep 0.15
    done
    return 1
}

# Wait until a literal string appears at least `expected` times in the log.
wait_log_count() {
    local needle="$1" expected="$2" found
    local deadline=$((SECONDS + KEY_TIMEOUT))
    while [ "$SECONDS" -lt "$deadline" ]; do
        found=$(grep -acF -- "$needle" "$LOG" 2>/dev/null || true)
        if [ "${found:-0}" -ge "$expected" ]; then
            return 0
        fi
        sleep 0.15
    done
    return 1
}

echo "==> Booting $ISO in QEMU [${FW}] (timeout ${TIMEOUT}s, serial log: $LOG)"
start_qemu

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

keyboard_ok=0
edit_ok=0
nav_ok=0
commands_ok=0
history_ok=0
clear_ok=0
scroll_ok=0

if [ "$boot_ok" -eq 1 ]; then
    sleep 0.4

    # 1. Backspace, Enter and unknown command.
    type_keys g e m i n i x backspace ret
    if wait_log 'Console input: "gemini"'; then
        keyboard_ok=1
    fi

    # 2. Left arrow and insertion in the middle: "hlp" -> Left Left -> "e" -> "help".
    type_keys h l p left left e ret
    if wait_log_count '[terminal] Commands: help, mem' 1; then
        edit_ok=1
    fi

    # 3. Home and End: "elp" -> Home -> "h" -> End -> "help".
    type_keys e l p home h end ret
    if wait_log_count '[terminal] Commands: help, mem' 2; then
        nav_ok=1
    fi

    # 4. Real built-in commands and their output.
    type_keys m e m ret
    if wait_log '[terminal] Kernel heap: 256 KiB total'; then
        commands_ok=1
    fi
    type_keys e c h o spc a l p h a spc b e t a ret
    wait_log '[terminal] alpha beta' || commands_ok=0
    type_keys t i c k s ret
    wait_log '[terminal] Ticks: ' || commands_ok=0
    type_keys u p t i m e ret
    wait_log '[terminal] Uptime: ' || commands_ok=0
    type_keys v e r s i o n ret
    wait_log "[terminal] GEMINI-OS ${VERSION} (x86_64" || commands_ok=0

    # 5. History: Up recalls the newest command (version) and runs it again.
    type_keys up ret
    if wait_log_count "[terminal] GEMINI-OS ${VERSION} (x86_64" 2; then
        history_ok=1
    fi
    # Up (version), Up (uptime), Down (version), Down (empty draft), then "history".
    # Stored entries: 1 gemini, 2 help, 3 mem, 4 echo alpha beta, 5 ticks,
    # 6 uptime, 7 version, 8 history (the command is recorded before it runs;
    # consecutive duplicates are not stored).
    type_keys up up down down h i s t o r y ret
    wait_log '[terminal] History: 8 entries (oldest first)' || history_ok=0
    wait_log '4  echo alpha beta' || history_ok=0

    # 6. clear + fresh commands on the empty screen.
    type_keys c l e a r ret
    if wait_log '[terminal] Screen cleared.'; then
        clear_ok=1
    fi
    type_keys h e l p ret
    wait_log_count '[terminal] Commands: help, mem' 3 || clear_ok=0
    type_keys m e m ret
    wait_log_count '[terminal] Physical memory: ' 2 || clear_ok=0
    type_keys u p t i m e ret
    wait_log_count '[terminal] Uptime: ' 2 || clear_ok=0

    # Optional screenshot: header, help/mem/uptime output and fresh prompt.
    if [ -n "${GEMINI_SCREENSHOT:-}" ] && [ "$clear_ok" -eq 1 ]; then
        case "$GEMINI_SCREENSHOT" in
            /*) shot="$GEMINI_SCREENSHOT" ;;
            *) shot="$ROOT/$GEMINI_SCREENSHOT" ;;
        esac
        rm -f "$shot"
        monitor_send "screendump $shot" || true
        sleep 0.8
    fi

    # 7. Scrolling: 30 empty input lines overflow the 45-row grid; the next
    # real command must still work and be logged.
    for _ in $(seq 1 30); do
        monitor_send "sendkey ret" || true
        sleep 0.10
    done
    type_keys t i c k s ret
    if wait_log_count '[terminal] Ticks: ' 2; then
        scroll_ok=1
    fi
fi

cleanup
trap - EXIT

failures=0
checks=0
check_has() {
    checks=$((checks + 1))
    if grep -aFq -- "$1" "$LOG" 2>/dev/null; then
        echo "  PASS  contains: $1"
    else
        echo "  FAIL  missing:  $1"
        failures=$((failures + 1))
    fi
}
check_has_not() {
    checks=$((checks + 1))
    if grep -aFq -- "$1" "$LOG" 2>/dev/null; then
        echo "  FAIL  unexpected: $1"
        failures=$((failures + 1))
    else
        echo "  PASS  absent:   $1"
    fi
}

echo "==> Checking serial log"
check_has "GEMINI-OS:BOOT_OK version=${VERSION} arch=x86_64 mode=terminal"
check_has "Limine handoff: Limine"
check_has "protocol base revision 6"
check_has "Kernel cmdline: gemini.mode=terminal"
check_has "$EXPECT_FW"
check_has "Serial COM1: 16550 UART, 115200 8N1, loopback passed"
check_has "Framebuffer: "
check_has "32 bpp RGB"
check_has "HHDM: direct map offset 0x"
check_has "Memory map: "
check_has "MiB usable"
check_has "CPU: GDT loaded (CS=0x8), TSS active (TR=0x18)"
check_has "CPU: IDT loaded (256 vectors, limit 4095)"
check_has "PIC: 8259 remapped to vectors 32-47"
check_has "APIC: LINT0 ExtINT unmasked (0x"
check_has "for PIC pass-through"
check_has "PMM: bitmap, "
check_has "frames free"
check_has "Paging: 64 pages mapped at 0xffffff0000000000 (own PT)"
check_has "Heap: 256 KiB free-list, Vec/Box self-test OK (sum 5050, leaked 0 B)"
check_has "Timer: PIT channel 0 at 100 Hz armed (divisor 11932)"
check_has "Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok"
check_has "Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel"
check_has "Timer: tick self-test passed (10 IRQ0 ticks)"
check_has "Terminal: line editor ready (max 69 chars, history 16 entries)"
check_has "Kernel: GEMINI-OS ${VERSION} x86_64, interrupts active"
check_has 'Console input: "gemini"'
check_has "Unknown command: 'gemini'. Type 'help' for the list."
check_has 'Console input: "help"'
check_has "[terminal] Commands: help, mem, ticks, uptime, version, history, echo, clear"
check_has "[terminal] Physical memory: "
check_has "[terminal] Kernel heap: 256 KiB total, "
check_has 'Console input: "echo alpha beta"'
check_has "[terminal] alpha beta"
check_has "[terminal] Ticks: "
check_has "[terminal] Uptime: "
check_has "[terminal] GEMINI-OS ${VERSION} (x86_64, bare-metal, no_std)"
check_has "[terminal] History: 8 entries (oldest first)"
check_has "4  echo alpha beta"
check_has "[terminal] Screen cleared."
check_has 'Console input: "history"'
check_has_not "GEMINI-OS:PANIC"
check_has_not "GEMINI-OS:BOOT_FAIL"
check_has_not "WARN:"
check_has_not "loopback FAILED"

if [ "$keyboard_ok" -ne 1 ]; then
    echo "  FAIL  keyboard input (gemini) not observed within ${KEY_TIMEOUT}s"
fi
if [ "$edit_ok" -ne 1 ]; then
    echo "  FAIL  left-arrow line editing (help) not observed within ${KEY_TIMEOUT}s"
fi
if [ "$nav_ok" -ne 1 ]; then
    echo "  FAIL  Home/End line editing (help) not observed within ${KEY_TIMEOUT}s"
fi
if [ "$commands_ok" -ne 1 ]; then
    echo "  FAIL  built-in command output not observed within ${KEY_TIMEOUT}s"
fi
if [ "$history_ok" -ne 1 ]; then
    echo "  FAIL  history browsing not observed within ${KEY_TIMEOUT}s"
fi
if [ "$clear_ok" -ne 1 ]; then
    echo "  FAIL  clear + fresh commands not observed within ${KEY_TIMEOUT}s"
fi
if [ "$scroll_ok" -ne 1 ]; then
    echo "  FAIL  post-scroll command (ticks) not observed within ${KEY_TIMEOUT}s"
fi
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

if [ "$failures" -ne 0 ] || [ "$boot_ok" -ne 1 ] || [ "$keyboard_ok" -ne 1 ] \
    || [ "$edit_ok" -ne 1 ] || [ "$nav_ok" -ne 1 ] || [ "$commands_ok" -ne 1 ] \
    || [ "$history_ok" -ne 1 ] || [ "$clear_ok" -ne 1 ] || [ "$scroll_ok" -ne 1 ]; then
    echo "RESULT: QEMU boot test FAILED [${FW}] ($failures failed checks, boot_ok=$boot_ok, keyboard_ok=$keyboard_ok, edit_ok=$edit_ok, nav_ok=$nav_ok, commands_ok=$commands_ok, history_ok=$history_ok, clear_ok=$clear_ok, scroll_ok=$scroll_ok, timed_out=$timed_out)"
    exit 1
fi
echo "RESULT: QEMU boot test PASSED [${FW}] (${VERSION}, x86_64, ${checks} checks + keyboard + terminal)"
