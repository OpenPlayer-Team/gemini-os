# Installation

GEMINI-OS can run directly from the ISO (live) or be installed to an ATA disk.

## Live modes

The ISO offers these Limine entries:

- GEMINI-OS Live Desktop (default)
- GEMINI-OS Live Terminal
- GEMINI-OS Installer
- GEMINI-OS Recovery

Live mode keeps the system in RAM/ISO; nothing is written to disk unless you run
`format` or other write commands.

## Installing to a virtual disk (development)

Development testing uses QEMU with a raw disk image:

1. Build the ISO: `./scripts/build-iso.sh`
2. Create a blank disk: `./scripts/make-disk.sh`
3. Boot: `./scripts/run-qemu.sh`
4. In the terminal, run `format` to create GemFS.
5. Run `install` for the installer summary.

The installer reports available disks and the required steps. Destructive
operations require explicit confirmation (`format force`).

## Installing to real hardware

Not verified. See docs/COMPATIBILITY.md and docs/VIRTUALBOX.md.

## Bootloader installation

The ISO carries Limine. Installing the bootloader to a target disk is not yet
automated from within the guest. Use host-side tooling or follow the Limine
documentation. See docs/RECOVERY.md for repair.