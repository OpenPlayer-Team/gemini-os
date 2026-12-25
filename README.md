# GEMINI-OS

**GEMINI-OS** è un sistema operativo originale scritto principalmente in Rust: kernel bare-metal `no_std`, ambiente grafico moderno, terminale, servizi e assistente AI con Ollama e Google Gemini. Non è una distribuzione Linux rinominata: il kernel non usa Linux, GRUB o librerie del sistema operativo.

> **Stato: 0.4.0, sperimentale.** Questa versione aggiunge storage e filesystem: driver ATA PIO reale, filesystem originale GemFS v1 con permessi e comandi del terminale per leggere e scrivere file su disco. Il terminale interattivo, la memoria gestita dal kernel, gli interrupt, il timer, la tastiera PS/2 attiva e la console nel framebuffer restano dalla 0.3. Desktop, rete, AI e ARMv6 non sono ancora presenti.

![Terminale di GEMINI-OS 0.4.0 in QEMU](docs/images/terminal-0.4.0.png)

*Schermata reale del kernel 0.4.0, catturata da QEMU con `screendump` (BIOS + Limine 12.12.0, 1280x800x32, disco ATA da 1 MiB). Il terminale mostra l'output reale di `disk`, `ls /`, `ls docs` e `cat docs/note.txt`, con permessi e dimensioni letti da GemFS su disco.*

## Cosa funziona oggi (verificato in QEMU)

| Componente | Stato 0.4.0 | Prova |
|---|---|---|
| Boot x86_64 da ISO con Limine 12.12.0 (BIOS/SeaBIOS e UEFI/OVMF) | Funzionante | `tests/boot_qemu.sh` e `uefi` |
| Protocollo Limine base revision 6, richieste, validazione | Funzionante | log seriale |
| Seriale COM1 16550, 115200 8N1, self-test loopback | Funzionante | log seriale |
| Framebuffer 32 bpp RGB, primitive, font 8x8, TextGrid 78x45 | Funzionante | screenshot + test host |
| Terminale con prompt `gemini> ` e riga modificabile: cursore, inserimento in mezzo, Backspace, Left/Right/Home/End, Delete | Funzionante | test QEMU (Left, Home, End, Backspace) + test host (anche Right e Delete) |
| Comandi built-in: `help`, `mem`, `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear` | Funzionante | output nel log seriale e screenshot |
| Cronologia in memoria (16 voci, Up/Down, bozza ripristinata) | Funzionante | test QEMU (Up/Up/Down/Down + `history`) |
| Driver ATA PIO (primary master, LBA28, 512 byte per settore, polling, flush) | Funzionante in QEMU (disco IDE `QEMU HARDDISK`, 2048 settori) | log seriale + 6 test host |
| Filesystem GemFS v1 (superblocco, 64 inode, bitmap, directory, file fino a 4096 byte, permessi proprietario) | Funzionante | test QEMU a due avvii + 17 test host |
| Comandi filesystem: `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH` | Funzionante | output nel log seriale e screenshot |
| Persistenza su disco dopo il riavvio (file, directory, permessi, contatori) | Funzionante | boot B in un nuovo processo QEMU sullo stesso disco |
| GDT/TSS proprie (`CS=0x8`, `TR=0x18`) e IDT con 256 vettori | Funzionante | log seriale + self-test `int3` |
| Eccezioni, PIC 8259 rimappata (vettori 32..47), pass-through LINT0 ExtINT | Funzionante | log seriale (QEMU BIOS e UEFI) |
| Timer PIT 100 Hz su IRQ0, contatore tick reale | Funzionante | self-test 10 tick; comandi `ticks` e `uptime` |
| Tastiera PS/2 su IRQ1 (scancode set 1, lettere, simboli, Backspace, Invio, frecce, Home, End, Delete) | Funzionante | input reale via monitor QEMU |
| Console con scrolling oltre 45 righe | Funzionante | 30 righe vuote e comando `ticks` dopo lo scroll |
| PMM a bitmap (fino a 4 GiB) e paging proprio di 64 pagine heap (256 KiB) | Funzionante | log seriale + comando `mem` |
| Heap free-list con `#[global_allocator]` e self-test `Vec`/`Box` (somma 5050) | Funzionante | log seriale + comando `mem` |
| Panic handler (seriale + schermata di panico) | Presente; non provocato nel boot normale | codice |
| Test host dei moduli | 92 test superati | `cargo test` |

