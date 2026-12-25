# GEMINI-OS

**GEMINI-OS** is an original operating system written mainly in Rust: a `no_std` bare-metal kernel, a modern desktop, a terminal, services and an AI assistant with Ollama and Google Gemini. It is not a renamed Linux distribution: the kernel does not use Linux, GRUB or operating-system libraries.

> **Status: 0.4.0, experimental.** This release adds storage and a filesystem: a real ATA PIO driver, the original GemFS v1 filesystem with permissions, and terminal commands that read and write real files on disk. The interactive terminal, kernel-managed memory, interrupts, timer, active PS/2 keyboard and framebuffer console come from 0.3. Desktop, networking, AI and ARMv6 are not present yet.

![GEMINI-OS 0.4.0 terminal in QEMU](docs/images/terminal-0.4.0.png)

*Real kernel 0.4.0 screen captured from QEMU with `screendump` (BIOS + Limine 12.12.0, 1280x800x32, 1 MiB ATA disk). The terminal shows the real output of `disk`, `ls /`, `ls docs` and `cat docs/note.txt`, with permissions and sizes read from GemFS on disk.*

## What works today (verified in QEMU)

| Component | 0.4.0 status | Evidence |
|---|---|---|
| x86_64 boot from ISO with Limine 12.12.0 (BIOS/SeaBIOS and UEFI/OVMF) | Works | `tests/boot_qemu.sh` and `uefi` |
| Limine protocol base revision 6, requests, validation | Works | serial log |
| COM1 16550 serial, 115200 8N1, loopback self-test | Works | serial log |
| 32-bpp RGB framebuffer, primitives, 8x8 font, 78x45 TextGrid | Works | screenshot + host tests |
| Terminal with `gemini> ` prompt and editable line: cursor, mid-line insert, Backspace, Left/Right/Home/End, Delete | Works | QEMU test (Left, Home, End, Backspace) + host tests (also Right and Delete) |
| Built-in commands: `help`, `mem`, `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear` | Works | output in the serial log and screenshot |
| In-memory history (16 entries, Up/Down, draft restored) | Works | QEMU test (Up/Up/Down/Down + `history`) |
| ATA PIO driver (primary master, LBA28, 512-byte sectors, polling, flush) | Works in QEMU (IDE disk `QEMU HARDDISK`, 2048 sectors) | serial log + 6 host tests |
| GemFS v1 filesystem (superblock, 64 inodes, bitmap, directories, files up to 4096 bytes, owner permissions) | Works | two-boot QEMU test + 17 host tests |
| Filesystem commands: `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH` | Works | output in the serial log and screenshot |
| Persistence after restart (files, directories, permissions, counters) | Works | boot B in a new QEMU process on the same disk |
| Own GDT/TSS (`CS=0x8`, `TR=0x18`) and 256-entry IDT | Works | serial log + `int3` self-test |
| Exceptions, remapped 8259 PIC (vectors 32..47), LINT0 ExtINT pass-through | Works | serial log (QEMU BIOS and UEFI) |
| 100 Hz PIT timer on IRQ0, real tick counter | Works | 10-tick self-test; `ticks` and `uptime` commands |
| PS/2 keyboard on IRQ1 (scan code set 1, letters, symbols, Backspace, Enter, arrows, Home, End, Delete) | Works | real input through the QEMU monitor |
| Console scrolling past 45 rows | Works | 30 empty lines and `ticks` command after scrolling |
| Bitmap PMM (up to 4 GiB) and own page tables for 64 heap pages (256 KiB) | Works | serial log + `mem` command |
| Free-list heap with `#[global_allocator]` and `Vec`/`Box` self-test (sum 5050) | Works | serial log + `mem` command |
| Panic handler (serial + panic screen) | Present; not triggered on a normal boot | code |
| Host module tests | 92 tests passed | `cargo test` |

## Not present in 0.4.0

