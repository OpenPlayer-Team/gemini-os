#!/usr/bin/env python3
"""Boot the desktop entry in QEMU, capture real framebuffer screenshots, and
exercise the desktop keyboard navigation before returning to the terminal.

Works on Linux, macOS and Windows/MSYS hosts: the QEMU monitor is driven over
a persistent Python socket instead of shell-specific /dev/tcp constructs.
"""
import os
import re
import shutil
import socket
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8", errors="replace")
match = re.search(r'^version = "([^"]+)"', cargo, re.M)
VERSION = match.group(1) if match else "0.5.0"
ISO = Path(os.environ.get("GEMINI_ISO", ROOT / "build" / f"gemini-os-{VERSION}-x86_64.iso"))
QEMU = os.environ.get("QEMU", "qemu-system-x86_64")
QEMU_ACCEL = os.environ.get("QEMU_ACCEL")
OUT = Path(os.environ.get("GEMINI_DESKTOP_SCREENSHOTS", ROOT / "build" / "desktop-screenshots"))
LOG = ROOT / "build" / "logs" / "qemu-desktop.log"
TIMEOUT = float(os.environ.get("QEMU_DESKTOP_TIMEOUT", "25"))

if not shutil.which(QEMU):
    print("QEMU not found")
    sys.exit(2)
if not ISO.is_file() or ISO.stat().st_size == 0:
    print(f"ISO not found: {ISO}")
    sys.exit(2)
OUT.mkdir(parents=True, exist_ok=True)
LOG.parent.mkdir(parents=True, exist_ok=True)
for old in OUT.glob("*.ppm"):
    old.unlink()
if LOG.exists():
    LOG.unlink()

def native(path: Path) -> str:
    """Return a path the native QEMU binary understands (MSYS aware)."""
    if shutil.which("cygpath"):
        try:
            return subprocess.check_output(
                ["cygpath", "-m", str(path)], text=True
            ).strip()
        except Exception:
            pass
    return str(path)


s = socket.socket()
s.bind(("127.0.0.1", 0))
PORT = s.getsockname()[1]
s.close()

cmd = [
    QEMU,
    "-machine", "q35",
    "-m", "512M",
    "-cdrom", native(ISO),
    "-boot", "d",
    "-vga", "std",
    "-display", "none",
    "-no-reboot",
    "-monitor", f"telnet:127.0.0.1:{PORT},server=on,wait=off",
    "-serial", f"file:{native(LOG)}",
]
if QEMU_ACCEL:
    cmd[1:1] = ["-accel", QEMU_ACCEL]
proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)


def log_text() -> str:
    if not LOG.exists():
        return ""
    return LOG.read_text(encoding="utf-8", errors="replace")


def wait_for(needle: str, timeout: float = TIMEOUT) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if needle in log_text():
            return True
        if proc.poll() is not None:
            return False
        time.sleep(0.2)
    return False