## Cosa NON è presente in 0.4.0

- Esecuzione di programmi esterni, quoting, pipe, redirezione, variabili; cronologia non persistente
- Scheduler, multitasking, userspace, Ring 3, syscall (nessun milestone li ha ancora introdotti)
- APIC timer, IOAPIC, SMP; NMI e double fault hanno stack IST configurati ma non sono esercitati
- Layout tastiera diverso da US e tastiere USB HID
- Utenti diversi da root e permessi completi: GemFS applica solo i bit del proprietario (uid 0); niente ACL, link simbolici, journal, cache, fsck o mount multipli
- Dischi oltre il primary master, LBA48, DMA, IRQ14 e ATAPI/CD-ROM
- Networking e servizi (0.5)
- Assistente AI Ollama/Gemini: solo progettazione in [docs/AI.md](docs/AI.md) (0.6)
- Desktop grafico, finestre, taskbar, file manager, impostazioni (0.7)
- Porting ARMv6 / Raspberry Pi 1: solo note in [docs/RASPBERRY_PI_1.md](docs/RASPBERRY_PI_1.md) (0.8); **nessuna immagine ARM è stata prodotta**
- Installer e immagini disco distribuite (0.9): lo script `make-disk.sh` crea solo un'immagine raw vuota da 1 MiB per QEMU
- VirtualBox: la ISO è predisposta per BIOS e UEFI, ma **non è stata verificata** in questo ambiente
- Hardware reale: non verificato

## Avvio rapido

Requisiti: Linux x86_64 con Rust (rustup), `xorriso`, `qemu-system-x86_64`, `make`, `cc`, `curl`. La toolchain è bloccata da `rust-toolchain.toml` (Rust 1.101.0 + target `x86_64-unknown-none`).

```bash
./scripts/build-iso.sh          # compila il kernel e crea l'ISO ibrida in build/
./scripts/make-disk.sh          # crea l'immagine raw vuota da 1 MiB (opzionale: run-qemu la crea se manca)
./scripts/run-qemu.sh           # avvio interattivo (terminale + seriale + disco ATA)
./tests/boot_qemu.sh            # test automatico BIOS: 92 controlli, due avvii con lo stesso disco
./tests/boot_qemu.sh uefi       # test automatico UEFI (richiede OVMF)
```

Al primo avvio il disco è vuoto: eseguire `format` nel terminale, poi per esempio `mkdir docs`, `write docs/note.txt ciao`, `ls docs`, `cat docs/note.txt`, `chmod 400 docs/note.txt`. I file restano nel disco `build/gemini-disk-0.4.0.img` tra un avvio e l'altro; `scripts/make-disk.sh --force` lo azzera.

