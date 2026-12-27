#!/usr/bin/env bash
# Automated two-boot QEMU test for GEMINI-OS 0.5.0 (x86_64).
#
# Usage:
#   tests/boot_qemu.sh              # legacy BIOS boot (SeaBIOS)
#   tests/boot_qemu.sh uefi         # UEFI boot (OVMF/EDK2, -machine pc)
#
# The chosen ISO is booted headless with a blank 1 MiB raw disk attached as
# ATA primary master, an Intel e1000 NIC on QEMU user-mode networking and a
# host HTTP server for the `fetch` client test. The serial log is captured
# under build/logs/. Once GEMINI-OS:BOOT_OK appears, the test drives the PS/2
# keyboard through the QEMU monitor (sendkey). Requires python3 and curl.
#
# Boot A (fresh disk):
#   1. "geminix" + Backspace + Enter      -> Console input "gemini" (unknown command)
#   2. "hlp", Left, Left, "e" + Enter     -> left-arrow editing runs "help"
#   3. "elp", Home, "h", End + Enter      -> Home/End run "help" again
#   4. real commands: mem, echo alpha beta, ticks, uptime, version
#   5. Up/Up/Down/Down history browsing, then "history" (8 entries)
#   6. "clear" + help/mem/uptime
#   7. filesystem: disk (not formatted), ls, format, format again (refused),
#      mkdir, write, chmod, permission denied, cat, ls, rmdir, rm, mode change
#   8. "clear" + disk, ls /, ls docs, cat docs/note.txt, optional screendump
#   9. networking: net, ping 10.0.2.2 3, dns example.com, fetch from a host
#      HTTP server via 10.0.2.2, host curl -> guest HTTP service on TCP 8080
#      (hostfwd), firewall block/allow tcp 8080 with curl, netconfig, dhcp
#  10. 30 empty lines overflow the 45-row grid, then "ticks" still works
#
# Boot B (same disk image, new QEMU process): disk, ls, cat, permission denied,
# directory not empty, write a new file, disk counters again, DHCP and ping.
# Exit status 0 means every check passed.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1 | tr -d '\r')"
FW="${1:-${GEMINI_FW:-bios}}"

case "$FW" in
    bios)
        LOG_A="${QEMU_LOG:-$ROOT/build/logs/qemu-boot.log}"
        LOG_B="${QEMU_LOG:-$ROOT/build/logs/qemu-boot-reboot.log}"
        if [ -n "${QEMU_LOG:-}" ]; then
            LOG_B="${QEMU_LOG%.log}-reboot.log"
        fi
        EXPECT_FW="Firmware: x86 BIOS"
        ;;
    uefi)
        LOG_A="${QEMU_LOG:-$ROOT/build/logs/qemu-boot-uefi.log}"
        LOG_B="${QEMU_LOG:-$ROOT/build/logs/qemu-boot-uefi-reboot.log}"
        if [ -n "${QEMU_LOG:-}" ]; then
            LOG_B="${QEMU_LOG%.log}-reboot.log"
        fi
        EXPECT_FW="Firmware: EFI64"
        ;;
    *)
        echo "error: firmware must be 'bios' or 'uefi' (got '$FW')" >&2
        exit 2
        ;;
esac

ISO="${GEMINI_ISO:-$ROOT/build/gemini-os-${VERSION}-x86_64.iso}"
DISK="${GEMINI_DISK:-$ROOT/build/gemini-test-disk-${FW}.img}"
QEMU_BIN="${QEMU:-qemu-system-x86_64}"
TIMEOUT="${QEMU_TIMEOUT:-120}"
KEY_TIMEOUT="${QEMU_KEY_TIMEOUT:-20}"

# Native Windows QEMU cannot open MSYS paths such as /d/project/file. Keep
# shell-side paths for file operations and pass converted paths to QEMU.
native_path() {
    if command -v cygpath >/dev/null 2>&1; then
        cygpath -m "$1"
    else
        printf '%s\n' "$1"
    fi
}

if ! command -v "$QEMU_BIN" >/dev/null 2>&1; then
    echo "error: '$QEMU_BIN' not found; install QEMU (see docs/BUILD.md)" >&2
    exit 2
fi
if ! command -v python3 >/dev/null 2>&1; then
    echo "error: 'python3' not found; it serves the host HTTP page for the fetch test" >&2
    exit 2
fi
if ! command -v curl >/dev/null 2>&1; then
    echo "error: 'curl' not found; it tests the in-guest HTTP service on port 8080" >&2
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

pick_port() {
    python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()'
}

HOSTFWD_PORT="${GEMINI_HOSTFWD_PORT:-$(pick_port)}"
HTTP_PORT="${GEMINI_HTTP_PORT:-$(pick_port)}"

QEMU_ARGS=(-cdrom "$(native_path "$ISO")" -boot d -display none -vga std -no-reboot)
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
    QEMU_ARGS=(-machine pc -m 512M "${QEMU_ARGS[@]}"
        -drive "if=pflash,format=raw,unit=0,readonly=on,file=$(native_path "$OVMF_CODE")"
        -drive "if=pflash,format=raw,unit=1,file=$(native_path "$ROOT/build/ovmf-vars.fd")")
else
    QEMU_ARGS=(-m 256M "${QEMU_ARGS[@]}")
