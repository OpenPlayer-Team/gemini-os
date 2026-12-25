# GEMINI-OS

**GEMINI-OS** is an original operating system written mainly in Rust: a `no_std` bare-metal kernel, a modern desktop, a terminal, services and an AI assistant with Ollama and Google Gemini. It is not a renamed Linux distribution: the kernel does not use Linux, GRUB or operating-system libraries.

> **Status: 0.2.0, experimental.** This release implements kernel-managed memory, GDT/IDT, interrupts, timer, an active PS/2 keyboard and a framebuffer text console. Desktop, terminal with commands, filesystem, networking, AI and ARMv6 are not present yet.

![GEMINI-OS 0.2.0 text console in QEMU](docs/images/console-0.2.0.png)

*Real kernel 0.2.0 screen captured from QEMU with `screendump` (BIOS + Limine 12.12.0, 1280x800x32). The console shows the boot log, the `gemini> ` prompt and text typed through the PS/2 keyboard.*

## What works today (verified in QEMU)

| Component | 0.2.0 status | Evidence |
|---|---|---|
| x86_64 boot from ISO with Limine 12.12.0 (BIOS/SeaBIOS and UEFI/OVMF) | Works | `tests/boot_qemu.sh` and `uefi` |
| Limine protocol base revision 6, requests, validation | Works | serial log |
| COM1 16550 serial, 115200 8N1, loopback self-test | Works | serial log |
| 32-bpp RGB framebuffer, primitives, 8x8 font | Works | screenshot + host tests |
| Own GDT/TSS (`CS=0x8`, `TR=0x18`) and 256-entry IDT | Works | serial log + `int3` self-test |
| Exceptions, remapped 8259 PIC (vectors 32..47), LINT0 ExtINT pass-through | Works | serial log (QEMU BIOS and UEFI) |
| 100 Hz PIT timer on IRQ0 | Works | 10-tick self-test |
| PS/2 keyboard on IRQ1 (scan code set 1, Shift, Caps Lock, Backspace, Enter) | Works | real input `geminix`+Backspace+Enter → `Console input: "gemini"` |
| 78x45 text console with prompt, echo, Backspace and scrolling | Works | QEMU test (30 lines past the grid + `ok`) and screenshot |
| Bitmap PMM (up to 4 GiB, 4 KiB frames) and own page tables for 64 heap pages (256 KiB) | Works | serial log + write/read check |
| Free-list heap with `#[global_allocator]` and `Vec`/`Box` self-test (sum 5050) | Works | serial log |
| Panic handler (serial + panic screen) | Present; not triggered on a normal boot | code |
| Host module tests | 52 tests passed | `cargo test` |

## Not present in 0.2.0

- Terminal with commands, line editing and history (0.3): the console only accepts and echoes text
- Scheduler, multitasking, userspace, Ring 3, syscalls (not introduced by any milestone yet)
- APIC timer, IOAPIC, SMP; NMI and double fault have IST stacks configured but are not exercised
- Keyboard layouts other than US and USB HID keyboards
- Filesystem, storage and disk (0.4)
- Networking and services (0.5)
- Ollama/Gemini AI assistant: design only in [docs/AI.md](docs/AI.md) (0.6)
- Graphical desktop, windows, taskbar, file manager, settings (0.7)
- ARMv6 / Raspberry Pi 1 port: notes only in [docs/RASPBERRY_PI_1.md](docs/RASPBERRY_PI_1.md) (0.8); **no ARM image has been produced**
- Installer and disk images (0.9)
- VirtualBox: the ISO is prepared for BIOS and UEFI, but it was **not verified** in this environment
- Real hardware: not verified

## Quick start

Requirements: Linux x86_64 with Rust (rustup), `xorriso`, `qemu-system-x86_64`, `make`, `cc`, `curl`. The toolchain is pinned by `rust-toolchain.toml` (Rust 1.101.0 + `x86_64-unknown-none` target).

```bash
./scripts/build-iso.sh          # build kernel + hybrid ISO into build/
./scripts/run-qemu.sh           # interactive boot (text console + serial)
./tests/boot_qemu.sh            # automated BIOS test: 31 checks + keyboard + scroll
./tests/boot_qemu.sh uefi       # automated UEFI test (needs OVMF)
```

