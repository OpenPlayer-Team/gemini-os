# GEMINI-OS roadmap

## 0.1 — Bare-metal x86_64 foundation
- [x] Rust \`no_std\` / \`no_main\` kernel entry point
- [x] x86_64 linker script and target configuration
- [x] Early COM1 serial output and panic marker
- [x] GitHub Actions formatting, check, build and ELF inspection
- [x] Kernel compilation and ELF artifact upload verified by CI

## 0.2 — Bootable x86_64 image
- [x] Limine boot protocol request delimiters and base revision 3 tag
- [x] Higher-half ELF load segments
- [x] Pin Limine binary distribution and verify its SHA-256 digest
- [x] Hybrid BIOS/UEFI ISO build script
- [x] ISO build verified by GitHub Actions
- [x] BIOS boot verified in QEMU with serial output
- [ ] UEFI boot verified in QEMU
- [ ] Boot verified in VirtualBox (BIOS and UEFI)

## 0.3 — CPU, memory and graphics
- [x] Limine memory map request and response parsing
- [x] HHDM request and offset reporting
- [x] Framebuffer request and response validation
- [ ] Physical page-frame allocator
- [ ] HHDM virtual-to-physical helpers
- [ ] Framebuffer drawing primitives and graphics console
- [ ] GDT, IDT and exception diagnostics

## 0.4 — Interactive terminal
- [ ] Keyboard input
- [ ] Terminal line discipline and command parser
- [ ] Built-in diagnostic commands

## Later milestones
- [ ] Filesystem and storage
- [ ] Userspace boundary and process model
- [ ] Networking stack and remote AI service
- [ ] Ollama and Gemini provider selection
- [ ] API-key storage outside the kernel
- [ ] Desktop shell and applications
- [ ] ARMv6 Raspberry Pi 1 port with a separate boot path
- [ ] Installer and release images

A checked box means the implementation exists in the repository. Build, emulator
boot, virtual-machine compatibility and real-hardware validation are tracked
separately and are not implied by source code alone.