fi
QEMU_ARGS+=(-drive "file=$(native_path "$DISK"),format=raw,if=none,id=gd"
    -device "ide-hd,drive=gd,bus=ide.0,unit=0"
    -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:${HOSTFWD_PORT}-:8080"
    -device "e1000,netdev=n0,romfile=")

mkdir -p "$(dirname "$LOG_A")" "$(dirname "$DISK")" "$ROOT/build/http-root"
rm -f "$LOG_A" "$LOG_B"
rm -f "$DISK"
truncate -s 1048576 "$DISK"
if [ -f "$ROOT/web/index.html" ]; then
    cp "$ROOT/web/index.html" "$ROOT/build/http-root/index.html"
else
    printf 'GEMINI-OS fetch test payload 0.5.0
' > "$ROOT/build/http-root/index.html"
fi
python3 -m http.server "$HTTP_PORT" --bind 127.0.0.1 --directory "$ROOT/build/http-root" >/dev/null 2>&1 &
HTTP_PID=$!
HTTP_READY=0
for _ in $(seq 1 50); do
    if curl -sf --max-time 1 "http://127.0.0.1:$HTTP_PORT/index.html" >/dev/null 2>&1; then
        HTTP_READY=1
        break
    fi
    sleep 0.1
done
if [ "$HTTP_READY" -ne 1 ]; then
    echo "error: host HTTP server did not start on 127.0.0.1:$HTTP_PORT" >&2
    kill "$HTTP_PID" 2>/dev/null || true
    exit 2
fi

# Start QEMU with a telnet monitor on localhost so the test can inject PS/2
# keys with `sendkey`. The port is random by default; set QEMU_MONITOR_PORT to
# force one. The serial log goes to the file named by $LOG.
PORT="${QEMU_MONITOR_PORT:-0}"
start_qemu() {
    local attempt
    for attempt in 1 2 3; do
        if [ "$PORT" -eq 0 ] || [ -z "${QEMU_MONITOR_PORT:-}" ]; then
            PORT=$(( 20000 + RANDOM % 20000 ))
        fi
        "$QEMU_BIN" "${QEMU_ARGS[@]}" \
            -monitor "telnet:127.0.0.1:$PORT,server=on,wait=off" \
            -serial "file:$(native_path "$LOG")" &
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
    if command -v python3 >/dev/null 2>&1; then
        PORT="$PORT" python3 -c "import socket,os,time,sys; p=int(os.environ['PORT']); s=socket.create_connection(('127.0.0.1',p),timeout=2); s.sendall((sys.argv[1]+'\\r\\n').encode()); time.sleep(0.12); s.close()" "$cmd" 2>/dev/null || return 1
    elif [ -x /c/Python315/python.exe ]; then
        PORT="$PORT" /c/Python315/python.exe -c "import socket,os,time,sys; p=int(os.environ['PORT']); s=socket.create_connection(('127.0.0.1',p),timeout=2); s.sendall((sys.argv[1]+'\\r\\n').encode()); time.sleep(0.12); s.close()" "$cmd" 2>/dev/null || return 1
    else
        return 1
    fi
}

# Send a list of QEMU key names (for example: type_keys h i ret).
type_keys() {
    local key
    for key in "$@"; do
        monitor_send "sendkey $key" || true
        sleep 0.25
    done
}

# Type plain ASCII text with QEMU key names.
type_text() {
    local text="$1" ch key i
    for ((i = 0; i < ${#text}; i++)); do
        ch="${text:i:1}"
        case "$ch" in
            " ") key="spc" ;;
            "/") key="slash" ;;
            ".") key="dot" ;;
            *) key="$ch" ;;
        esac
        monitor_send "sendkey $key" || true
        sleep 0.15
    done
}

# Type one command line and press Enter.
run_cmd() {
    type_text "$1"
    type_keys ret
    sleep 0.3
}

# Wait until a literal string appears in the current serial log.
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

# Wait for the BOOT_OK marker of the current QEMU process.
wait_boot() {
    local deadline=$((SECONDS + TIMEOUT))
    while kill -0 "$QEMU_PID" 2>/dev/null; do
        if grep -aq "GEMINI-OS:BOOT_OK" "$LOG" 2>/dev/null; then
            sleep 0.2
            break
        fi
        if [ "$SECONDS" -ge "$deadline" ]; then
            break
        fi
        sleep 0.2
    done
    grep -aq "GEMINI-OS:BOOT_OK" "$LOG" 2>/dev/null
}

stop_http() {
    if [ -n "${HTTP_PID:-}" ] && kill -0 "$HTTP_PID" 2>/dev/null; then
        kill "$HTTP_PID" 2>/dev/null || true
        wait "$HTTP_PID" 2>/dev/null || true
    fi
}

cleanup() {
    if kill -0 "$QEMU_PID" 2>/dev/null; then
        kill "$QEMU_PID" 2>/dev/null || true
        wait "$QEMU_PID" 2>/dev/null || true
    fi
}

cleanup_all() {
    cleanup
    stop_http
}

trap cleanup_all EXIT

boot_a_ok=0
boot_b_ok=0
keyboard_ok=0
edit_ok=0
nav_ok=0
commands_ok=0
history_ok=0
clear_ok=0
fs_ok=0
perm_ok=0
scroll_ok=0
persist_ok=0
net_ok=0
firewall_ok=0
dhcp_static_ok=0
net_b_ok=0
service_ok=0
blocked_ok=0
allowed_ok=0
restored_ok=0
ipc_ok=0

