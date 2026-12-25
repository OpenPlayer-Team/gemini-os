#!/usr/bin/env bash
# Boot the desktop entry in QEMU, capture real framebuffer screenshots, and
# exercise the desktop keyboard navigation before returning to the terminal.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)"
ISO="${GEMINI_ISO:-$ROOT/build/gemini-os-${VERSION}-x86_64.iso}"
QEMU="${QEMU:-qemu-system-x86_64}"
OUT="${GEMINI_DESKTOP_SCREENSHOTS:-$ROOT/build/desktop-screenshots}"
LOG="$ROOT/build/logs/qemu-desktop.log"
TIMEOUT="${QEMU_DESKTOP_TIMEOUT:-25}"
PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"

command -v "$QEMU" >/dev/null 2>&1 || { echo "QEMU not found"; exit 2; }
[ -s "$ISO" ] || { echo "ISO not found: $ISO"; exit 2; }
mkdir -p "$OUT" "$(dirname "$LOG")"
rm -f "$OUT"/*.ppm "$LOG"

"$QEMU" -machine q35 -m 512M -cdrom "$ISO" -boot d -vga std \
  -display none -no-reboot \
  -monitor "telnet:127.0.0.1:$PORT,server=on,wait=off" \
  -serial "file:$LOG" &
QEMU_PID=$!

cleanup() {
  if kill -0 "$QEMU_PID" 2>/dev/null; then
    kill "$QEMU_PID" 2>/dev/null || true
    wait "$QEMU_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

monitor_send() {
  local command="$1"
  exec 3<>"/dev/tcp/127.0.0.1/$PORT" 2>/dev/null || return 1
  printf '%s\r\n' "$command" >&3
  sleep 0.15
  exec 3>&-
}
send_key() {
  monitor_send "sendkey $1"
  sleep 0.35
}
wait_for() {
  local needle="$1" deadline=$((SECONDS + TIMEOUT))
  while [ "$SECONDS" -lt "$deadline" ]; do
    grep -aqF "$needle" "$LOG" 2>/dev/null && return 0
    kill -0 "$QEMU_PID" 2>/dev/null || return 1
    sleep 0.2
  done
  return 1
}
capture() {
  local name="$1"
  monitor_send "screendump $OUT/$name.ppm"
  for _ in $(seq 1 30); do
    [ -s "$OUT/$name.ppm" ] && break
    sleep 0.1
  done
  [ -s "$OUT/$name.ppm" ] || { echo "Screenshot failed: $name"; return 1; }
  echo "SCREENSHOT: $OUT/$name.ppm ($(wc -c < "$OUT/$name.ppm") bytes)"
}

# Limine menu: second entry is the desktop. Select it before the 5s timeout.
sleep 1
send_key down
send_key ret
wait_for "GEMINI-OS:DESKTOP_START version=" || {
  echo "Desktop did not start. Serial log follows:"
  cat "$LOG"
  exit 1
}
sleep 1
capture "01-desktop-home"

# Navigate every implemented surface and retain one VM framebuffer image.
for entry in "2:02-files" "3:03-monitor" "4:04-settings" "5:05-assistant"; do
  key="${entry%%:*}"
  name="${entry#*:}"
  send_key "$key"
  sleep 0.4
  capture "$name"
done

# Verify the documented desktop -> terminal transition.
send_key t
wait_for "GEMINI-OS:DESKTOP_EXIT target=terminal" || {
  echo "Desktop did not return to terminal. Serial log follows:"
  cat "$LOG"
  exit 1
}
wait_for "GEMINI-OS:BOOT_OK version=$VERSION arch=x86_64 mode=terminal" || {
  echo "Terminal did not finish booting after desktop exit."
  cat "$LOG"
  exit 1
}

echo "RESULT: QEMU desktop test PASSED (desktop entry, 5 screenshots, 5 app surfaces, terminal handoff)"