See [docs/BUILD.md](docs/BUILD.md) for details and [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for common problems (Italian).

## 0.2.0 artifact

Last build verified in this environment (details in [docs/TESTING.md](docs/TESTING.md), Italian):

| Field | Value |
|---|---|
| File | `build/gemini-os-0.2.0-x86_64.iso` |
| Format | Hybrid ISO 9660/Rock Ridge/Joliet + El Torito BIOS/UEFI + HFS+ |
| Bootloader | Limine 12.12.0 (protocol base revision 6) |
| Size | 4,921,344 bytes |
| SHA256 | `b2c309cd4d901e807646d5c83e2a49e9dbe5172cce1d19ae5bea8292bfd8b0ac` |
| Kernel ELF | 131,408 bytes, entry `0xffffffff80002fda`, SHA256 `5df484463caac14c39a4d6393e1a02fecd0bf1a1cf154e627c9e9350adc74e5c` |

Each run of `scripts/build-iso.sh` regenerates the ISO, the `.sha256` file and a manifest (`build/gemini-os-0.2.0-x86_64.manifest.txt`) with version, size, SHA256 and UTC build date. The ISO is not bit-for-bit reproducible yet (it contains timestamps). The ISO is **not signed** and has not been tested on VirtualBox or real hardware.

## Repository layout

```text
kernel/                     no_std Rust kernel (entry, boot log, paging, heap, timer, input, console, panic handler)
kernel/src/arch/x86_64/     port I/O, GDT/TSS, IDT, 8259 PIC, Local APIC pass-through
arch/x86_64/linker.ld       x86_64 linker script (higher half, .limine_requests section)
arch/x86_64/isr.S           Intel-syntax interrupt stubs (48 vectors + reserved stub)
drivers/serial-16550/       gemini-serial: 16550 UART driver on COM1 (no_std, host-testable)
drivers/framebuffer/        gemini-framebuffer: 32-bpp framebuffer, 8x8 font, TextGrid (no_std, host-testable)
drivers/keyboard-ps2/       gemini-keyboard: i8042 controller and scan code set 1 decoder (no_std, host-testable)
drivers/pit-8253/           gemini-pit: PIT 8253/8254 divisor calculation (no_std, host-testable)
crates/gemini-memory/       Limine memory map, bitmap PMM, page-table indices (no_std, host-testable)
crates/gemini-alloc/        free-list allocator for the kernel (no_std, host-testable)
boot/limine.conf            Limine boot configuration
scripts/build-iso.sh        verified Limine download, kernel build, ISO, checksum, manifest
scripts/run-qemu.sh         interactive QEMU boot
tests/boot_qemu.sh          automated QEMU test (BIOS/UEFI, keyboard via monitor, scrolling, screenshot)
docs/                       architecture, build, security, roadmap, tests, AI, Pi 1, VirtualBox
.github/workflows/ci.yml    CI: fmt, clippy, host tests, ISO build, BIOS/UEFI boot tests, artifacts
CHANGELOG.md                release history
```

Directories planned for later milestones (`scheduler/`, `filesystem/`, `networking/`, `services/ai-service/`, `desktop/`, `applications/`, `installer/`, `arch/armv6/`) **do not exist yet**: they will be created only when they contain real code.

## Security

Kernel 0.2.0 is an experimental prototype: everything runs in Ring 0, single-core, with interrupts enabled but without userspace, privilege separation, networking or filesystem. Heap pages are RW without NX. Do not use it on exposed systems or with important data. Limits and plan: [docs/SECURITY.md](docs/SECURITY.md) (Italian). No API keys or secrets are present in the repository, the ISO or the logs.

## Documentation

- [Architecture](docs/ARCHITECTURE.md) — 0.2 design and planned architecture (Italian)
- [Build and QEMU](docs/BUILD.md) — toolchain, local build, running, artifact verification (Italian)
- [VirtualBox](docs/VIRTUALBOX.md) — VM setup (status: not verified; Italian)
- [Raspberry Pi 1 / ARMv6](docs/RASPBERRY_PI_1.md) — hardware/firmware analysis and plan (not implemented; Italian)
- [AI assistant](docs/AI.md) — Ollama/Gemini design and secret handling (not implemented in 0.2; Italian)
- [Security](docs/SECURITY.md), [Roadmap](docs/ROADMAP.md), [Compatibility matrix](docs/COMPATIBILITY.md), [Test report](docs/TESTING.md), [Troubleshooting](docs/TROUBLESHOOTING.md), [Changelog](CHANGELOG.md) (Italian)

## Credits

- [Limine](https://github.com/limine-bootloader/limine) 12.12.0 (BSD-2-Clause), bootloader and protocol.
- `font8x8_basic` by Daniel Hepper, Public Domain, based on Marcel Sondaar's IBM VGA public-domain fonts; table included in `drivers/framebuffer/src/font.rs`.

No license has been chosen for the GEMINI-OS project yet.