- Execution of external programs, quoting, pipes, redirection, variables; history is not persistent
- Scheduler, multitasking, userspace, Ring 3, syscalls (not introduced by any milestone yet)
- APIC timer, IOAPIC, SMP; NMI and double fault have IST stacks configured but are not exercised
- Keyboard layouts other than US and USB HID keyboards
- Users other than root and full permissions: GemFS enforces only the owner bits (uid 0); no ACLs, symlinks, journal, cache, fsck or multiple mounts
- Disks beyond the primary master, LBA48, DMA, IRQ14 and ATAPI/CD-ROM
- Networking and services (0.5)
- Ollama/Gemini AI assistant: design only in [docs/AI.md](docs/AI.md) (0.6)
- Graphical desktop, windows, taskbar, file manager, settings (0.7)
- ARMv6 / Raspberry Pi 1 port: notes only in [docs/RASPBERRY_PI_1.md](docs/RASPBERRY_PI_1.md) (0.8); **no ARM image has been produced**
- Installer and distributed disk images (0.9): `make-disk.sh` only creates a blank 1 MiB raw image for QEMU
- VirtualBox: the ISO is prepared for BIOS and UEFI, but it was **not verified** in this environment
- Real hardware: not verified

## Quick start

Requirements: Linux x86_64 with Rust (rustup), `xorriso`, `qemu-system-x86_64`, `make`, `cc`, `curl`. The toolchain is pinned by `rust-toolchain.toml` (Rust 1.101.0 + `x86_64-unknown-none` target).

```bash
./scripts/build-iso.sh          # build kernel + hybrid ISO into build/
./scripts/make-disk.sh          # create the blank 1 MiB raw image (optional: run-qemu creates it if missing)
./scripts/run-qemu.sh           # interactive boot (terminal + serial + ATA disk)
./tests/boot_qemu.sh            # automated BIOS test: 92 checks, two boots on the same disk
./tests/boot_qemu.sh uefi       # automated UEFI test (needs OVMF)
```

On the first boot the disk is blank: run `format` in the terminal, then for example `mkdir docs`, `write docs/note.txt hello`, `ls docs`, `cat docs/note.txt`, `chmod 400 docs/note.txt`. Files stay in `build/gemini-disk-0.4.0.img` between runs; `scripts/make-disk.sh --force` erases it.

