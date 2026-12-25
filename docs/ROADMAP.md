# GEMINI-OS roadmap

## 0.1 — Bare-metal x86_64 foundation
- [x] Rust `no_std` / `no_main` kernel entry point
- [x] x86_64 linker script and target configuration
- [x] Early COM1 serial output and panic marker
- [x] Limine boot menu configuration
- [x] GitHub Actions formatting, check, build and ELF inspection
- [ ] Build a bootable ISO with pinned Limine binaries
- [ ] Boot the ISO in QEMU and capture serial output
- [ ] Verify the same ISO in VirtualBox

## 0.2 — CPU and memory foundations
- [ ] Limine protocol request validation
- [ ] Memory map parsing and physical page allocator
- [ ] Framebuffer request and basic text/graphics output
- [ ] GDT, IDT and exception diagnostics

## 0.3 — Interactive terminal
- [ ] Keyboard input
- [ ] Terminal line discipline and command parser
- [ ] Built-in diagnostic commands

## Later milestones
- [ ] Filesystem and storage
- [ ] Networking and userspace service boundary
- [ ] Ollama and Gemini remote AI service
- [ ] Desktop shell and applications
- [ ] ARMv6 Raspberry Pi 1 port with a separate boot path
- [ ] Installer and release images

A checked box means the implementation exists in the repository. Boot and hardware
validation are tracked separately and are not implied by a successful build.
