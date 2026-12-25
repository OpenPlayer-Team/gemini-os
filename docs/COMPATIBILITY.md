# Matrice di compatibilità

Regola: una voce è "verificata" solo se esiste una prova eseguita e registrata in [TESTING.md](TESTING.md). "Non verificato" non significa compatibile. "Non implementato" significa che il codice non esiste.

## Piattaforme di avvio

| Piattaforma / firmware | Formato | Stato 0.1.0 | Prova |
|---|---|---|---|
| QEMU x86_64, BIOS legacy (SeaBIOS), `-machine pc` | ISO ibrida (`-cdrom`) | **Verificato** | `tests/boot_qemu.sh` (17/17 controlli) |
| QEMU x86_64, UEFI (OVMF/EDK2), `-machine q35` | ISO ibrida (El Torito EFI + `EFI/BOOT/BOOTX64.EFI`) | **Verificato** | `tests/boot_qemu.sh uefi` (17/17 controlli) |
| VirtualBox x86_64 (BIOS legacy) | ISO ibrida | **Non verificato** — VirtualBox non disponibile nell'ambiente di build | — |
| VirtualBox x86_64 (UEFI) | ISO ibrida | **Non verificato** | — |
| PC x86_64 fisico (BIOS o UEFI) | ISO | **Non verificato** | — |
| Raspberry Pi 1 Model B/B+ (BCM2835, ARM1176JZF-S, ARMv6ZK) | Immagine microSD `.img` | **Non implementato / non supportato** — nessun kernel ARMv6, nessuna immagine prodotta | — |
| QEMU ARM (target ARMv6) | — | **Non applicabile** in 0.1.0 | — |

## Funzionalità del kernel 0.1.0

| Funzionalità | Stato | Note |
|---|---|---|
| Boot Limine protocollo base revision 6 | Verificato in QEMU | Richieste scritte a mano, marker start/end, ELF `ET_EXEC` higher half non-PIE |
| Framebuffer 32 bpp RGB (1280x800 in QEMU) | Verificato | Solo 32 bpp, modello RGB, canali 8 bit; altri formati generano un warning e boot serial-only |
| Output seriale COM1 16550 | Verificato in QEMU | Polled, 115200 8N1, loopback self-test superato in QEMU |
| Lettura memory map e HHDM | Verificato | Solo riepilogo; nessun allocatore |
| Boot report su framebuffer | Verificato | Screenshot reale in `docs/images/boot-0.1.0.png` |
| Panic handler | Implementato, non esercitato nel boot normale | Marker `GEMINI-OS:PANIC`, schermata di panico, halt |
| GDT/IDT, interrupt, timer | Non implementato | Milestone 0.2; interrupt mascherati |
| Allocatore di memoria / paging proprio | Non implementato | Milestone 0.2 |
| Tastiera / input | Non implementato | Milestone 0.2/0.3 |
| Terminale interattivo | Non implementato | Esiste solo il boot report; nessun terminale utente |
| Filesystem / storage | Non implementato | Milestone 0.4 |
| Networking / firewall | Non implementato | Milestone 0.5 |
| Assistente AI (Ollama/Gemini) | Non implementato | Milestone 0.6; solo progetto in `docs/AI.md` |
| Desktop grafico (finestre, taskbar, app) | Non implementato | Milestone 0.7 |
| VirtualBox | Non verificato | Vedere `docs/VIRTUALBOX.md` |
| Raspberry Pi 1 / ARMv6 | Non implementato | Milestone 0.8; nessuna immagine ARM |

## Dettaglio ISO 0.1.0

- Filesystem: ISO 9660 + Rock Ridge + Joliet, HFS+ (ibrida), protective MBR/GPT.
- Avvio BIOS: El Torito no-emulation `boot/limine/limine-bios-cd.bin`, stage BIOS installato con `limine bios-install`.
- Avvio UEFI: `boot/limine/limine-uefi-cd.bin` e `EFI/BOOT/BOOTX64.EFI` (più `BOOTIA32.EFI` per completezza).
- Configurazione: `/boot/limine/limine.conf` (timeout 0, una voce: `GEMINI-OS 0.1.0 (x86_64, console)`, risoluzione 1280x800x32).
- Kernel: `boot/gemini-kernel`, ELF64 x86-64 `ET_EXEC`, entry `0xffffffff80001e82`, 100.816 byte nella build verificata.
- Limine: 12.12.0, SHA256 archivio `112c67884dcd7c9d3c2305fa039776915ac1bd7d3eb971cb3e744ebb9218ad30`.
