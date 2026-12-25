# GEMINI-OS

GEMINI-OS is an experimental operating system project written primarily in Rust.
The long-term goal is a modular bare-metal kernel, a lightweight desktop and
terminal environment, and an AI assistant that can connect to remote Ollama or
Google Gemini services.

> **Current status: milestone 0.1 — early x86_64 kernel foundation.**
> This is not yet a complete operating system. A successful compilation does not
> prove that the kernel boots; QEMU and VirtualBox boot validation are tracked
> separately in the roadmap and CI.

## Current implementation

- Rust `no_std` / `no_main` x86_64 kernel entry point.
- Dedicated linker script and `x86_64-unknown-none` target configuration.
- Early COM1 serial diagnostics and a panic marker.
- Initial Limine boot menu configuration.
- GitHub Actions formatting, compile checks, release build and ELF inspection.

## Requirements

- Rust stable toolchain and rustfmt.
- The Rust target `x86_64-unknown-none`.
- `rust-lld` supplied by the Rust toolchain.
- `file` and `readelf` for inspecting the resulting ELF (CI only).

## Build

On Linux, macOS or Windows with a compatible Rust environment:

```sh
rustup target add x86_64-unknown-none
cargo fmt --all -- --check
cargo check --target x86_64-unknown-none
cargo build --release --target x86_64-unknown-none
```

Or run:

```sh
./scripts/build-kernel.sh
```

The kernel ELF is written to:

```
target/x86_64-unknown-none/release/gemini-os-kernel
```

## Boot status

The repository includes an initial Limine configuration at
`boot/limine/limine.conf`. The pinned Limine binary distribution, ISO assembly,
and automated QEMU boot test are not yet part of this milestone. Do not treat
the ELF artifact as a bootable ISO.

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

## Development

See [docs/ROADMAP.md](docs/ROADMAP.md) for milestones and validation status.
Changes must distinguish source implementation, successful compilation, emulator
boot, and real-hardware validation.
