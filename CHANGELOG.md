# Changelog

Tutte le modifiche rilevanti di GEMINI-OS sono registrate in questo file. Il formato segue [Keep a Changelog](https://keepachangelog.com/it/1.1.0/).

## [Unreleased]

### Planned
- 0.2: memory allocator, GDT/IDT, timer, keyboard input, framebuffer console
- 0.3: terminale e input
- 0.4: filesystem e storage
- 0.5: networking e servizi
- 0.6: servizio AI userspace per Ollama e Google Gemini
- 0.7: desktop grafico
- 0.8: port ARMv6 Raspberry Pi 1
- 0.9: installer e immagini distribuite
- 1.0: release stabile solo dopo tutti i test previsti

## [0.1.0] - 2026-12-25

Primo milestone: kernel bare-metal x86_64 realmente avviabile in QEMU (BIOS e UEFI) tramite Limine.

### Added
- Workspace Cargo con lockfile: `gemini-kernel`, `gemini-serial`, `gemini-framebuffer`, `gemini-memory`.
- Kernel x86_64 `no_std` caricato da Limine 12.12.0 con protocollo base revision 6; richieste Limine scritte a mano (base revision, bootloader info, cmdline, firmware type, stack size, HHDM, framebuffer, memory map) tra i marker di inizio/fine richiesti dal protocollo.
- Linker script `arch/x86_64/linker.ld` in higher half (`0xffffffff80000000`), segmenti separati per richieste, testo, rodata e dati; build statica non-PIE (`code-model=kernel`, `relocation-model=static`).
- Driver UART 16550 su COM1 (`drivers/serial-16550`): init 8N1, FIFO, loopback self-test, scrittura polled con conversione CRLF, test host sul divisore di baud e sulla conversione newline.
- Driver framebuffer 32 bpp RGB (`drivers/framebuffer`): validazione geometria/formato, scrittura pixel volatile, rettangoli con clipping, testo ASCII con font 8x8 pubblico dominio, test host su packing, clipping, glifi.
- Crate `gemini-memory` con tipi della memory map Limine, accumulatore senza allocazioni e riepilogo della RAM utilizzabile; 6 test host.
- Boot report reale: ogni riga viene scritta su seriale e mostrata su framebuffer; schermata di boot scura con accenti lime/viola, logo, pillola versione, stato del boot e nota sul perimetro della 0.1.
- Panic handler con marker seriale `GEMINI-OS:PANIC`, schermata di panico e halt; nessun percorso di panico nel boot normale.
- Bootloader Limine 12.12.0 scaricato con versione e SHA256 bloccati; tool host compilato in build; ISO ibrida BIOS/UEFI creata con `xorriso` e `limine bios-install`.
- Script `scripts/build-iso.sh` (kernel + ISO + `.sha256` + manifest con versione, dimensione, SHA256, data UTC), `scripts/run-qemu.sh`, test automatico `tests/boot_qemu.sh` (BIOS e UEFI, timeout, controlli sul log seriale).
- CI GitHub Actions (`.github/workflows/ci.yml`): fmt, clippy host e kernel, test host, build ISO, test QEMU BIOS e UEFI, pubblicazione artefatti solo a build riuscita.
- Documentazione: README italiano e inglese, architettura, build, VirtualBox (non verificato), Raspberry Pi 1 (progetto), AI (progetto), sicurezza, roadmap, matrice di compatibilità, report di test, troubleshooting.

### Verified
- Boot QEMU BIOS e QEMU UEFI con log seriale, framebuffer 1280x800x32, memory map e marker `GEMINI-OS:BOOT_OK`.
- `cargo fmt --check`, `cargo clippy -D warnings`, 16 test host superati (dettagli in `docs/TESTING.md`).

### Not included
- VirtualBox non verificato; hardware reale non verificato; nessun supporto o immagine ARMv6/Raspberry Pi 1; nessun desktop, terminale utente, filesystem, rete o servizio AI.
