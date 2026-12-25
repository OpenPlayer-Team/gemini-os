# GEMINI-OS

**GEMINI-OS** è un sistema operativo originale scritto principalmente in Rust: kernel bare-metal `no_std`, ambiente grafico moderno, terminale, servizi e assistente AI con Ollama e Google Gemini. Non è una distribuzione Linux rinominata: il kernel non usa Linux, GRUB o librerie del sistema operativo.

> **Stato: 0.1.0, sperimentale.** Questa versione implementa e verifica solo il primo milestone: il boot bare-metal x86_64 con Limine. Desktop, terminale, filesystem, rete, AI e ARMv6 non sono ancora presenti.

![Schermata di boot di GEMINI-OS 0.1.0 in QEMU](docs/images/boot-0.1.0.png)

*Schermata reale del kernel 0.1.0, catturata da QEMU con `screendump` (BIOS + Limine 12.12.0, 1280x800x32). Il report mostra i dati reali forniti dal bootloader e letti dal kernel.*

## Cosa funziona oggi (verificato in QEMU)

| Componente | Stato 0.1.0 | Prova |
|---|---|---|
| Boot x86_64 da ISO con Limine 12.12.0 (BIOS/SeaBIOS) | Funzionante | `tests/boot_qemu.sh` |
| Boot x86_64 da ISO con Limine 12.12.0 (UEFI/OVMF) | Funzionante | `tests/boot_qemu.sh uefi` |
| Protocollo Limine base revision 6, richieste, validazione | Funzionante | log seriale |
| Seriale COM1 16550, 115200 8N1, self-test loopback | Funzionante | log seriale |
| Framebuffer 32 bpp RGB, primitive di disegno, font 8x8 | Funzionante | screenshot + test host |
| Lettura di memory map, HHDM, cmdline, firmware | Funzionante (riepilogo) | log seriale |
| Panic handler (seriale + schermo) | Presente; non esercitato nel boot normale | codice |
| Test host dei moduli (memoria, seriale, framebuffer) | 16 test superati | `cargo test` |

## Cosa NON è presente in 0.1.0

- GDT/IDT proprie, interrupt, timer, scheduler, driver tastiera (milestone 0.2/0.3)
- Allocatore di memoria, paginazione propria, filesystem, storage (0.2/0.4)
- Networking e servizi (0.5)
- Assistente AI Ollama/Gemini: solo progettazione in [docs/AI.md](docs/AI.md) (0.6)
- Desktop grafico, finestre, taskbar, terminale, file manager, impostazioni (0.7)
- Porting ARMv6 / Raspberry Pi 1: solo note in [docs/RASPBERRY_PI_1.md](docs/RASPBERRY_PI_1.md) (0.8); **nessuna immagine ARM è stata prodotta**
- Installer e immagini disco (0.9)
- VirtualBox: la ISO è predisposta per BIOS e UEFI, ma **non è stata verificata** in questo ambiente
- Hardware reale: non verificato

## Avvio rapido

Requisiti: Linux x86_64 con Rust (rustup), `xorriso`, `qemu-system-x86_64`, `make`, `cc`, `curl`. La toolchain è bloccata da `rust-toolchain.toml` (Rust 1.101.0 + target `x86_64-unknown-none`).

```bash
./scripts/build-iso.sh          # compila il kernel e crea l'ISO ibrida in build/
./scripts/run-qemu.sh           # avvio interattivo (finestra + seriale)
./tests/boot_qemu.sh            # test automatico BIOS con timeout e log seriale
./tests/boot_qemu.sh uefi       # test automatico UEFI (richiede OVMF)
```