LOG="$LOG_A"
echo "==> Boot A: $ISO in QEMU [${FW}] with fresh disk $DISK (timeout ${TIMEOUT}s, log: $LOG)"
start_qemu
trap cleanup_all EXIT

# Limine now defaults to the desktop entry; select the terminal entry below it.
if [ "$FW" = "uefi" ]; then
    sleep 8
else
    sleep 2
fi
type_keys down ret

if wait_boot; then
    boot_a_ok=1
    sleep 0.4

    # 1. Backspace, Enter and unknown command.
    type_keys g e m i n i x backspace ret
    sleep 0.3
    if wait_log 'Console input: "gemini"'; then
        keyboard_ok=1
    fi

    # 2. Left arrow and insertion in the middle: "hlp" -> Left Left -> "e" -> "help".
    type_keys h l p left left e ret
    sleep 0.3
    if wait_log_count '[terminal] Commands: help, mem' 1; then
        edit_ok=1
    fi

    # 3. Home and End: "elp" -> Home -> "h" -> End -> "help".
    type_keys e l p home h end ret
    sleep 0.3
    if wait_log_count '[terminal] Commands: help, mem' 2; then
        nav_ok=1
    fi

    # 4. Real built-in commands and their output.
    type_keys m e m ret
    if wait_log '[terminal] Kernel heap:'; then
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
    # Stored entries: 1 gemini, 2 help, 3 mem, 4 echo alpha beta, 5 ticks,
    # 6 uptime, 7 version, 8 history.
    type_keys up up down down h i s t o r y ret
    wait_log '[terminal] History: 8 entries (oldest first)' || history_ok=0
    wait_log '4  echo alpha beta' || history_ok=0

    # 6. clear + fresh built-in commands on the empty screen.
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

    # 7. Filesystem on the blank disk: format, directories, files, permissions.
    run_cmd "disk"
    if wait_log '[terminal] ATA PIO primary master: QEMU HARDDISK, 2048 sectors (1024 KiB)'; then
        fs_ok=1
    fi
    wait_log "[terminal] GemFS: not formatted (use 'format')" || fs_ok=0
    run_cmd "ls"
    wait_log '[terminal] ls: /: filesystem not formatted' || fs_ok=0
    run_cmd "format"
    wait_log '[terminal] GemFS: formatted, v1, 2048 blocks (1024 KiB), 2030 data blocks, 64 inodes' || fs_ok=0
    run_cmd "format"
    wait_log "[terminal] GemFS: already formatted; use 'format force' to erase it" || fs_ok=0
    run_cmd "disk"
    wait_log '[terminal] GemFS v1: 2048 blocks (1024 KiB), 2030/2030 blocks free, 63/64 inodes free' || fs_ok=0
    run_cmd "mkdir docs"
    wait_log '[terminal] Created directory docs' || fs_ok=0
    run_cmd "mkdir empty"
    wait_log '[terminal] Created directory empty' || fs_ok=0
    run_cmd "write docs/note.txt hello gemini os"
    wait_log '[terminal] Wrote 15 bytes to docs/note.txt' || fs_ok=0
    run_cmd "chmod 400 docs/note.txt"
    wait_log '[terminal] Changed mode of docs/note.txt to 400' || fs_ok=0
    run_cmd "write docs/note.txt blocked"
    if wait_log '[terminal] write: docs/note.txt: permission denied'; then
        perm_ok=1
    fi
    run_cmd "cat docs/note.txt"
    wait_log '[terminal] hello gemini os' || fs_ok=0
    run_cmd "ls docs"
    wait_log '[terminal] ls docs: 1 entries' || fs_ok=0
    wait_log '-r--------    15 note.txt' || perm_ok=0
    run_cmd "rmdir docs"
    wait_log '[terminal] rmdir: docs: directory not empty' || fs_ok=0
    run_cmd "rmdir empty"
    wait_log '[terminal] Removed directory empty' || fs_ok=0
    run_cmd "rm missing.txt"
    wait_log '[terminal] rm: missing.txt: not found' || fs_ok=0
    run_cmd "cat docs"
    wait_log '[terminal] cat: docs: is a directory' || fs_ok=0
    run_cmd "write locked.txt secret data"
    wait_log '[terminal] Wrote 11 bytes to locked.txt' || fs_ok=0
    run_cmd "chmod 000 locked.txt"
    wait_log '[terminal] Changed mode of locked.txt to 000' || fs_ok=0
    run_cmd "cat locked.txt"
    wait_log '[terminal] cat: locked.txt: permission denied' || perm_ok=0
    run_cmd "write tmp.txt temporary"
    wait_log '[terminal] Wrote 9 bytes to tmp.txt' || fs_ok=0
    run_cmd "rm tmp.txt"
    wait_log '[terminal] Removed file tmp.txt' || fs_ok=0
    run_cmd "chmod 600 locked.txt"
    wait_log '[terminal] Changed mode of locked.txt to 600' || fs_ok=0
    run_cmd "cat locked.txt"
    wait_log '[terminal] secret data' || perm_ok=0
    run_cmd "ls /"
    wait_log '[terminal] ls /: 2 entries' || fs_ok=0
    wait_log 'drwxr-xr-x    32 docs/' || fs_ok=0
    wait_log '-rw-------    11 locked.txt' || perm_ok=0
    run_cmd "disk"
    wait_log '[terminal] GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free' || fs_ok=0

    # 7b. Networking: status, ping, DNS, HTTP fetch, in-guest HTTP service,
    # firewall rules, static configuration and DHCP again.
    run_cmd "net"
    if wait_log '[terminal] NIC: Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up'; then
        net_ok=1
    fi
    wait_log '[terminal] IPv4: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3 (DHCP, lease 86400 s)' || net_ok=0
    wait_log '[terminal] Service: HTTP on TCP 8080 (0 requests served)' || net_ok=0
    run_cmd "ping 10.0.2.2 3"
    wait_log '[terminal] PING 10.0.2.2 (10.0.2.2): 24 data bytes, id 0x4745' || net_ok=0
    wait_log '[terminal] 24 bytes from 10.0.2.2: icmp_seq=1 ' || net_ok=0
    wait_log '[terminal] 24 bytes from 10.0.2.2: icmp_seq=3 ' || net_ok=0
    wait_log '[terminal] 3 packets transmitted, 3 received, 0% packet loss' || net_ok=0
    run_cmd "dns example.com"
    wait_log '[terminal] DNS example.com -> ' || net_ok=0
    wait_log ', via 10.0.2.3)' || net_ok=0
    run_cmd "fetch 10.0.2.2 $HTTP_PORT /index.html"
    wait_log '[terminal] HTTP/1.0 200 OK (' || net_ok=0
    wait_log '[terminal] <H1>GEMINI-OS fetch test payload 0.5.0</H1>' || net_ok=0

    # Host to guest service on TCP 8080 through the QEMU hostfwd rule.
    SERVICE_BODY="$(curl -sS --max-time 8 "http://127.0.0.1:$HOSTFWD_PORT/" || true)"
    case "$SERVICE_BODY" in
        *"GEMINI-OS ${VERSION} net service"*"ip=10.0.2.15/24 gateway=10.0.2.2 dns=10.0.2.3"*)
            service_ok=1 ;;
    esac
    run_cmd "fw block tcp 8080"
    if wait_log '[terminal] Firewall: block tcp port 8080 added'; then
        firewall_ok=1
    fi
    if curl -sS --max-time 3 "http://127.0.0.1:$HOSTFWD_PORT/" >/dev/null 2>&1; then
        blocked_ok=0
    else
        blocked_ok=1
    fi
    run_cmd "fw allow tcp 8080"
    wait_log '[terminal] Firewall: allow tcp port 8080 added' || firewall_ok=0
    ALLOW_BODY="$(curl -sS --max-time 8 "http://127.0.0.1:$HOSTFWD_PORT/" || true)"
    case "$ALLOW_BODY" in
        *"GEMINI-OS ${VERSION} net service"*) allowed_ok=1 ;;
    esac
    run_cmd "fw"
    wait_log '[terminal] Firewall: default allow, 1 rules, allowed ' || firewall_ok=0
    wait_log '[terminal]   allow tcp 8080' || firewall_ok=0
    # Static IP via netconfig (retried: QEMU sendkey can drop spaces under load).
    for _try in 1 2; do
        run_cmd "netconfig 10.0.2.16 255.255.255.0 10.0.2.2 10.0.2.3"
        if wait_log '[terminal] Network configured: 10.0.2.16/24 gateway 10.0.2.2 dns 10.0.2.3 (static)'; then
            dhcp_static_ok=1
            break
        fi
    done
    run_cmd "net"
    wait_log '[terminal] IPv4: 10.0.2.16/24 gateway 10.0.2.2 dns 10.0.2.3 (static, lease 0 s)' || dhcp_static_ok=0
    run_cmd "dhcp"
    wait_log '[terminal] DHCP: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s' || dhcp_static_ok=0
    run_cmd "net"
    wait_log_count '[terminal] IPv4: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3 (DHCP, lease 86400 s)' 2 || dhcp_static_ok=0
    RESTORED_BODY="$(curl -sS --max-time 8 "http://127.0.0.1:$HOSTFWD_PORT/" || true)"
    case "$RESTORED_BODY" in
        *"GEMINI-OS ${VERSION} net service"*) restored_ok=1 ;;
    esac

    # 7b. Supervisor IPC: kernel <-> Ring 3 service over capability handles.
    run_cmd "ipc status"
    if wait_log '[terminal] IPC: channel 0, service pid=3'; then
        ipc_ok=1
    fi
    wait_log '[terminal] IPC: channel 0, service pid=3, sent=' || ipc_ok=0
    run_cmd "ipc echo gemini ipc"
    wait_log 'Console input: "ipc echo gemini ipc"' || ipc_ok=0
    if wait_log '[terminal] IPC: echo: gemini ipc'; then
        ipc_ok=1
    else
        ipc_ok=0
    fi
    wait_log '[user:3] ai service ready' || ipc_ok=0

    # 8. clear + disk and network status for a readable screenshot.
    run_cmd "clear"
    wait_log_count '[terminal] Screen cleared.' 2 || clear_ok=0
    run_cmd "disk"
    wait_log_count '[terminal] GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free' 2 || fs_ok=0
    run_cmd "ls /"
    wait_log_count '[terminal] ls /: 2 entries' 2 || fs_ok=0
    run_cmd "ls docs"
    wait_log_count '[terminal] ls docs: 1 entries' 2 || fs_ok=0
    run_cmd "cat docs/note.txt"
    wait_log_count '[terminal] hello gemini os' 2 || perm_ok=0
    run_cmd "net"
    wait_log_count '[terminal] Protocols: ICMP rx ' 2 || net_ok=0
    run_cmd "ping 10.0.2.2 1"
    wait_log_count '[terminal] 1 packets transmitted, 1 received, 0% packet loss' 1 || net_ok=0
    sleep 0.3
    if [ -n "${GEMINI_SCREENSHOT:-}" ]; then
        case "$GEMINI_SCREENSHOT" in
            /*) shot="$GEMINI_SCREENSHOT" ;;
            *) shot="$ROOT/$GEMINI_SCREENSHOT" ;;
        esac
        rm -f "$shot"
        monitor_send "screendump $shot" || true
        sleep 0.8
    fi

    # 9. Scrolling: 30 empty input lines overflow the 45-row grid; the next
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

# Boot B: same disk image, new QEMU process. No format: state must persist.
LOG="$LOG_B"
echo "==> Boot B: same disk after restart (log: $LOG)"
start_qemu
trap cleanup_all EXIT

# Limine now defaults to the desktop entry; select the terminal entry below it.
sleep 2
type_keys down ret

if wait_boot; then
    boot_b_ok=1
    sleep 0.4
    persist_ok=1

    run_cmd "disk"
    wait_log '[terminal] ATA PIO primary master: QEMU HARDDISK, 2048 sectors (1024 KiB)' || persist_ok=0
    wait_log '[terminal] GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free' || persist_ok=0
    run_cmd "ls /"
    wait_log '[terminal] ls /: 2 entries' || persist_ok=0
    wait_log 'drwxr-xr-x    32 docs/' || persist_ok=0
    wait_log '-rw-------    11 locked.txt' || persist_ok=0
    run_cmd "ls docs"
    wait_log '[terminal] ls docs: 1 entries' || persist_ok=0
    wait_log '-r--------    15 note.txt' || persist_ok=0
    run_cmd "cat docs/note.txt"
    wait_log '[terminal] hello gemini os' || persist_ok=0
    run_cmd "cat locked.txt"
    wait_log '[terminal] secret data' || persist_ok=0
    run_cmd "write docs/note.txt changed"
    wait_log '[terminal] write: docs/note.txt: permission denied' || persist_ok=0
    run_cmd "rmdir docs"
    wait_log '[terminal] rmdir: docs: directory not empty' || persist_ok=0
    run_cmd "write reboot.txt persisted after reboot"
    wait_log '[terminal] Wrote 22 bytes to reboot.txt' || persist_ok=0
    run_cmd "cat reboot.txt"
    wait_log '[terminal] persisted after reboot' || persist_ok=0
    run_cmd "disk"
    wait_log '[terminal] GemFS v1: 2048 blocks (1024 KiB), 2025/2030 blocks free, 59/64 inodes free' || persist_ok=0

    # Networking after restart: DHCP again and ping the gateway.
    run_cmd "net"
    if wait_log '[terminal] IPv4: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3 (DHCP, lease 86400 s)'; then
        net_b_ok=1
    fi
    run_cmd "ping 10.0.2.2 1"
    wait_log '[terminal] 1 packets transmitted, 1 received, 0% packet loss' || net_b_ok=0
fi

cleanup_all
trap - EXIT

failures=0
checks=0
check_has() {
    checks=$((checks + 1))
    if grep -aFq -- "$1" "$LOG_A" "$LOG_B" 2>/dev/null; then
        echo "  PASS  contains: $1"
    else
        echo "  FAIL  missing:  $1"
        failures=$((failures + 1))
    fi
}
check_has_in() {
    local file="$1" needle="$2"
    checks=$((checks + 1))
    if grep -aFq -- "$needle" "$file" 2>/dev/null; then
        echo "  PASS  contains: $needle"
    else
        echo "  FAIL  missing:  $needle"
        failures=$((failures + 1))
    fi
}
check_has_not() {
    checks=$((checks + 1))
    if grep -aFq -- "$1" "$LOG_A" "$LOG_B" 2>/dev/null; then
        echo "  FAIL  unexpected: $1"
        failures=$((failures + 1))
    else
        echo "  PASS  absent:   $1"
    fi
}
check_cond() {
    local label="$1" status="$2"
    checks=$((checks + 1))
    if [ "$status" -eq 1 ]; then
        echo "  PASS  $label"
    else
        echo "  FAIL  $label"
        failures=$((failures + 1))
    fi
}

echo "==> Checking serial logs"
check_has_in "$LOG_A" "GEMINI-OS:BOOT_OK version=${VERSION} arch=x86_64 mode=terminal"
check_has_in "$LOG_A" "Limine handoff: Limine"
check_has_in "$LOG_A" "protocol base revision 6"
check_has_in "$LOG_A" "Kernel cmdline: gemini.mode=terminal"
check_has_in "$LOG_A" "$EXPECT_FW"
check_has_in "$LOG_A" "Serial COM1: 16550 UART, 115200 8N1, loopback passed"
check_has_in "$LOG_A" "Framebuffer: "
check_has_in "$LOG_A" "32 bpp RGB"
check_has_in "$LOG_A" "HHDM: direct map offset 0x"
check_has_in "$LOG_A" "Memory map: "
check_has_in "$LOG_A" "MiB usable"
check_has_in "$LOG_A" "CPU: GDT loaded (CS=0x8), TSS active (TR=0x18)"
check_has_in "$LOG_A" "CPU: IDT loaded (256 vectors, limit 4095)"
check_has_in "$LOG_A" "PIC: 8259 remapped to vectors 32-47"
check_has_in "$LOG_A" "APIC: LINT0 ExtINT unmasked (0x"
check_has_in "$LOG_A" "for PIC pass-through"
check_has_in "$LOG_A" "PMM: bitmap, "
check_has_in "$LOG_A" "frames free"
check_has_in "$LOG_A" "Paging: 16384 pages mapped at 0xffffff0000000000 (own PT)"
check_has_in "$LOG_A" "Heap: 65536 KiB free-list"
check_has_in "$LOG_A" "Module: selftest ("
check_has_in "$LOG_A" "Process: pid=1 label=selftest loaded as Ring 3 ELF"
check_has_in "$LOG_A" "Module: fault ("
check_has_in "$LOG_A" "Process: pid=2 label=fault loaded as Ring 3 ELF"
check_has_in "$LOG_A" "Module: ai-service ("
check_has_in "$LOG_A" "Process: pid=3 label=ai-service loaded as Ring 3 ELF"
check_has_in "$LOG_A" "Scheduler: round-robin, quantum 2 ticks, 3 Ring 3 processes ready"
check_has_in "$LOG_A" "Supervisor: starting service pid=3 as separate ELF"
check_has_in "$LOG_A" "[gemini] IPC: channel 0 created"
check_has_in "$LOG_A" "[gemini] IPC: supervisor granted CAP_IPC to pid=3"
check_has_in "$LOG_A" "[gemini] IPC: channel capacity 8192 B per direction"
check_has_in "$LOG_A" "[user:3] ai service ready"
check_has_in "$LOG_A" "[user:1] hello from ring 3"
check_has_in "$LOG_A" "[user:1] exit code=42"
check_has_in "$LOG_A" "[user:2] fault vector=14"
check_has_in "$LOG_A" "process terminated"
check_has_in "$LOG_A" "Timer: PIT channel 0 at 100 Hz armed (divisor 11932)"
check_has_in "$LOG_A" "Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok"
check_has_in "$LOG_A" "Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)"
grep -aqF "self-test passed, iretq resumed kernel" "$LOG_A" || grep -aqF "self-test passed, iretq resumed kernel" "$LOG_B" || check_has_in "$LOG_A" "iretq resumed kernel"
check_has_in "$LOG_A" "Timer: tick self-test passed"
check_has_in "$LOG_A" "IRQ0 ticks)"
check_has_in "$LOG_A" "Terminal: line editor ready (max 69 chars, history 16 entries)"
check_has_in "$LOG_A" "Kernel: GEMINI-OS ${VERSION} x86_64, interrupts active"
check_has_in "$LOG_A" 'Console input: "gemini"'
check_has_in "$LOG_A" "Unknown command: 'gemini'. Type 'help' for the list."
check_has_in "$LOG_A" 'Console input: "help"'
check_has_in "$LOG_A" "[terminal] Commands: help, mem, ticks, uptime, version, buildinfo"
check_has_in "$LOG_A" "[terminal] Filesystem: disk, format [force], ls [DIR], cat FILE, write FILE TEXT,"
check_has_in "$LOG_A" "[terminal] Filesystem: mkdir DIR, rm FILE, rmdir DIR, chmod MODE PATH."
check_has_in "$LOG_A" "[terminal] Physical memory: "
check_has_in "$LOG_A" "[terminal] Kernel heap:"
check_has_in "$LOG_A" 'Console input: "echo alpha beta"'
check_has_in "$LOG_A" "[terminal] alpha beta"
check_has_in "$LOG_A" "[terminal] Ticks: "
check_has_in "$LOG_A" "[terminal] Uptime: "
check_has_in "$LOG_A" "[terminal] GEMINI-OS ${VERSION} (x86_64"
check_has_in "$LOG_A" "[terminal] IPC: ipc status, ipc echo TEXT (supervisor channel)."
check_has_in "$LOG_A" "[terminal] History: 8 entries (oldest first)"
check_has_in "$LOG_A" "4  echo alpha beta"
check_has_in "$LOG_A" "[terminal] Screen cleared."
check_has_in "$LOG_A" 'Console input: "history"'
check_has_in "$LOG_A" "[terminal] ATA PIO primary master: QEMU HARDDISK, 2048 sectors (1024 KiB)"
check_has_in "$LOG_A" "[terminal] GemFS: not formatted (use 'format')"
check_has_in "$LOG_A" "[terminal] ls: /: filesystem not formatted"
check_has_in "$LOG_A" "[terminal] GemFS: formatted, v1, 2048 blocks (1024 KiB), 2030 data blocks, 64 inodes"
check_has_in "$LOG_A" "[terminal] GemFS: already formatted; use 'format force' to erase it"
check_has_in "$LOG_A" "[terminal] GemFS v1: 2048 blocks (1024 KiB), 2030/2030 blocks free, 63/64 inodes free"
check_has_in "$LOG_A" "[terminal] Created directory docs"
check_has_in "$LOG_A" "[terminal] Created directory empty"
check_has_in "$LOG_A" "[terminal] Wrote 15 bytes to docs/note.txt"
check_has_in "$LOG_A" "[terminal] Changed mode of docs/note.txt to 400"
check_has_in "$LOG_A" "[terminal] write: docs/note.txt: permission denied"
check_has_in "$LOG_A" "[terminal] hello gemini os"
check_has_in "$LOG_A" "[terminal] ls docs: 1 entries"
check_has_in "$LOG_A" "-r--------    15 note.txt"
check_has_in "$LOG_A" "[terminal] rmdir: docs: directory not empty"
check_has_in "$LOG_A" "[terminal] Removed directory empty"
check_has_in "$LOG_A" "[terminal] rm: missing.txt: not found"
check_has_in "$LOG_A" "[terminal] cat: docs: is a directory"
check_has_in "$LOG_A" "[terminal] Wrote 11 bytes to locked.txt"
check_has_in "$LOG_A" "[terminal] Changed mode of locked.txt to 000"
check_has_in "$LOG_A" "[terminal] cat: locked.txt: permission denied"
check_has_in "$LOG_A" "[terminal] Wrote 9 bytes to tmp.txt"
check_has_in "$LOG_A" "[terminal] Removed file tmp.txt"
check_has_in "$LOG_A" "[terminal] Changed mode of locked.txt to 600"
check_has_in "$LOG_A" "[terminal] secret data"
check_has_in "$LOG_A" "[terminal] ls /: 2 entries"
check_has_in "$LOG_A" "drwxr-xr-x    32 docs/"
check_has_in "$LOG_A" "-rw-------    11 locked.txt"
check_has_in "$LOG_A" "[terminal] GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free"
check_has_in "$LOG_B" "GEMINI-OS:BOOT_OK version=${VERSION} arch=x86_64 mode=terminal"
check_has_in "$LOG_B" "$EXPECT_FW"
check_has_in "$LOG_B" "[terminal] GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free"
check_has_in "$LOG_B" "[terminal] ls /: 2 entries"
check_has_in "$LOG_B" "drwxr-xr-x    32 docs/"
check_has_in "$LOG_B" "-rw-------    11 locked.txt"
check_has_in "$LOG_B" "[terminal] ls docs: 1 entries"
check_has_in "$LOG_B" "-r--------    15 note.txt"
check_has_in "$LOG_B" "[terminal] hello gemini os"
check_has_in "$LOG_B" "[terminal] secret data"
check_has_in "$LOG_B" "[terminal] write: docs/note.txt: permission denied"
check_has_in "$LOG_B" "[terminal] rmdir: docs: directory not empty"
check_has_in "$LOG_B" "[terminal] Wrote 22 bytes to reboot.txt"
check_has_in "$LOG_B" "[terminal] persisted after reboot"
check_has_in "$LOG_B" "[terminal] GemFS v1: 2048 blocks (1024 KiB), 2025/2030 blocks free, 59/64 inodes free"
check_has_in "$LOG_A" "Net: Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up"
check_has_in "$LOG_A" "Net: DHCP 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s"
check_has_in "$LOG_A" "[net] HTTP service: "
check_has_in "$LOG_A" "[terminal] Network: net, netconfig IP MASK GATEWAY DNS, dhcp, ping HOST [COUNT], dns NAME,"
check_has_in "$LOG_A" "[terminal] Network: fetch HOST PORT PATH, fw [block|allow|remove] tcp|udp PORT."
check_has_in "$LOG_A" "[terminal] NIC: Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up"
check_has_in "$LOG_A" "[terminal] IPv4: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3 (DHCP, lease 86400 s)"
check_has_in "$LOG_A" "[terminal] PING 10.0.2.2 (10.0.2.2): 24 data bytes, id 0x4745"
check_has_in "$LOG_A" "[terminal] 24 bytes from 10.0.2.2: icmp_seq=1 "
check_has_in "$LOG_A" "[terminal] 24 bytes from 10.0.2.2: icmp_seq=3 "
check_has_in "$LOG_A" "[terminal] 3 packets transmitted, 3 received, 0% packet loss"
check_has_in "$LOG_A" "[terminal] DNS example.com -> "
check_has_in "$LOG_A" "(A, TTL "
check_has_in "$LOG_A" ", via 10.0.2.3)"
check_has_in "$LOG_A" "[terminal] HTTP/1.0 200 OK ("
check_has_in "$LOG_A" "[terminal] <H1>GEMINI-OS fetch test payload 0.5.0</H1>"
check_has_in "$LOG_A" "[terminal] Firewall: block tcp port 8080 added"
check_has_in "$LOG_A" "[terminal] Firewall: allow tcp port 8080 added"
check_has_in "$LOG_A" "[terminal] Firewall: default allow, 1 rules, allowed "
check_has_in "$LOG_A" "[terminal]   allow tcp 8080"
check_has_in "$LOG_A" "[terminal] Network configured: 10.0.2.16/24 gateway 10.0.2.2 dns 10.0.2.3 (static)"
check_has_in "$LOG_A" "[terminal] IPv4: 10.0.2.16/24 gateway 10.0.2.2 dns 10.0.2.3 (static, lease 0 s)"
check_has_in "$LOG_A" "[terminal] DHCP: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s"
check_has_in "$LOG_A" "[terminal] Service: HTTP on TCP 8080 (0 requests served)"
check_has_in "$LOG_A" "[terminal] Traffic: RX "
check_has_in "$LOG_B" "Net: Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up"
check_has_in "$LOG_B" "Net: DHCP 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s"
check_has_in "$LOG_B" "[terminal] IPv4: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3 (DHCP, lease 86400 s)"
check_has_in "$LOG_B" "[terminal] 1 packets transmitted, 1 received, 0% packet loss"
check_cond "host curl -> guest TCP 8080 returns service body" "$service_ok"
check_cond "firewall block tcp 8080 rejects host curl" "$blocked_ok"
check_cond "firewall allow tcp 8080 accepts host curl" "$allowed_ok"
check_cond "host curl works after dhcp restores the lease" "$restored_ok"
check_has_not "dns: example.com"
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
if [ "$fs_ok" -ne 1 ]; then
    echo "  FAIL  filesystem commands not observed within ${KEY_TIMEOUT}s"
fi
if [ "$perm_ok" -ne 1 ]; then
    echo "  FAIL  filesystem permissions not observed within ${KEY_TIMEOUT}s"
fi
if [ "$scroll_ok" -ne 1 ]; then
    echo "  FAIL  post-scroll command (ticks) not observed within ${KEY_TIMEOUT}s"
fi
if [ "$persist_ok" -ne 1 ]; then
    echo "  FAIL  persistence after restart not observed within ${KEY_TIMEOUT}s"
fi
if [ "$net_ok" -ne 1 ]; then
    echo "  FAIL  network commands not observed within ${KEY_TIMEOUT}s"
fi
if [ "$firewall_ok" -ne 1 ]; then
    echo "  FAIL  firewall commands not observed within ${KEY_TIMEOUT}s"
fi
if [ "$dhcp_static_ok" -ne 1 ]; then
    echo "  FAIL  static config / DHCP renewal not observed within ${KEY_TIMEOUT}s"
fi
if [ "$net_b_ok" -ne 1 ]; then
    echo "  FAIL  networking after restart not observed within ${KEY_TIMEOUT}s"
fi
if [ "$ipc_ok" -ne 1 ]; then
    echo "  FAIL  supervisor IPC status/echo not observed within ${KEY_TIMEOUT}s"
fi

echo
echo "===== serial log A ($LOG_A) ====="
if [ -s "$LOG_A" ]; then
    tr -d '\r' < "$LOG_A" | sed -E 's/\x1b\[[0-9;?]*[A-Za-z]//g'
else
    echo "(empty serial log)"
fi
echo "===== serial log B ($LOG_B) ====="
if [ -s "$LOG_B" ]; then
    tr -d '\r' < "$LOG_B" | sed -E 's/\x1b\[[0-9;?]*[A-Za-z]//g'
else
    echo "(empty serial log)"
fi
echo "=================================="

if [ "$failures" -ne 0 ] || [ "$boot_a_ok" -ne 1 ] || [ "$boot_b_ok" -ne 1 ] \
    || [ "$keyboard_ok" -ne 1 ] || [ "$edit_ok" -ne 1 ] || [ "$nav_ok" -ne 1 ] \
    || [ "$commands_ok" -ne 1 ] || [ "$history_ok" -ne 1 ] || [ "$clear_ok" -ne 1 ] \
    || [ "$fs_ok" -ne 1 ] || [ "$perm_ok" -ne 1 ] || [ "$scroll_ok" -ne 1 ] \
    || [ "$persist_ok" -ne 1 ] || [ "$net_ok" -ne 1 ] || [ "$firewall_ok" -ne 1 ] \
    || [ "$dhcp_static_ok" -ne 1 ] || [ "$net_b_ok" -ne 1 ] || [ "$ipc_ok" -ne 1 ] || [ "$service_ok" -ne 1 ] \
    || [ "$blocked_ok" -ne 1 ] || [ "$allowed_ok" -ne 1 ] || [ "$restored_ok" -ne 1 ]; then
    echo "RESULT: QEMU boot test FAILED [${FW}] ($failures failed checks, boot_a_ok=$boot_a_ok, boot_b_ok=$boot_b_ok, keyboard_ok=$keyboard_ok, edit_ok=$edit_ok, nav_ok=$nav_ok, commands_ok=$commands_ok, history_ok=$history_ok, clear_ok=$clear_ok, fs_ok=$fs_ok, perm_ok=$perm_ok, scroll_ok=$scroll_ok, persist_ok=$persist_ok, net_ok=$net_ok, firewall_ok=$firewall_ok, dhcp_static_ok=$dhcp_static_ok, net_b_ok=$net_b_ok, ipc_ok=$ipc_ok, service_ok=$service_ok, blocked_ok=$blocked_ok, allowed_ok=$allowed_ok, restored_ok=$restored_ok)"
    exit 1
fi
echo "RESULT: QEMU boot test PASSED [${FW}] (${VERSION}, x86_64, ${checks} checks + keyboard + terminal + filesystem + networking + IPC + persistence)"