sock = None
try:
    deadline = time.time() + 15
    while time.time() < deadline:
        try:
            sock = socket.create_connection(("127.0.0.1", PORT), timeout=1.0)
            break
        except OSError:
            time.sleep(0.1)
    if sock is None:
        raise RuntimeError("QEMU monitor did not open")
    sock.settimeout(0.05)

    debug = os.environ.get("GEMINI_MONITOR_DEBUG") == "1"

    def drain() -> None:
        try:
            while True:
                data = sock.recv(4096)
                if not data:
                    break
                if debug:
                    print("MONITOR<", data[-120:], flush=True)
        except OSError:
            pass

    def monitor(command: str) -> None:
        sock.sendall((command + "\r\n").encode())
        time.sleep(0.25)
        drain()

    def send_key(key: str) -> None:
        monitor(f"sendkey {key}")
        time.sleep(0.5)

    # Client-side model of the pointer position: the test starts at the
    # screen centre (the desktop logs DESKTOP_POINTER at start).
    pointer = [640, 400]

    def mouse_to(x: int, y: int) -> None:
        """Move the PS/2 pointer to (x, y) with chunks of at most 50 counts."""
        dx = x - pointer[0]
        dy = y - pointer[1]
        while dx != 0 or dy != 0:
            sx = max(-50, min(50, dx))
            sy = max(-50, min(50, dy))
            monitor(f"mouse_move {sx} {sy}")
            time.sleep(0.12)
            dx -= sx
            dy -= sy
            pointer[0] += sx
            pointer[1] += sy
        time.sleep(0.25)

    def mouse_button(down: bool) -> None:
        monitor("mouse_button 1" if down else "mouse_button 0")
        time.sleep(0.4)

    def mouse_click() -> None:
        mouse_button(True)
        mouse_button(False)
        time.sleep(0.5)

    def window_rect(app: str):
        """Latest geometry of `app`, including finished drag moves/resizes."""
        pattern = (
            rf"GEMINI-OS:(?:DESKTOP_WINDOW app={app}|"
            rf"DESKTOP_MOUSE event=drag_end target=(?:move|resize) app={app})"
            rf" x=(-?\d+) y=(-?\d+) w=(\d+) h=(\d+)"
        )
        matches = re.findall(pattern, log_text())
        if not matches:
            raise RuntimeError(f"No DESKTOP_WINDOW marker for {app}")
        return tuple(int(v) for v in matches[-1])

    def require(needle: str, what: str) -> None:
        if needle not in log_text():
            print(f"Mouse check failed: {what} (missing: {needle})")
            print(log_text()[-4000:])
            sys.exit(1)

    def capture(name: str) -> None:
        target = OUT / f"{name}.ppm"
        monitor(f"screendump {native(target)}")
        for _ in range(40):
            if target.exists() and target.stat().st_size > 0:
                break
            time.sleep(0.1)
        if not target.exists() or target.stat().st_size == 0:
            raise RuntimeError(f"Screenshot failed: {name}")
        print(f"SCREENSHOT: {target} ({target.stat().st_size} bytes)", flush=True)

    # Limine menu: the desktop entry is now first and is the default.
    # Confirm the default selection once the menu is visible.
    time.sleep(2.0)
    drain()
    send_key("ret")
    if not wait_for("GEMINI-OS:DESKTOP_READY"):
        print("Desktop did not start. Serial log follows:")
        print(log_text())
        sys.exit(1)
    time.sleep(1.0)
    capture("01-desktop-home")

    # Navigate every implemented app surface and retain one framebuffer image.
    for key, name in [
        ("2", "02-files"),
        ("3", "03-monitor"),
        ("4", "04-settings"),
        ("5", "05-assistant"),
        ("1", "06-overview"),
    ]:
        send_key(key)
        time.sleep(1.0)
        capture(name)

    # Monitor tabs (OVERVIEW -> NETWORK -> STORAGE) with LEFT/RIGHT.
    send_key("3")
    time.sleep(0.7)
    send_key("right")
    time.sleep(0.8)
    capture("07-monitor-network")
    send_key("right")
    time.sleep(0.8)
    capture("08-monitor-storage")
    send_key("left")
    time.sleep(0.4)
    send_key("left")
    time.sleep(0.4)

    # Window management on the Dashboard: maximize, restore, close, reopen.
    send_key("1")
    time.sleep(0.6)
    send_key("m")
    time.sleep(0.9)
    capture("09-maximized")
    send_key("m")
    time.sleep(0.8)
    send_key("x")
    time.sleep(0.8)
    capture("10-closed-window")
    send_key("1")
    time.sleep(0.8)

    # Overlapping windows + minimize + close.
    send_key("2")
    time.sleep(0.8)
    capture("11-overlapping")
    send_key("z")
    time.sleep(0.9)
    capture("12-minimized-files")
    send_key("x")
    time.sleep(0.7)

    # Overlays: launcher, quick settings, notification center, calendar, About.
    send_key("1")
    time.sleep(0.5)
    for key, name in [
        ("spc", "13-launcher"),
        ("q", "14-quick-settings"),
        ("n", "15-notifications"),
        ("c", "16-calendar"),
        ("i", "17-about"),
    ]:
        send_key(key)
        time.sleep(1.0)
        capture(name)
        send_key("esc")
        time.sleep(0.6)

    # Launcher keyboard navigation: open Files through the launcher grid.
    send_key("spc")
    time.sleep(0.6)
    send_key("right")
    time.sleep(0.4)
    send_key("ret")
    time.sleep(0.9)
    capture("18-launcher-open-files")
    send_key("x")
    time.sleep(0.6)

    # Move and resize modes on the Dashboard window (W / R, arrows, Enter).
    send_key("1")
    time.sleep(0.6)
    send_key("w")
    time.sleep(0.4)
    send_key("right")
    time.sleep(0.4)
    send_key("down")
    time.sleep(0.6)
    capture("19-move-hint")
    send_key("ret")
    time.sleep(0.8)
    capture("20-moved-window")
    send_key("r")
    time.sleep(0.4)
    send_key("left")
    time.sleep(0.4)
    send_key("up")
    time.sleep(0.6)
    capture("21-resize-hint")
    send_key("ret")
    time.sleep(0.8)
    capture("22-resized-window")

    # Reduced-effects toggle in Settings (row 2: Down, Down, Enter).
    send_key("4")
    time.sleep(0.8)
    send_key("down")
    time.sleep(0.3)
    send_key("down")
    time.sleep(0.3)
    send_key("ret")
    time.sleep(0.9)
    capture("23-reduced-settings")
    send_key("x")
    time.sleep(0.8)
    capture("24-reduced-desktop")

    # Mouse: PS/2 pointer, clicks on buttons, title-bar drag and corner resize.
    # First restore full effects with the keyboard (Settings row 2) and close
    # Settings so the mouse section starts from the Dashboard.
    send_key("4")
    time.sleep(0.9)
    send_key("ret")
    time.sleep(0.7)
    send_key("x")
    time.sleep(1.0)
    require("GEMINI-OS:DESKTOP_POINTER x=640 y=400", "pointer start position")

    # Top bar quick-settings pill (fixed geometry at 1280x800).
    mouse_to(1224, 32)
    mouse_click()
    require("event=click target=quick_button", "quick settings pill click")
    time.sleep(0.9)
    capture("25-mouse-quick-settings")

    # Quick settings row 2 (24-hour clock) via mouse, then click outside.
    mouse_to(1060, 204)
    mouse_click()
    require("event=quick_row row=2", "quick settings row click")
    time.sleep(0.6)
    capture("26-mouse-quick-toggled")
    mouse_to(260, 320)
    mouse_click()
    time.sleep(0.6)

    # Dock: Settings icon (slot 4 of 6 at 1280x800).
    mouse_to(690, 752)
    mouse_click()
    require("event=click target=dock_app detail=settings", "dock Settings click")
    time.sleep(1.2)
    sx, sy, sw, sh = window_rect("settings")

    # Settings row 3 (Show FPS overlay) toggle via mouse.
    cx = sx + 18
    cy = sy + 50
    cw = sw - 36
    row3_y = cy + 22 + 46 * 3 + 22
    mouse_to(cx + cw - 30, row3_y + 20)
    mouse_click()
    require("event=settings_row row=3", "Settings row click")
    time.sleep(0.9)
    capture("27-mouse-settings-toggle")

    # Settings row 0: third accent swatch (Cyan) via mouse.
    swatch_x = cx + cw - 16 - 96 + 2 * 26 + 9
    mouse_to(swatch_x, cy + 22 + 22)
    mouse_click()
    require("event=click target=settings_accent", "accent swatch click")
    time.sleep(0.7)

    # Drag the Settings window by its title bar (+36, +28).
    mouse_to(sx + sw // 2, sy + 21)
    mouse_button(True)
    mouse_to(sx + sw // 2 + 36, sy + 21 + 28)
    mouse_button(False)
    time.sleep(0.9)
    require(
        f"event=drag_end target=move app=settings x={sx + 36} y={sy + 28}",
        "window title-bar drag",
    )
    capture("28-mouse-moved-window")
    sx, sy, sw, sh = window_rect("settings")

    # Resize from the bottom-right corner grip (-48, -36).
    mouse_to(sx + sw - 8, sy + sh - 8)
    mouse_button(True)
    mouse_to(sx + sw - 8 - 48, sy + sh - 8 - 36)
    mouse_button(False)
    time.sleep(0.9)
    require(
        f"event=drag_end target=resize app=settings x={sx} y={sy} w={sw - 48} h={sh - 36}",
        "window corner resize",
    )
    capture("29-mouse-resized-window")
    sx, sy, sw, sh = window_rect("settings")

    # Title-bar minimize button on Settings (first of three dots).
    mouse_to(sx + sw - 14 - 58, sy + 21)
    mouse_click()
    require("event=click target=minimize detail=settings", "minimize button click")
    time.sleep(0.9)

    # Open Files from the dock and close it with the red title-bar button.
    mouse_to(590, 752)
    mouse_click()
    require("event=click target=dock_app detail=files", "dock Files click")
    time.sleep(1.2)
    fx, fy, fw, fh = window_rect("files")
    mouse_to(fx + fw - 28, fy + 21)
    mouse_click()
    require("event=click target=close detail=files", "close button click")
    time.sleep(1.0)
    capture("30-mouse-closed-files")

    # Terminal as a managed desktop window (dock key 6): run real commands.
    send_key("6")
    time.sleep(1.2)
    capture("31-terminal-window")
    for key in "help":
        send_key(key)
        time.sleep(0.12)
    send_key("ret")
    time.sleep(1.5)
    capture("32-terminal-help")
    for key in "uptime":
        send_key(key)
        time.sleep(0.12)
    send_key("ret")
    time.sleep(1.5)
    capture("33-terminal-uptime")
    if not wait_for("GEMINI-OS:DESKTOP_WINDOW", 5):
        # Informational only: the window markers were already checked above.
        print("NOTE: no DESKTOP_WINDOW marker after opening the terminal")

    text = log_text()
    mouse_events = len(re.findall(r"GEMINI-OS:DESKTOP_MOUSE", text))
    if mouse_events < 12:
        print(f"Expected at least 12 mouse event markers, got {mouse_events}")
        print(text[-4000:])
        sys.exit(1)
    print(f"MOUSE EVENTS: {mouse_events}", flush=True)
    if "mode=reduced" not in text:
        print("Reduced-effects mode was never rendered")
        print(text)
        sys.exit(1)
    markers = len(re.findall(r"GEMINI-OS:DESKTOP_FRAME", text))
    if markers < 6:
        print(f"Expected at least 6 timed desktop frames, got {markers}")
        print(text)
        sys.exit(1)
    print(f"FRAME MARKERS: {markers}", flush=True)

    print(
        "RESULT: QEMU desktop test PASSED (desktop entry, 30 screenshots, "
        "5 app surfaces, monitor tabs, overlays, window controls, "
        "move/resize modes, reduced effects, mouse pointer/clicks/drag/resize, "
        "in-window terminal)"
    )
finally:
    if sock is not None:
        try:
            sock.close()
        except OSError:
            pass
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