Dettagli, prerequisiti e troubleshooting: [docs/BUILD.md](docs/BUILD.md), [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

## Artefatto 0.1.0

L'ultima build verificata in questo ambiente (dettagli in [docs/TESTING.md](docs/TESTING.md)):

| Campo | Valore |
|---|---|
| File | `build/gemini-os-0.1.0-x86_64.iso` |
| Formato | ISO ibrida ISO 9660/Rock Ridge/Joliet + El Torito BIOS/UEFI + HFS+ |
| Bootloader | Limine 12.12.0 (protocollo base revision 6) |
| Dimensione | 4.890.624 byte |
| SHA256 | `45aa727b1850a9ad80fa815d92aabfbcb828fb711cb1e7e4342c696864d75a98` |
| Kernel ELF | 100.816 byte, SHA256 `1ef5c7673e4bd4ebc08857ca6a4eaedc4aa5588593a47729a6dc9bdb7eb661c2` |

Ogni esecuzione di `scripts/build-iso.sh` rigenera ISO, file `.sha256` e manifest (`build/gemini-os-0.1.0-x86_64.manifest.txt`) con versione, dimensione, SHA256 e data UTC. La ISO non è ancora riproducibile bit per bit (contiene timestamp). La ISO **non è firmata** e non è stata provata su VirtualBox o su hardware reale.

## Struttura del repository

```text
kernel/                     kernel Rust no_std (entry, richieste Limine, boot report, panic handler)
arch/x86_64/linker.ld       linker script x86_64 (higher half, sezione .limine_requests)
drivers/serial-16550/       crate no_std: driver UART 16550 su COM1
drivers/framebuffer/        crate no_std: framebuffer 32 bpp RGB, primitive, font 8x8
crates/gemini-memory/       crate no_std: tipi memory map e riepilogo, testabile su host
boot/limine.conf            configurazione di boot Limine
scripts/build-iso.sh        download Limine verificato, build kernel, ISO, checksum, manifest
scripts/run-qemu.sh         avvio interattivo in QEMU
tests/boot_qemu.sh          test automatico di boot QEMU (BIOS e UEFI)
docs/                       architettura, build, sicurezza, roadmap, test, AI, Pi 1, VirtualBox
.github/workflows/ci.yml    CI: fmt, clippy, test host, build ISO, test boot BIOS/UEFI, artefatti
CHANGELOG.md                cronologia delle versioni
```

Le directory previste per i milestone successivi (`interrupts/`, `scheduler/`, `filesystem/`, `networking/`, `services/ai-service/`, `desktop/`, `applications/`, `installer/`, `arch/armv6/`) **non esistono ancora**: verranno create solo quando conterranno codice reale.

## Sicurezza

Il kernel 0.1.0 è un prototipo sperimentale senza separazione dei privilegi, senza userspace, senza IDT e senza rete. Non usarlo su sistemi esposti o con dati importanti. Limiti e piano: [docs/SECURITY.md](docs/SECURITY.md). Non sono presenti API key o segreti nel repository, nella ISO o nei log.

## Documentazione

- [Architettura](docs/ARCHITECTURE.md) — design 0.1 e architettura prevista per i milestone successivi
- [Build e QEMU](docs/BUILD.md) — toolchain, build locale, esecuzione, verifica artefatti
- [VirtualBox](docs/VIRTUALBOX.md) — configurazione della VM (stato: non verificata)
- [Raspberry Pi 1 / ARMv6](docs/RASPBERRY_PI_1.md) — analisi hardware/firmware e progetto (non implementato)
- [Assistente AI](docs/AI.md) — progettazione Ollama/Gemini e gestione segreti (non implementato in 0.1)
- [Sicurezza](docs/SECURITY.md) — limiti attuali e piano
- [Roadmap](docs/ROADMAP.md) — milestone 0.1 → 1.0
- [Matrice di compatibilità](docs/COMPATIBILITY.md) — cosa è verificato e cosa no
- [Test e risultati](docs/TESTING.md) — report della build verificata
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Changelog](CHANGELOG.md)
- [README (English)](README.en.md)

## Ringraziamenti

- [Limine](https://github.com/limine-bootloader/limine) 12.12.0 (BSD-2-Clause), bootloader e protocollo.
- `font8x8_basic` di Daniel Hepper, Public Domain, derivato dai font VGA IBM di Marcel Sondaar; tabella inclusa in `drivers/framebuffer/src/font.rs`.

Nessuna licenza è stata ancora scelta per il progetto GEMINI-OS.
