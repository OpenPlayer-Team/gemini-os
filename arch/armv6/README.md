# GEMINI-OS ARMv6 target — Raspberry Pi 1

Status: scaffolding only. No ARM binary is produced yet.

## Target hardware

- SoC: Broadcom BCM2835
- CPU: ARM1176JZF-S (ARMv6, VFPv2)
- RAM: 256 MiB (Model B) / 512 MiB (Model B+)
- Boot: GPU firmware (start.elf) loads `kernel.img` from the FAT boot partition
- Console: PL011 UART (GPIO 14/15) and/or HDMI framebuffer

## Constraints

- Do not reuse x86_64 binaries.
- Do not introduce ARMv7 or AArch64 dependencies.
- AI features use remote services (Ollama/Gemini) on this platform unless local
  capability is verified.
- Memory is limited; rendering must be optimized (quarter-resolution blur cache
  equivalent or simpler).

## Build (planned)

A separate Rust target (`arm-unknown-linux-gnueabihf` or a custom bare-metal
target) and a dedicated linker script will be added when the port starts.
The build system must keep x86_64 and ARMv6 artifacts in separate output
directories and never mix them.

## Not implemented

- Kernel port
- Drivers (UART, framebuffer, SDHCI, USB)
- Image generation (microSD)
- Bootloader/firmware packaging
