# GEMINI-OS

**GEMINI-OS** is an original operating system written mainly in Rust: a `no_std` bare-metal kernel, a modern desktop, a terminal, services and an AI assistant with Ollama and Google Gemini. It is not a renamed Linux distribution: the kernel does not use Linux, GRUB or operating-system libraries.

> **Status: 0.5.0, experimental.** This release adds networking and services: an Intel e1000 (82540EM) driver with DMA and polling, an IPv4 stack with ARP, ICMP, UDP, TCP, DHCP, DNS and a rule-based firewall, an HTTP/1.0 service on TCP port 8080, an HTTP client (`fetch`) and network terminal commands. Storage, GemFS v1, the terminal, kernel-managed memory, interrupts, timer, active PS/2 keyboard and framebuffer console come from earlier releases. The development branch includes phase **0.6-A1** (Ring 3 processes, scheduler and syscalls, verified in QEMU BIOS/UEFI) and the **0.7 "Liquid Glass"** desktop (see [Desktop 0.7](#desktop-07--liquid-glass)); a real AI assistant and ARMv6 are not present yet. See [docs/ROADMAP.md](docs/ROADMAP.md) and [docs/TESTING.md](docs/TESTING.md).

![GEMINI-OS 0.5.0 terminal in QEMU](docs/images/terminal-0.5.0.png)

*Real kernel 0.5.0 screen captured from QEMU with `screendump` (BIOS + Limine 12.12.0, 1280x800x32, e1000 NIC on QEMU user networking). The terminal shows the real output of `disk`, `ls /`, `ls docs`, `cat docs/note.txt`, `net` (MAC, DHCP address, counters, HTTP service, firewall) and `ping 10.0.2.2 1` (real reply with TTL and time).*

## What works today (verified in QEMU)

| Component | 0.5.0 status | Evidence |
|---|---|---|
| x86_64 boot from ISO with Limine 12.12.0 (BIOS/SeaBIOS and UEFI/OVMF) | Works | `tests/boot_qemu.sh` and `uefi` |
| Intel e1000 82540EM driver (PCI, 128 KiB MMIO, RX 32 / TX 16 rings, DMA, polling, masked interrupts) | Works in QEMU (`-device e1000,netdev=n0`) | serial log + 6 host tests |
| IPv4 stack: Ethernet, ARP (8-entry cache), ICMP echo, UDP, TCP, DHCP client, DNS A, rule-based firewall | Works | QEMU test + 14 host tests (`gemini-net`) |
| Network configuration: DHCP at boot and `dhcp` command; static with `netconfig IP MASK GATEWAY DNS` | Works (QEMU: `10.0.2.15/24`, gateway `10.0.2.2`, DNS `10.0.2.3`, lease 86400 s) | serial log |
| In-guest HTTP/1.0 service on TCP 8080 (`GET` → `200 OK` with real body) | Works | host `curl` through QEMU `hostfwd` |
| HTTP/1.0 client (`fetch HOST PORT PATH`) over TCP and ARP | Works | `fetch 10.0.2.2 <port> /index.html` against a local HTTP server |
| Network commands: `net`, `netconfig`, `dhcp`, `ping HOST [COUNT]`, `dns NAME`, `fetch HOST PORT PATH`, `fw [block\|allow\|remove] tcp\|udp PORT` | Works | output in the serial log and screenshot |
| Inbound firewall for the TCP 8080 service (protocol/port rules, default allow) | Works | `fw block tcp 8080` → curl refused; `fw allow tcp 8080` → curl accepted |
| GemFS v1 filesystem, ATA PIO driver, commands `disk`, `format`, `ls`, `cat`, `write`, `mkdir`, `rm`, `rmdir`, `chmod`, persistence | Works | two-boot QEMU test + 23 host tests |
| Terminal with `gemini> ` prompt, line editor, history (16 entries), system commands | Works | QEMU test + host tests |
| Own GDT/TSS, 256-entry IDT, remapped 8259 PIC, 100 Hz PIT, PS/2 keyboard on IRQ1, 78x45 console with scrolling | Works | serial log, QEMU tests, screenshot |
| Bitmap PMM, own page tables for the heap (64 pages) and the e1000 MMIO window (32 pages), free-list heap | Works | serial log + `mem` command |
| Host module tests | 112 tests passed | `cargo test` |

## Not present in 0.5.0

- TLS/HTTPS, IPv6, IP fragmentation, application UDP beyond DHCP/DNS, multi-connection TCP (one client and one server at a time, no full retransmission or congestion control)
- Automatic DHCP lease renewal and automatic reconfiguration on link changes
- DNS A records from one server only; `fetch` is HTTP/1.0 only, no chunked encoding, redirects or proxies
- Firewall is inbound only for the TCP 8080 service, stateless, with no outbound filtering and no address rules
- Execution of external programs, quoting, pipes, redirection, variables; history is not persistent
- Scheduler, multitasking, userspace, Ring 3, syscalls (not introduced by any milestone yet)
- APIC timer, IOAPIC, SMP; NMI and double fault have IST stacks configured but are not exercised
- Keyboard layouts other than US and USB HID keyboards
- Users other than root and full permissions: GemFS enforces only the owner bits (uid 0)
- Disks beyond the primary master, LBA48, DMA, IRQ14 and ATAPI/CD-ROM
- Ollama/Gemini AI assistant: design only in [docs/AI.md](docs/AI.md) and [docs/AI_SERVICE_DESIGN.md](docs/AI_SERVICE_DESIGN.md) (0.6); processes/syscalls, per-process networking and TLS with certificate verification are still missing
- Graphical desktop, windows, taskbar, file manager, settings (0.7)
- ARMv6 / Raspberry Pi 1 port: notes only in [docs/RASPBERRY_PI_1.md](docs/RASPBERRY_PI_1.md) (0.8); **no ARM image has been produced**
- Installer and distributed disk images (0.9): `make-disk.sh` only creates a blank 1 MiB raw image for QEMU
- VirtualBox: the ISO is prepared for BIOS and UEFI, but it was **not verified** in this environment; the VirtualBox-emulated e1000 NIC was not tested
- Real hardware: not verified (neither physical x86_64 nor a real Intel NIC)

## Quick start

Requirements: Linux x86_64 with Rust (rustup), `xorriso`, `qemu-system-x86_64`, `make`, `cc`, `curl`. The QEMU tests also need `python3` (local HTTP server for `fetch`) and `curl` (TCP 8080 service check). The toolchain is pinned by `rust-toolchain.toml` (Rust 1.101.0 + `x86_64-unknown-none` target).

```bash
./scripts/build-iso.sh          # build kernel + hybrid ISO into build/
./scripts/make-disk.sh          # create the blank 1 MiB raw image (optional: run-qemu creates it if missing)
./scripts/run-qemu.sh           # interactive boot (e1000 network, DHCP, ATA disk)
./tests/boot_qemu.sh            # automated BIOS test: 126 checks, two boots on the same disk
./tests/boot_qemu.sh uefi       # automated UEFI test (needs OVMF)
```

On the first boot the disk is blank: run `format` in the terminal, then for example `mkdir docs`, `write docs/note.txt hello`, `ls docs`, `cat docs/note.txt`, `chmod 400 docs/note.txt`. Files stay in `build/gemini-disk-0.5.0.img` between runs; `scripts/make-disk.sh --force` erases it.

Networking uses QEMU user-mode networking: the kernel receives `10.0.2.15/24` via DHCP (gateway `10.0.2.2`, DNS `10.0.2.3`). Terminal examples: `net`, `ping 10.0.2.2 3`, `dns example.com`, `netconfig 10.0.2.16 255.255.255.0 10.0.2.2 10.0.2.3`, `dhcp`, `fw block tcp 8080`, `fw allow tcp 8080`. With `run-qemu.sh` host port 18080 is forwarded to the guest HTTP service on 8080: from the host run `curl http://127.0.0.1:18080/` (override with `GEMINI_HOSTFWD_PORT=...`). For a local `fetch` test server: `python3 -m http.server 8000 --bind 127.0.0.1 --directory build/http-root`, then `fetch 10.0.2.2 8000 /index.html`. `dns` needs a working host resolver; the rest of the QEMU network is isolated from the Internet.

See [docs/BUILD.md](docs/BUILD.md) for details and [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for common problems (both in Italian).

## 0.5.0 artifact

Last build verified in this environment (details in [docs/TESTING.md](docs/TESTING.md), Italian):

| Field | Value |
|---|---|
| File | `build/gemini-os-0.5.0-x86_64.iso` |
| Format | Hybrid ISO 9660/Rock Ridge/Joliet + El Torito BIOS/UEFI + HFS+ |
| Bootloader | Limine 12.12.0 (protocol base revision 6) |
| Size | 5,017,600 bytes |
| SHA256 | `4999f5e10697bda8190d3c1ce4d29daabfa03f5550ae754038479ecb98bbeb83` |
| Kernel ELF | 229,368 bytes, entry `0xffffffff800076b0`, SHA256 `084c7944ef64e8e783d71376bb0edd4b74ac1a668d4e06f13d361b9b1fbda2ad` |
| Blank disk (`scripts/make-disk.sh`) | `build/gemini-disk-0.5.0.img`, 1,048,576 bytes, SHA256 `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58` |

Each run of `scripts/build-iso.sh` regenerates the ISO, the `.sha256` file and a manifest (`build/gemini-os-0.5.0-x86_64.manifest.txt`) with version, size, SHA256 and UTC build date. The ISO is not bit-for-bit reproducible yet (it contains timestamps). The ISO is **not signed** and has not been tested on VirtualBox or real hardware.

## Repository layout

```text
kernel/                     no_std Rust kernel (entry, boot log, paging, heap, timer, input, disk, fs, net, terminal, console, panic handler)
kernel/src/arch/x86_64/     port I/O (inb/outb, inl/outl), GDT/TSS, IDT, 8259 PIC, Local APIC pass-through
kernel/src/disk.rs          ATA disk state and KernelDisk block device
kernel/src/fs.rs            global GemFS instance used by the terminal
kernel/src/pci.rs           PCI scan (ports 0xCF8/0xCFC), e1000 8086:100E lookup, BAR0
kernel/src/net/             e1000 driver (DMA, RX/TX rings), network stack, HTTP services, commands
arch/x86_64/linker.ld       x86_64 linker script (higher half, .limine_requests section)
arch/x86_64/isr.S           Intel-syntax interrupt stubs (48 vectors + reserved stub)
drivers/serial-16550/       gemini-serial: 16550 UART driver on COM1 (no_std, host-testable)
drivers/framebuffer/        gemini-framebuffer: 32-bpp framebuffer, 8x8 font, TextGrid (no_std, host-testable)
drivers/keyboard-ps2/       gemini-keyboard: i8042 controller and scan code set 1 decoder (no_std, host-testable)
drivers/mouse-ps2/          gemini-mouse: PS/2 mouse on the i8042 auxiliary port/IRQ12 and 3-byte packet decoder (no_std, host-testable)
drivers/pit-8253/           gemini-pit: PIT 8253/8254 divisor calculation (no_std, host-testable)
drivers/ata-pio/            gemini-ata: ATA PIO LBA28 driver for the primary master (no_std, host-testable)
drivers/e1000/              gemini-e1000: e1000 82540EM registers, descriptors and helpers (no_std, host-testable)
crates/gemini-memory/       Limine memory map, bitmap PMM, page-table indices (no_std, host-testable)
crates/gemini-alloc/        free-list allocator for the kernel (no_std, host-testable)
crates/gemini-shell/        line editor, command history, parser (no_std, host-testable)
crates/gemini-fs/           GemFS v1: superblock, inodes, bitmap, directories, permissions (no_std, host-testable)
crates/gemini-net/          protocol stack: eth, arp, ipv4, icmp, udp, tcp, dhcp, dns, firewall (no_std, host-testable)
boot/limine.conf            Limine boot configuration
scripts/build-iso.sh        verified Limine download, kernel build, ISO, checksum, manifest
scripts/make-disk.sh        blank 1 MiB raw disk image, checksum, manifest
scripts/run-qemu.sh         interactive QEMU boot with e1000 user networking and an ATA disk
tests/boot_qemu.sh          automated QEMU test (BIOS/UEFI, two boots, keyboard, terminal, filesystem, network, persistence)
docs/                       architecture, build, security, roadmap, tests, AI, Pi 1, VirtualBox
.github/workflows/ci.yml    CI: fmt, clippy, host tests, ISO build, BIOS/UEFI boot tests, artifacts
CHANGELOG.md                release history
```

Networking lives in the kernel (`kernel/src/net/`, `crates/gemini-net`, `drivers/e1000`), not in a separate `networking/` directory. Directories planned for later milestones (`services/ai-service/`, `desktop/`, `applications/`, `installer/`, `scheduler/`, `arch/armv6/`) **do not exist yet**: they will be created only when they contain real code.

## Desktop 0.7 — Liquid Glass

The Limine menu offers two boot modes: **GEMINI-OS 0.7 preview (desktop)**
(default) and the interactive terminal. The desktop is a native `no_std` Rust
framebuffer compositor (`kernel/src/desktop.rs` + `kernel/src/desktop/`) with
no external UI framework:

- **Real frosted glass**: the aurora wallpaper is generated and blurred once
  at quarter resolution (two-pass box blur) into a backdrop cache; glass
  panels mix that blurred backdrop with a tint (opacity 50–90%), a top sheen,
  a specular border and a soft drop shadow. Frames are composed in a RAM back
  buffer and presented atomically (double buffering); primitives use integer
  fixed-point math to stay fast under QEMU TCG emulation.
- **Window manager**: up to 5 overlapping windows with focus, z-order,
  animated open/close/minimize/maximize/restore, keyboard move (`W`) and
  resize (`R`) modes, and controls in each title bar. A PS/2 mouse on IRQ12
  drives a visible pointer: clicks focus windows and press buttons
  (title-bar controls, dock, top bar, overlays, Settings rows, Monitor tabs,
  Files rows, Dashboard tiles); a title-bar drag moves a window and a
  bottom-right corner drag resizes it.
- **Chrome**: top bar with RTC clock/date, mode chip, FPS chip, quick
  settings and notifications; bottom dock with app icons, running indicators
  and tooltips; toast notifications.
- **Apps**: Dashboard, Files (GemFS browser), System Monitor (measured frame
  time, FPS, CPU load, frame history, memory, kernel, network, storage),
  Settings (accent, glass opacity, reduced effects, FPS chip, 24-hour clock,
  do-not-disturb, About) and AI Assistant (Ring 3 service
  facts and readiness checklist; the provider backend is still inactive).
- **Overlays**: launcher (`SPACE`), quick settings (`Q`), notifications
  (`N`), calendar (`C`) and About (`I`).

Keys: `1`–`5` open/focus apps, `SPACE` launcher, `TAB` cycle windows,
`W` move, `R` resize, `M` maximize/restore, `Z` minimize, `X` close,
`Q` quick settings, `N` notifications, `C` calendar, `I` About. The text
terminal is also a desktop app in a window (`6` or the launcher) and runs the
same commands; `T` no longer leaves the desktop.
**Reduced effects** disables blur, shadows and animations.
Settings live in memory only; no user data or configuration files are touched.

`tests/desktop_qemu.py` boots the desktop entry in QEMU (BIOS), captures 30
real framebuffer screenshots and verifies apps, monitor tabs, overlays,
window controls, move/resize modes, reduced effects, mouse clicks,
title-bar drag, corner resize and the terminal handoff. Measured in QEMU TCG (no KVM): wallpaper + blur cache ~0.21 s at
start, ~90–115 ms per full frame with one window, ~200–320 ms with several
overlapping windows or live animations.

## Security

Kernel 0.5.0 is an experimental prototype: everything runs in Ring 0, single-core, without userspace or privilege separation. With 0.5 the network stack and HTTP service run in Ring 0 and there is no TLS, authentication or process isolation: use the network only in isolated QEMU test setups and do not expose port 8080 on untrusted networks. The terminal runs only kernel built-in commands. GemFS enforces only owner (uid 0) permissions and has no journal or encryption. Limits and plan: [docs/SECURITY.md](docs/SECURITY.md) (Italian). No API keys or secrets are present in the repository, the ISO or the logs.

## Documentation

- [Architecture](docs/ARCHITECTURE.md) — 0.5 design (network included) and planned architecture (Italian)
- [Build and QEMU](docs/BUILD.md) — toolchain, local build, running with network and disk, artifact verification (Italian)
- [VirtualBox](docs/VIRTUALBOX.md) — VM setup (status: not verified; Italian)
- [Raspberry Pi 1 / ARMv6](docs/RASPBERRY_PI_1.md) — hardware/firmware analysis and plan (not implemented; Italian)
- [AI assistant](docs/AI.md) — Ollama/Gemini requirements; [0.6 service design and prerequisites](docs/AI_SERVICE_DESIGN.md) (not implemented in 0.5; Italian)
- [Security](docs/SECURITY.md), [Roadmap](docs/ROADMAP.md), [Compatibility matrix](docs/COMPATIBILITY.md), [Test report](docs/TESTING.md), [Troubleshooting](docs/TROUBLESHOOTING.md), [Changelog](CHANGELOG.md) (Italian)

## Credits

- [Limine](https://github.com/Limine-Bootloader/Limine) 12.12.0 (BSD-2-Clause), bootloader and protocol.
- `font8x8_basic` by Daniel Hepper, Public Domain, based on Marcel Sondaar's IBM VGA public-domain fonts; table included in `drivers/framebuffer/src/font.rs`.

No license has been chosen for the GEMINI-OS project yet.
