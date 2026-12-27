# GEMINI-OS

**GEMINI-OS** è un sistema operativo originale scritto principalmente in Rust: kernel bare-metal `no_std`, ambiente grafico moderno, terminale, servizi e assistente AI con Ollama e Google Gemini. Non è una distribuzione Linux rinominata: il kernel non usa Linux, GRUB o librerie del sistema operativo.

> **Stato: 0.5.0, sperimentale.** Questa versione aggiunge networking e servizi: driver Intel e1000 (82540EM) con DMA e polling, stack IPv4 con ARP, ICMP, UDP, TCP, DHCP, DNS e firewall a regole, servizio HTTP/1.0 sulla porta TCP 8080, client HTTP `fetch` e comandi di rete nel terminale. Storage, GemFS v1, terminale, memoria gestita dal kernel, interrupt, timer, tastiera PS/2 attiva e console nel framebuffer restano dalle versioni precedenti. Sul branch di sviluppo sono presenti la fase **0.6-A1** (processi Ring 3, scheduler e syscall, verificata in QEMU BIOS/UEFI) e il desktop grafico **0.7 «Liquid Glass»** (vedi [Desktop 0.7](#desktop-07--liquid-glass)); assistente AI reale e ARMv6 non sono ancora presenti. Dettagli in [docs/ROADMAP.md](docs/ROADMAP.md) e [docs/TESTING.md](docs/TESTING.md).

![Terminale di GEMINI-OS 0.5.0 in QEMU](docs/images/terminal-0.5.0.png)

*Schermata reale del kernel 0.5.0, catturata da QEMU con `screendump` (BIOS + Limine 12.12.0, 1280x800x32, NIC e1000 su rete utente QEMU). Il terminale mostra l'output reale di `disk`, `ls /`, `ls docs`, `cat docs/note.txt`, `net` (MAC, IP DHCP, contatori, servizio HTTP, firewall) e `ping 10.0.2.2 1` (risposta reale con TTL e tempo).*

## Cosa funziona oggi (verificato in QEMU)

| Componente | Stato 0.5.0 | Prova |
|---|---|---|
| Boot x86_64 da ISO con Limine 12.12.0 (BIOS/SeaBIOS e UEFI/OVMF) | Funzionante | `tests/boot_qemu.sh` e `uefi` |
| Driver Intel e1000 82540EM (PCI, MMIO 128 KiB, ring RX 32 / TX 16, DMA, polling, interrupt mascherati) | Funzionante in QEMU (`-device e1000,netdev=n0`) | log seriale + 6 test host |
| Stack IPv4: Ethernet, ARP (cache 8 voci), ICMP echo, UDP, TCP, DHCP client, DNS A, firewall a regole | Funzionante | test QEMU + 14 test host (`gemini-net`) |
| Configurazione rete: DHCP automatico al boot e comando `dhcp`; statica con `netconfig IP MASK GATEWAY DNS` | Funzionante (QEMU: `10.0.2.15/24`, gateway `10.0.2.2`, DNS `10.0.2.3`, lease 86400 s) | log seriale |
| Servizio HTTP/1.0 in-guest su TCP 8080 (`GET` → `200 OK` con corpo reale) | Funzionante | host `curl` tramite QEMU `hostfwd` |
| Client HTTP/1.0 (`fetch HOST PORT PATH`) via TCP e ARP | Funzionante | `fetch 10.0.2.2 <porta> /index.html` verso server HTTP locale |
| Comandi rete: `net`, `netconfig`, `dhcp`, `ping HOST [COUNT]`, `dns NAME`, `fetch HOST PORT PATH`, `fw [block\|allow\|remove] tcp\|udp PORT` | Funzionante | output nel log seriale e screenshot |
| Firewall in ingresso per il servizio TCP 8080 (regole per protocollo e porta, default allow) | Funzionante | `fw block tcp 8080` → curl rifiutato; `fw allow tcp 8080` → curl accettato |
| Filesystem GemFS v1, driver ATA PIO, comandi `disk`, `format`, `ls`, `cat`, `write`, `mkdir`, `rm`, `rmdir`, `chmod`, persistenza | Funzionante | test QEMU a due avvii + 23 test host |
| Terminale con prompt `gemini> `, editor di riga, cronologia (16 voci), comandi di sistema | Funzionante | test QEMU + test host |
| GDT/TSS proprie, IDT 256 vettori, PIC 8259 rimappata, PIT 100 Hz, tastiera PS/2 IRQ1, console 78x45 con scrolling | Funzionante | log seriale, test QEMU, screenshot |
| PMM a bitmap, paging proprio per heap (64 pagine) e finestra MMIO e1000 (32 pagine), heap free-list | Funzionante | log seriale + comando `mem` |
| Test host dei moduli | 112 test superati | `cargo test` |

## Cosa NON è presente in 0.5.0

- TLS/HTTPS, IPv6, frammentazione IP, UDP applicativo oltre DHCP/DNS, TCP multi-connessione (un client e un server alla volta, senza ritrasmissione completa né controllo di congestione)
- Rinnovo automatico del lease DHCP e riconfigurazione automatica al cambio di link
- DNS solo record A e un server; `fetch` solo HTTP/1.0, senza chunked, redirect o proxy
- Firewall solo in ingresso sul servizio TCP 8080, senza stato, senza filtro in uscita e senza regole per indirizzo
- Esecuzione di programmi esterni, quoting, pipe, redirezione, variabili; cronologia non persistente
- Scheduler, multitasking, userspace, Ring 3, syscall (nessun milestone li ha ancora introdotti)
- APIC timer, IOAPIC, SMP; NMI e double fault hanno stack IST configurati ma non sono esercitati
- Layout tastiera diverso da US e tastiere USB HID
- Utenti diversi da root e permessi completi: GemFS applica solo i bit del proprietario (uid 0)
- Dischi oltre il primary master, LBA48, DMA, IRQ14 e ATAPI/CD-ROM
- Assistente AI Ollama/Gemini: solo progettazione in [docs/AI.md](docs/AI.md) e [docs/AI_SERVICE_DESIGN.md](docs/AI_SERVICE_DESIGN.md) (0.6); mancano processi/syscall, percorso di rete per i processi e TLS con verifica certificati
- Desktop grafico, finestre, taskbar, file manager, impostazioni (0.7)
- Porting ARMv6 / Raspberry Pi 1: solo note in [docs/RASPBERRY_PI_1.md](docs/RASPBERRY_PI_1.md) (0.8); **nessuna immagine ARM è stata prodotta**
- Installer e immagini disco distribuite (0.9): lo script `make-disk.sh` crea solo un'immagine raw vuota da 1 MiB per QEMU
- VirtualBox: la ISO è predisposta per BIOS e UEFI, ma **non è stata verificata** in questo ambiente; la NIC e1000 emulata da VirtualBox non è stata provata
- Hardware reale: non verificato (né x86_64 fisico né NIC Intel reale)

## Avvio rapido

Requisiti: Linux x86_64 con Rust (rustup), `xorriso`, `qemu-system-x86_64`, `make`, `cc`, `curl`. Per i test QEMU servono anche `python3` (server HTTP locale per `fetch`) e `curl` (prova del servizio 8080). La toolchain è bloccata da `rust-toolchain.toml` (Rust 1.101.0 + target `x86_64-unknown-none`).

```bash
./scripts/build-iso.sh          # compila il kernel e crea l'ISO ibrida in build/
./scripts/make-disk.sh          # crea l'immagine raw vuota da 1 MiB (opzionale: run-qemu la crea se manca)
./scripts/run-qemu.sh           # avvio interattivo (rete e1000, DHCP, disco ATA)
./tests/boot_qemu.sh            # test automatico BIOS: 135 controlli, due avvii con lo stesso disco
./tests/boot_qemu.sh uefi       # test automatico UEFI (richiede OVMF)
```

Al primo avvio il disco è vuoto: eseguire `format` nel terminale, poi per esempio `mkdir docs`, `write docs/note.txt ciao`, `ls docs`, `cat docs/note.txt`, `chmod 400 docs/note.txt`. I file restano nel disco `build/gemini-disk-0.5.0.img` tra un avvio e l'altro; `scripts/make-disk.sh --force` lo azzera.

La rete usa QEMU user-mode networking: il kernel riceve `10.0.2.15/24` via DHCP (gateway `10.0.2.2`, DNS `10.0.2.3`). Esempi nel terminale: `net`, `ping 10.0.2.2 3`, `dns example.com`, `netconfig 10.0.2.16 255.255.255.0 10.0.2.2 10.0.2.3`, `dhcp`, `fw block tcp 8080`, `fw allow tcp 8080`. Con `run-qemu.sh` la porta host 18080 è inoltrata al servizio HTTP del guest sulla 8080: dal host `curl http://127.0.0.1:18080/` (cambiare con `GEMINI_HOSTFWD_PORT=...`). Per il test `fetch` verso un server locale: `python3 -m http.server 8000 --bind 127.0.0.1 --directory build/http-root` e poi `fetch 10.0.2.2 8000 /index.html`. `dns` richiede che il resolver del host funzioni; il resto della rete QEMU è isolato da Internet.

Dettagli, prerequisiti e troubleshooting: [docs/BUILD.md](docs/BUILD.md), [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

## Artefatto 0.5.0

L'ultima build verificata in questo ambiente (dettagli in [docs/TESTING.md](docs/TESTING.md)):

| Campo | Valore |
|---|---|
| File | `build/gemini-os-0.5.0-x86_64.iso` |
| Formato | ISO ibrida ISO 9660/Rock Ridge/Joliet + El Torito BIOS/UEFI + HFS+ |
| Bootloader | Limine 12.12.0 (protocollo base revision 6) |
| Dimensione | 5.017.600 byte |
| SHA256 | `4999f5e10697bda8190d3c1ce4d29daabfa03f5550ae754038479ecb98bbeb83` |
| Kernel ELF | 229.368 byte, entry `0xffffffff800076b0`, SHA256 `084c7944ef64e8e783d71376bb0edd4b74ac1a668d4e06f13d361b9b1fbda2ad` |
| Disco vuoto (`scripts/make-disk.sh`) | `build/gemini-disk-0.5.0.img`, 1.048.576 byte, SHA256 `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58` |

Ogni esecuzione di `scripts/build-iso.sh` rigenera ISO, file `.sha256` e manifest (`build/gemini-os-0.5.0-x86_64.manifest.txt`) con versione, dimensione, SHA256 e data UTC. La ISO non è ancora riproducibile bit per bit (contiene timestamp). La ISO **non è firmata** e non è stata provata su VirtualBox o su hardware reale.

## Struttura del repository

```text
kernel/                     kernel Rust no_std (entry, boot log, paging, heap, timer, input, disco, fs, rete, terminale, console, panic handler)
kernel/src/arch/x86_64/     port I/O (inb/outb, inl/outl), GDT/TSS, IDT, PIC 8259, pass-through Local APIC
kernel/src/disk.rs          stato del disco ATA e KernelDisk come BlockDevice
kernel/src/fs.rs            istanza globale GemFS e accesso del terminale
kernel/src/pci.rs           scansione PCI (porte 0xCF8/0xCFC), ricerca e1000 8086:100E, BAR0
kernel/src/net/             driver e1000 (DMA, ring RX/TX), stack di rete, servizi HTTP, comandi
arch/x86_64/linker.ld       linker script x86_64 (higher half, sezione .limine_requests)
arch/x86_64/isr.S           stub interrupt in sintassi Intel (48 vettori + stub riservato)
drivers/serial-16550/       gemini-serial: driver UART 16550 su COM1 (no_std, testabile su host)
drivers/framebuffer/        gemini-framebuffer: framebuffer 32 bpp, font 8x8, TextGrid (no_std, testabile su host)
drivers/keyboard-ps2/       gemini-keyboard: controller i8042 e decoder scancode set 1 (no_std, testabile su host)
drivers/mouse-ps2/          gemini-mouse: mouse PS/2 su porta ausiliaria i8042/IRQ12 e decoder pacchetti a 3 byte (no_std, testabile su host)
drivers/pit-8253/           gemini-pit: calcolo divisore PIT 8253/8254 (no_std, testabile su host)
drivers/ata-pio/            gemini-ata: driver ATA PIO LBA28 per primary master (no_std, testabile su host)
drivers/e1000/              gemini-e1000: registri, descrittori e helper e1000 82540EM (no_std, testabile su host)
crates/gemini-memory/       memory map Limine, PMM a bitmap, indici page table (no_std, testabile su host)
crates/gemini-alloc/        allocatore free-list per il kernel (no_std, testabile su host)
crates/gemini-shell/        line editor, cronologia comandi, parser (no_std, testabile su host)
crates/gemini-fs/           GemFS v1: superblocco, inode, bitmap, directory, permessi (no_std, testabile su host)
crates/gemini-net/          stack di protocollo: eth, arp, ipv4, icmp, udp, tcp, dhcp, dns, firewall (no_std, testabile su host)
boot/limine.conf            configurazione di boot Limine
scripts/build-iso.sh        download Limine verificato, build kernel, ISO, checksum, manifest
scripts/make-disk.sh        immagine disco raw vuota da 1 MiB, checksum, manifest
scripts/run-qemu.sh         avvio interattivo in QEMU con rete utente e1000 e disco ATA
tests/boot_qemu.sh          test automatico QEMU (BIOS/UEFI, due avvii, tastiera, terminale, filesystem, rete, persistenza)
docs/                       architettura, build, sicurezza, roadmap, test, AI, Pi 1, VirtualBox
.github/workflows/ci.yml    CI: fmt, clippy, test host, build ISO, test boot BIOS/UEFI, artefatti
CHANGELOG.md                cronologia delle versioni
```

Il networking è nel kernel (`kernel/src/net/`, `crates/gemini-net`, `drivers/e1000`), non in una directory `networking/` separata. Le directory previste per i milestone successivi (`services/ai-service/`, `desktop/`, `applications/`, `installer/`, `scheduler/`, `arch/armv6/`) **non esistono ancora**: verranno create solo quando conterranno codice reale.

## Sicurezza

Il kernel 0.5.0 è un prototipo sperimentale: gira tutto in Ring 0, single-core, senza userspace e senza separazione dei privilegi. Con la 0.5 lo stack di rete e il servizio HTTP girano in Ring 0 e non esiste TLS, autenticazione o isolamento tra processi: usare la rete solo in ambienti QEMU di test isolati, non esporre la porta 8080 su reti non fidate. Il terminale esegue solo comandi built-in del kernel. GemFS applica solo i permessi del proprietario (uid 0) e non ha journal né cifratura. Limiti e piano: [docs/SECURITY.md](docs/SECURITY.md). Non sono presenti API key o segreti nel repository, nella ISO o nei log.

## Documentazione

- [Architettura](docs/ARCHITECTURE.md) — design 0.5 (rete inclusa) e architettura prevista per i milestone successivi
- [Build e QEMU](docs/BUILD.md) — toolchain, build locale, esecuzione con rete e disco, verifica artefatti
- [VirtualBox](docs/VIRTUALBOX.md) — configurazione della VM (stato: non verificata)
- [Raspberry Pi 1 / ARMv6](docs/RASPBERRY_PI_1.md) — analisi hardware/firmware e progetto (non implementato)
- [Assistente AI](docs/AI.md) — requisiti Ollama/Gemini; [progettazione del servizio e prerequisiti 0.6](docs/AI_SERVICE_DESIGN.md) (non implementato in 0.5)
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


## Desktop 0.7 — Liquid Glass

The Limine menu offers two boot modes: **GEMINI-OS 0.7 preview (desktop)**
(default) and the interactive terminal. The desktop is a native `no_std` Rust
framebuffer compositor (`kernel/src/desktop.rs` + `kernel/src/desktop/`),
with no external UI framework or browser engine:

- **Real frosted glass**: at startup the aurora wallpaper is generated and
  blurred once at quarter resolution (two-pass box blur) into a backdrop
  cache; every glass panel mixes that blurred backdrop with a tint
  (opacity 50–90%), a top sheen, a specular border and a soft drop shadow.
  Frames are composed in a RAM back buffer and presented atomically (double
  buffering). Primitives and the wallpaper generator use integer fixed-point
  math to stay fast under QEMU TCG software emulation.
- **Window manager**: up to 5 overlapping app windows with focus, z-order,
  animated open/close/minimize/maximize/restore, keyboard move (`W`) and
  resize (`R`) modes, title bars with icons, subtitles, status chips and
  minimize/maximize/close controls. A PS/2 mouse on IRQ12 drives a visible
  pointer: click focuses windows and presses buttons (title-bar controls,
  dock, top bar, overlays, Settings rows, Monitor tabs, Files rows,
  Dashboard tiles); dragging the title bar moves a window and dragging the
  bottom-right corner grip resizes it.
- **Desktop chrome**: top bar with RTC clock and date, mode chip, FPS chip,
  quick-settings and notification buttons; bottom dock with app icons,
  running indicators and tooltips; slide-in toast notifications.
- **Apps** (all real data from kernel state): Dashboard (greeting, system
  status, shortcuts), Files (GemFS browser with navigation), System Monitor
  (frame time, FPS, CPU load, frame-history graph, memory, kernel, network
  and storage tabs), Settings (accent color, glass opacity, reduced
  effects, FPS overlay, 24-hour clock, do-not-disturb, About dialog),
  AI Assistant (Ring 3 service facts and provider readiness —
  the provider backend is still not active).
- **Overlays**: application launcher (`SPACE`), quick settings (`Q`),
  notification center (`N`), RTC calendar (`C`) and About dialog (`I`).

Keys: `1`–`5` open/focus apps, `SPACE` launcher, `TAB` cycle windows,
`W` move, `R` resize, `M` maximize/restore, `Z` minimize, `X` close,
`Q` quick settings, `N` notifications, `C` calendar, `I` About, `F` FPS,
`Alt+Tab` cycle, `Alt+F4` close, double-click title bar to maximize.
chip (toggle in quick settings or Settings), `ENTER`/`ESC` confirm/cancel
overlays and move/resize modes. The text terminal is also available as a
desktop app in a window (`6` or the launcher): it runs the same commands as
the text terminal and no longer requires leaving the desktop. `T` is no
longer used to leave the desktop.

**Reduced-effects mode** (Quick settings or Settings) disables blur, shadows
and animations and uses flat opaque panels. Settings are in-memory only: no
user data or configuration files are read or written.

`tests/desktop_qemu.py` boots the desktop entry in QEMU (BIOS), captures 30
real framebuffer screenshots and verifies app surfaces, monitor tabs,
overlays, window controls, move/resize modes, reduced effects, mouse clicks,
title-bar drag and corner resize. Measured in QEMU TCG (no KVM): wallpaper + blur cache
~0.21 s at desktop start, ~90–115 ms per full frame with one window,
~200–320 ms with several overlapping windows or live animations (see
[docs/TESTING.md](docs/TESTING.md)).