Dettagli, prerequisiti e troubleshooting: [docs/BUILD.md](docs/BUILD.md), [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

## Artefatto 0.4.0

L'ultima build verificata in questo ambiente (dettagli in [docs/TESTING.md](docs/TESTING.md)):

| Campo | Valore |
|---|---|
| File | `build/gemini-os-0.4.0-x86_64.iso` |
| Formato | ISO ibrida ISO 9660/Rock Ridge/Joliet + El Torito BIOS/UEFI + HFS+ |
| Bootloader | Limine 12.12.0 (protocollo base revision 6) |
| Dimensione | 4.970.496 byte |
| SHA256 | `175db8d4d8448dfe67a0857dff99033c1dec338545f3ba932ba906b0b1898f62` |
| Kernel ELF | 180.920 byte, entry `0xffffffff8000442e`, SHA256 `033e6e6e6541780f4ce66745341c296aa64fe5109f0355fa545053da52726419` |
| Disco vuoto (`scripts/make-disk.sh`) | `build/gemini-disk-0.4.0.img`, 1.048.576 byte, SHA256 `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58` |

Ogni esecuzione di `scripts/build-iso.sh` rigenera ISO, file `.sha256` e manifest (`build/gemini-os-0.4.0-x86_64.manifest.txt`) con versione, dimensione, SHA256 e data UTC. La ISO non è ancora riproducibile bit per bit (contiene timestamp). La ISO **non è firmata** e non è stata provata su VirtualBox o su hardware reale.

## Struttura del repository

```text
kernel/                     kernel Rust no_std (entry, boot log, paging, heap, timer, input, disco, fs, terminale, console, panic handler)
kernel/src/arch/x86_64/     port I/O, GDT/TSS, IDT, PIC 8259, pass-through Local APIC
kernel/src/disk.rs          stato del disco ATA e KernelDisk come BlockDevice
kernel/src/fs.rs            istanza globale GemFS e accesso del terminale
arch/x86_64/linker.ld       linker script x86_64 (higher half, sezione .limine_requests)
arch/x86_64/isr.S           stub interrupt in sintassi Intel (48 vettori + stub riservato)
drivers/serial-16550/       gemini-serial: driver UART 16550 su COM1 (no_std, testabile su host)
drivers/framebuffer/        gemini-framebuffer: framebuffer 32 bpp, font 8x8, TextGrid (no_std, testabile su host)
drivers/keyboard-ps2/       gemini-keyboard: controller i8042 e decoder scancode set 1 (no_std, testabile su host)
drivers/pit-8253/           gemini-pit: calcolo divisore PIT 8253/8254 (no_std, testabile su host)
drivers/ata-pio/            gemini-ata: driver ATA PIO LBA28 per primary master (no_std, testabile su host)
crates/gemini-memory/       memory map Limine, PMM a bitmap, indici page table (no_std, testabile su host)
crates/gemini-alloc/        allocatore free-list per il kernel (no_std, testabile su host)
crates/gemini-shell/        line editor, cronologia comandi, parser (no_std, testabile su host)
crates/gemini-fs/           GemFS v1: superblocco, inode, bitmap, directory, permessi (no_std, testabile su host)
boot/limine.conf            configurazione di boot Limine
scripts/build-iso.sh        download Limine verificato, build kernel, ISO, checksum, manifest
scripts/make-disk.sh        immagine disco raw vuota da 1 MiB, checksum, manifest
scripts/run-qemu.sh         avvio interattivo in QEMU con disco ATA
tests/boot_qemu.sh          test automatico QEMU (BIOS/UEFI, due avvii, tastiera, terminale, filesystem, persistenza)
docs/                       architettura, build, sicurezza, roadmap, test, AI, Pi 1, VirtualBox
.github/workflows/ci.yml    CI: fmt, clippy, test host, build ISO, test boot BIOS/UEFI, artefatti
CHANGELOG.md                cronologia delle versioni
```

Le directory previste per i milestone successivi (`networking/`, `services/ai-service/`, `desktop/`, `applications/`, `installer/`, `scheduler/`, `arch/armv6/`) **non esistono ancora**: verranno create solo quando conterranno codice reale.

## Sicurezza

Il kernel 0.4.0 è un prototipo sperimentale: gira tutto in Ring 0, single-core, con interrupt attivi ma senza userspace, senza separazione dei privilegi e senza rete. Il terminale esegue solo comandi built-in del kernel e non avvia programmi esterni. GemFS applica solo i permessi del proprietario (uid 0) e non ha journal né cifratura: non usarlo su sistemi esposti o con dati importanti. Limiti e piano: [docs/SECURITY.md](docs/SECURITY.md). Non sono presenti API key o segreti nel repository, nella ISO o nei log.

## Documentazione

- [Architettura](docs/ARCHITECTURE.md) — design 0.4 e architettura prevista per i milestone successivi
- [Build e QEMU](docs/BUILD.md) — toolchain, build locale, esecuzione con disco, verifica artefatti
- [VirtualBox](docs/VIRTUALBOX.md) — configurazione della VM (stato: non verificata)
- [Raspberry Pi 1 / ARMv6](docs/RASPBERRY_PI_1.md) — analisi hardware/firmware e progetto (non implementato)
- [Assistente AI](docs/AI.md) — progettazione Ollama/Gemini e gestione segreti (non implementato in 0.4)
- [Sicurezza](docs/SECURITY.md) — limiti attuali e piano
- [Roadmap](docs/ROADMAP.md) — milestone 0.1 → 1.0
- [Matrice di compatibilità](docs/COMPATIBILITY.md) — cosa è verificato e cosa no
- [Test e risultati](docs/TESTING.md) — report della build verificata
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Changelog](CHANGELOG.md)
- [README (English)](README.en.md)

## Ringraziamenti

- [Limine](https://github.com/Limine-Bootloader/Limine) 12.12.0 (BSD-2-Clause), bootloader e protocollo.
- `font8x8_basic` di Daniel Hepper, Public Domain, derivato dai font VGA IBM di Marcel Sondaar; tabella inclusa in `drivers/framebuffer/src/font.rs`.

Nessuna licenza è stata ancora scelta per il progetto GEMINI-OS.
