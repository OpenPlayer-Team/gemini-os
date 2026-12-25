# GEMINI-OS

**GEMINI-OS** is an original operating system written mainly in Rust: a `no_std` bare-metal kernel, a modern desktop, a terminal, services and an AI assistant with Ollama and Google Gemini. It is not a renamed Linux distribution: the kernel does not use Linux, GRUB or operating-system libraries.

> **Status: 0.1.0, experimental.** This release implements and verifies only the first milestone: x86_64 bare-metal boot with Limine. Desktop, terminal, filesystem, networking, AI and ARMv6 are not present yet.

![GEMINI-OS 0.1.0 boot screen in QEMU](docs/images/boot-0.1.0.png)

*Real kernel 0.1.0 screen captured from QEMU with `screendump` (BIOS + Limine 12.12.0, 1280x800x32). The report shows real data provided by the bootloader and read by the kernel.*

## What works today (verified in QEMU)

| Component | 0.1.0 status | Evidence |
|---|---|---|
| x86_64 boot from ISO with Limine 12.12.0 (BIOS/SeaBIOS) | Works | `tests/boot_qemu.sh` |
| x86_64 boot from ISO with Limine 12.12.0 (UEFI/OVMF) | Works | `tests/boot_qemu.sh uefi` |
| Limine protocol base revision 6, requests, validation | Works | serial log |
| COM1 16550 serial, 115200 8N1, loopback self-test | Works | serial log |
| 32-bpp RGB framebuffer, drawing primitives, 8x8 font | Works | screenshot + host tests |
| Memory map, HHDM, cmdline, firmware metadata | Works (summary) | serial log |
| Panic handler (serial + screen) | Present; not triggered on a normal boot | code |
| Host tests for modules (memory, serial, framebuffer) | 16 tests passed | `cargo test` |

## Not present in 0.1.0

- Own GDT/IDT, interrupts, timer, scheduler, keyboard driver (milestones 0.2/0.3)
- Memory allocator, own paging, filesystem, storage (0.2/0.4)
- Networking and services (0.5)
- Ollama/Gemini AI assistant: design only in [docs/AI.md](docs/AI.md) (0.6)
- Graphical desktop, windows, taskbar, terminal, file manager, settings (0.7)
- ARMv6 / Raspberry Pi 1 port: notes only in [docs/RASPBERRY_PI_1.md](docs/RASPBERRY_PI_1.md) (0.8); **no ARM image has been produced**
- Installer and disk images (0.9)
- VirtualBox: the ISO is prepared for BIOS and UEFI, but it was **not verified** in this environment
- Real hardware: not verified

## Quick start

Requirements: Linux x86_64 with Rust (rustup), `xorriso`, `qemu-system-x86_64`, `make`, `cc`, `curl`. The toolchain is pinned by `rust-toolchain.toml` (Rust 1.101.0 + `x86_64-unknown-none` target).

```bash
./scripts/build-iso.sh          # build kernel + hybrid ISO into build/
./scripts/run-qemu.sh           # interactive boot (window + serial)
./tests/boot_qemu.sh            # automated BIOS boot test with timeout and serial log
./tests/boot_qemu.sh uefi       # automated UEFI boot test (needs OVMF)
```

See [docs/BUILD.md](docs/BUILD.md) for details and [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for common problems (Italian).

## 0.1.0 artifact

Last build verified in this environment (details in [docs/TESTING.md](docs/TESTING.md), Italian):

| Field | Value |
|---|---|
| File | `build/gemini-os-0.1.0-x86_64.iso` |
| Format | Hybrid ISO 9660/Rock Ridge/Joliet + El Torito BIOS/UEFI + HFS+ |
| Bootloader | Limine 12.12.0 (protocol base revision 6) |
| Size | 4,890,624 bytes |
| SHA256 | `45aa727b1850a9ad80fa815d92aabfbcb828fb711cb1e7e4342c696864d75a98` |
| Kernel ELF | 100,816 bytes, SHA256 `1ef5c7673e4bd4ebc08857ca6a4eaedc4aa5588593a47729a6dc9bdb7eb661c2` |

Each run of `scripts/build-iso.sh` regenerates the ISO, the `.sha256` file and a manifest (`build/gemini-os-0.1.0-x86_64.manifest.txt`) with version, size, SHA256 and UTC build date. The ISO is not bit-for-bit reproducible yet (it contains timestamps). The ISO is **not signed** and has not been tested on VirtualBox or real hardware.

## Repository layout

```text
kernel/                     no_std Rust kernel (entry, Limine requests, boot report, panic handler)
arch/x86_64/linker.ld       x86_64 linker script (higher half, .limine_requests section)
drivers/serial-16550/       no_std crate: 16550 UART driver on COM1
drivers/framebuffer/        no_std crate: 32-bpp RGB framebuffer, primitives, 8x8 font
crates/gemini-memory/       no_std crate: memory-map types and summary, host-testable
boot/limine.conf            Limine boot configuration
scripts/build-iso.sh        verified Limine download, kernel build, ISO, checksum, manifest
scripts/run-qemu.sh         interactive QEMU boot
tests/boot_qemu.sh          automated QEMU boot test (BIOS and UEFI)
docs/                       architecture, build, security, roadmap, tests, AI, Pi 1, VirtualBox
.github/workflows/ci.yml    CI: fmt, clippy, host tests, ISO build, BIOS/UEFI boot tests, artifacts
CHANGELOG.md                release history
```

Directories planned for later milestones (`interrupts/`, `scheduler/`, `filesystem/`, `networking/`, `services/ai-service/`, `desktop/`, `applications/`, `installer/`, `arch/armv6/`) **do not exist yet**: they will be created only when they contain real code.

## Security

Kernel 0.1.0 is an experimental prototype without privilege separation, userspace, IDT or networking. Do not use it on exposed systems or with important data. Limits and plan: [docs/SECURITY.md](docs/SECURITY.md) (Italian). No API keys or secrets are present in the repository, the ISO or the logs.

## Documentation

- [Architecture](docs/ARCHITECTURE.md) — 0.1 design and planned architecture (Italian)
- [Build and QEMU](docs/BUILD.md) — toolchain, local build, running, artifact verification (Italian)
- [VirtualBox](docs/VIRTUALBOX.md) — VM setup (status: not verified; Italian)
- [Raspberry Pi 1 / ARMv6](docs/RASPBERRY_PI_1.md) — hardware/firmware analysis and plan (not implemented; Italian)
- [AI assistant](docs/AI.md) — Ollama/Gemini design and secret handling (not implemented in 0.1; Italian)
- [Security](docs/SECURITY.md), [Roadmap](docs/ROADMAP.md), [Compatibility matrix](docs/COMPATIBILITY.md), [Test report](docs/TESTING.md), [Troubleshooting](docs/TROUBLESHOOTING.md), [Changelog](CHANGELOG.md) (Italian)

## Credits

- [Limine](https://github.com/limine-bootloader/limine) 12.12.0 (BSD-2-Clause), bootloader and protocol.
- `font8x8_basic` by Daniel Hepper, Public Domain, based on Marcel Sondaar's IBM VGA public-domain fonts; table included in `drivers/framebuffer/src/font.rs`.

No license has been chosen for the GEMINI-OS project yet.