See [docs/BUILD.md](docs/BUILD.md) for details and [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for common problems (both in Italian).

## 0.4.0 artifact

Last build verified in this environment (details in [docs/TESTING.md](docs/TESTING.md), Italian):

| Field | Value |
|---|---|
| File | `build/gemini-os-0.4.0-x86_64.iso` |
| Format | Hybrid ISO 9660/Rock Ridge/Joliet + El Torito BIOS/UEFI + HFS+ |
| Bootloader | Limine 12.12.0 (protocol base revision 6) |
| Size | 4,970,496 bytes |
| SHA256 | `175db8d4d8448dfe67a0857dff99033c1dec338545f3ba932ba906b0b1898f62` |
| Kernel ELF | 180,920 bytes, entry `0xffffffff8000442e`, SHA256 `033e6e6e6541780f4ce66745341c296aa64fe5109f0355fa545053da52726419` |
| Blank disk (`scripts/make-disk.sh`) | `build/gemini-disk-0.4.0.img`, 1,048,576 bytes, SHA256 `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58` |

Each run of `scripts/build-iso.sh` regenerates the ISO, the `.sha256` file and a manifest (`build/gemini-os-0.4.0-x86_64.manifest.txt`) with version, size, SHA256 and UTC build date. The ISO is not bit-for-bit reproducible yet (it contains timestamps). The ISO is **not signed** and has not been tested on VirtualBox or real hardware.

## Repository layout

```text
kernel/                     no_std Rust kernel (entry, boot log, paging, heap, timer, input, disk, fs, terminal, console, panic handler)
kernel/src/arch/x86_64/     port I/O, GDT/TSS, IDT, 8259 PIC, Local APIC pass-through
kernel/src/disk.rs          ATA disk state and KernelDisk block device
kernel/src/fs.rs            global GemFS instance used by the terminal
arch/x86_64/linker.ld       x86_64 linker script (higher half, .limine_requests section)
arch/x86_64/isr.S           Intel-syntax interrupt stubs (48 vectors + reserved stub)
drivers/serial-16550/       gemini-serial: 16550 UART driver on COM1 (no_std, host-testable)
drivers/framebuffer/        gemini-framebuffer: 32-bpp framebuffer, 8x8 font, TextGrid (no_std, host-testable)
drivers/keyboard-ps2/       gemini-keyboard: i8042 controller and scan code set 1 decoder (no_std, host-testable)
drivers/pit-8253/           gemini-pit: PIT 8253/8254 divisor calculation (no_std, host-testable)
drivers/ata-pio/            gemini-ata: ATA PIO LBA28 driver for the primary master (no_std, host-testable)
crates/gemini-memory/       Limine memory map, bitmap PMM, page-table indices (no_std, host-testable)
crates/gemini-alloc/        free-list allocator for the kernel (no_std, host-testable)
crates/gemini-shell/        line editor, command history, parser (no_std, host-testable)
crates/gemini-fs/           GemFS v1: superblock, inodes, bitmap, directories, permissions (no_std, host-testable)
boot/limine.conf            Limine boot configuration
scripts/build-iso.sh        verified Limine download, kernel build, ISO, checksum, manifest
scripts/make-disk.sh        blank 1 MiB raw disk image, checksum, manifest
scripts/run-qemu.sh         interactive QEMU boot with an ATA disk
tests/boot_qemu.sh          automated QEMU test (BIOS/UEFI, two boots, keyboard, terminal, filesystem, persistence)
docs/                       architecture, build, security, roadmap, tests, AI, Pi 1, VirtualBox
.github/workflows/ci.yml    CI: fmt, clippy, host tests, ISO build, BIOS/UEFI boot tests, artifacts
CHANGELOG.md                release history
```

Directories planned for later milestones (`networking/`, `services/ai-service/`, `desktop/`, `applications/`, `installer/`, `scheduler/`, `arch/armv6/`) **do not exist yet**: they will be created only when they contain real code.

## Security

Kernel 0.4.0 is an experimental prototype: everything runs in Ring 0, single-core, with interrupts enabled but without userspace, privilege separation or networking. The terminal runs only kernel built-in commands and starts no external program. GemFS enforces only owner (uid 0) permissions and has no journal or encryption: do not use it on exposed systems or with important data. Limits and plan: [docs/SECURITY.md](docs/SECURITY.md) (Italian). No API keys or secrets are present in the repository, the ISO or the logs.

## Documentation

- [Architecture](docs/ARCHITECTURE.md) — 0.4 design and planned architecture (Italian)
- [Build and QEMU](docs/BUILD.md) — toolchain, local build, running with a disk, artifact verification (Italian)
- [VirtualBox](docs/VIRTUALBOX.md) — VM setup (status: not verified; Italian)
- [Raspberry Pi 1 / ARMv6](docs/RASPBERRY_PI_1.md) — hardware/firmware analysis and plan (not implemented; Italian)
- [AI assistant](docs/AI.md) — Ollama/Gemini design and secret handling (not implemented in 0.4; Italian)
- [Security](docs/SECURITY.md), [Roadmap](docs/ROADMAP.md), [Compatibility matrix](docs/COMPATIBILITY.md), [Test report](docs/TESTING.md), [Troubleshooting](docs/TROUBLESHOOTING.md), [Changelog](CHANGELOG.md) (Italian)

## Credits

- [Limine](https://github.com/Limine-Bootloader/Limine) 12.12.0 (BSD-2-Clause), bootloader and protocol.
- `font8x8_basic` by Daniel Hepper, Public Domain, based on Marcel Sondaar's IBM VGA public-domain fonts; table included in `drivers/framebuffer/src/font.rs`.

No license has been chosen for the GEMINI-OS project yet.
