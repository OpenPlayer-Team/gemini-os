# GEMINI-OS

GEMINI-OS is an experimental operating system project written primarily in Rust.
The long-term goal is a modular bare-metal kernel, a lightweight desktop and
terminal environment, and an AI assistant that can connect to remote Ollama or
Google Gemini services.

> **Current status: milestone 0.2 — x86_64 boot protocol and ISO pipeline.**
> The project is still an early kernel, not yet a complete operating system.
> CI now builds a hybrid BIOS/UEFI ISO and attempts a QEMU serial boot test.

## Current implementation

- Rust `no_std` / `no_main` x86_64 kernel entry point.
- Dedicated higher-half linker script with explicit ELF load segments.
- Early COM1 serial diagnostics and a panic marker.
- Limine boot protocol request delimiters and base revision 3 validation.
- Pinned Limine v12.12.0 binary distribution, verified by SHA-256 during ISO build.
- Hybrid BIOS/UEFI x86_64 ISO assembly.
- GitHub Actions formatting, compile checks, ELF inspection, ISO build and QEMU boot test.

## Build the kernel

Requirements: Rust stable, rustfmt, the `x86_64-unknown-none` target and rust-lld.

```sh
rustup target add x86_64-unknown-none
cargo fmt --all -- --check
cargo check --target x86_64-unknown-none
cargo build --release --target x86_64-unknown-none
```

## Build the bootable ISO

On Ubuntu/Debian install the system tools:

```sh
sudo apt-get install make xorriso mtools
```

Then run:

```sh
./scripts/build-iso.sh
```

The script downloads the pinned Limine v12.12.0 binary release, verifies its
SHA-256 digest, assembles the hybrid BIOS/UEFI image and writes:

```
build/gemini-os-x86_64.iso
```

## Validation

GitHub Actions runs QEMU in headless mode and checks for the kernel's serial
entry marker. A successful CI run is evidence of a QEMU BIOS boot only; UEFI
and VirtualBox must be validated separately. Real hardware is not yet validated.

## Architecture principles

- Keep the kernel `no_std` and independent of hosted operating-system services.
- Keep HTTP clients, provider SDKs and AI credentials out of the kernel.
- Run AI integrations in a separate userspace service when that environment exists.
- Never commit API keys, tokens or personal credentials.
- Treat ARMv6 Raspberry Pi 1 as a distinct architecture/boot target; never reuse
  x86_64 binaries for ARM images.

## AI provider plan

The future AI service will support configurable remote Ollama endpoints and the
official Google Gemini API. Provider selection will include Ollama, Gemini and
automatic mode. API keys will be stored and handled outside the kernel and
excluded from source control, build artifacts and logs.

See [docs/ROADMAP.md](docs/ROADMAP.md) for implementation and validation status.
