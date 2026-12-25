# Architettura di GEMINI-OS

Questo documento descrive l'architettura effettiva della versione 0.1.0 e l'architettura prevista per i milestone successivi. Tutto ciò che è marcato **previsto** o **pianificato** non è implementato in 0.1.0.

## Principi

1. **Kernel originale, bare-metal, `no_std`.** Nessun Linux sotto, nessun bootloader Linux, nessuna libreria di sistema nel kernel. Solo Rust `core` e codice scritto nel repository.
2. **Moduli indipendenti.** Architettura, driver e servizi sono crate/moduli separati con confini chiari. Il codice testabile senza hardware (memory map, packing pixel, divisori UART) è in crate host-testabili.
3. **Nessuna simulazione.** Ogni riga del boot report deriva da dati reali del bootloader o da self-test hardware (es. loopback UART). Se una funzione manca, il sistema lo dichiara e si ferma o annota un warning.
4. **Sicurezza e segreti by design.** Nessuna API key o segreto nel kernel, nella ISO, nei log o nel repository. L'assistente AI sarà un servizio userspace separato, con consenso esplicito e nessuna esecuzione automatica di comandi suggeriti.
5. **Verifica misurabile.** Un componente è dichiarato supportato solo se esiste una prova riproducibile (test automatico, log, screenshot). La matrice è in [COMPATIBILITY.md](COMPATIBILITY.md).

## Flusso di boot 0.1.0 (x86_64)

```text
Firmware (SeaBIOS o OVMF/EDK2, BIOS o UEFI)
        │  carica El Torito (limine-bios-cd.bin / limine-uefi-cd.bin)
        ▼
Limine 12.12.0  (config: /boot/limine/limine.conf, timeout 0)
        │  trova i marker .limine_requests_start / .limine_requests_end,
        │  risponde alle richieste, mappa HHDM, framebuffer, stack 128 KiB,
        │  carica l'ELF in higher half e salta a _start con interrupt disabilitati
        ▼
gemini-kernel (0xffffffff80000000, protocollo Limine base revision 6)
        │  1. cli                           (nessuna IDT in 0.1)
        │  2. init COM1 16550 + loopback    → riga di boot report + seriale
        │  3. verifica base revision         (BOOT_FAIL se non supportata)
        │  4. legge bootloader info, cmdline, firmware type
        │  5. valida il framebuffer 32 bpp RGB e crea l'handle
        │  6. legge offset HHDM e memory map (riepilogo RAM utilizzabile)
        │  7. disegna il boot report sul framebuffer
        │  8. stampa GEMINI-OS:BOOT_OK sul seriale
        ▼
halt loop (cli; hlt)
```

### Richieste Limine

Il kernel dichiara a mano le strutture C del protocollo (vedi `kernel/src/limine.rs`, riferimento `limine-protocol` trunk compatibile con Limine 12.12.0) e richiede:

| Richiesta | Revisione | Uso in 0.1.0 |
|---|---|---|
| Base revision tag | 6 | Verifica compatibilità e versione caricata |
| Bootloader info | 0 | Nome/versione nel boot report |
| Executable cmdline | 0 | `Kernel cmdline: gemini.mode=console` |
| Firmware type | 0 | `x86 BIOS` oppure `EFI64` |
| Stack size | 0 | 128 KiB |
| HHDM | 0 | Offset della mappa diretta higher half |
| Framebuffer | 0 | Framebuffer primario 1280x800x32 |
| Memory map | 0 | Conteggio regioni e RAM utilizzabile |

Le richieste e i marker stanno nella sezione `.limine_requests` (con `.limine_requests_start` e `.limine_requests_end`), tenuta dal linker script in un segmento `PT_LOAD` leggibile/scrivibile dedicato. Il kernel è un ELF64 `ET_EXEC` non-PIE in higher half, compilato con `code-model=kernel` e `relocation-model=static`; questa combinazione è necessaria perché Limine lo carichi in modo deterministico (la prima prova con ELF PIE non superava il boot).

### Memoria in 0.1.0

- Il kernel è linkato a `0xffffffff80000000`; i segmenti sono mappati da Limine con i permessi del linker script (testo RX, rodata R, dati/richieste RW).
- L'HHDM è fornita da Limine (`0xffff800000000000` in QEMU) e serve per accedere a strutture e framebuffer.
- La memory map viene solo letta e riepilogata; **non esiste ancora** un allocatore, una paginazione propria o un heap. Il framebuffer è mappato dal bootloader.
- La memoria utilizzabile riportata in QEMU (254 MiB con 256 MiB di RAM in BIOS, 465 MiB con 512 MiB in UEFI) è la somma delle regioni `USABLE` della mappa Limine.

### Moduli e crate

| Percorso | Tipo | Responsabilità | Test |
|---|---|---|---|
| `kernel/` | bin `no_std` | Entry point, richieste Limine, boot report, panic handler, orchestrazione | build per `x86_64-unknown-none`; verifica reale via QEMU |
| `drivers/serial-16550/` | lib `no_std` | UART 16550 su COM1, baud, loopback, scrittura polled, CRLF | 3 test host |
| `drivers/framebuffer/` | lib `no_std` | Validazione framebuffer 32 bpp RGB, pixel/rettangoli, testo 8x8 | 7 test host |
| `crates/gemini-memory/` | lib `no_std` | Tipi memory map, accumulatore e riepilogo senza allocazioni | 6 test host |
| `arch/x86_64/linker.ld` | linker script | Layout higher half e sezione richieste Limine | verificato dal boot QEMU |

### Boot report e seriale

Il kernel non usa `alloc`. Ogni riga del report è formattata in un buffer fisso (`FixedString<112>`) e inviata subito a COM1 con il prefisso `[gemini] ` (o `[gemini] WARN: `). Lo stesso elenco viene disegnato sul framebuffer. Il marker finale `GEMINI-OS:BOOT_OK version=0.1.0 arch=x86_64 mode=console` è il contratto usato dal test automatico. In caso di panico viene stampato `GEMINI-OS:PANIC ...`, disegnata una schermata di panico e la CPU si ferma.

## Architettura prevista per i milestone successivi

> Le sezioni seguenti descrivono il progetto. **Non sono implementate in 0.1.0** e le directory citate non esistono ancora.

### 0.2 — Memoria, interrupt, seriale, framebuffer

- `arch/x86_64/`: entry assembly, GDT/TSS, IDT, eccezioni, PIC/APIC, port I/O.
- `memory/`: parser della memory map Limine → physical memory manager a bitmap, paginazione higher-half, heap kernel con allocatore (es. linked-list o slab) dopo `kmain`.
- `interrupts/`: IDT, gestori di eccezioni e IRQ, timer PIT/APIC.
- Console framebuffer con scrolling e input tastiera PS/2 attivo su IRQ.

### 0.3 — Terminale e input

- Terminale kernel/userspace con line editing, cronologia, comandi built-in.
- Driver tastiera (PS/2 e USB HID), mappatura tastiera, modalità terminale selezionabile in `limine.conf` tramite cmdline.

### 0.4 — Filesystem e storage

- Driver disco (AHCI/ATA, virtio-blk) e immagine disco QEMU/VirtualBox.
- Filesystem originale o dedicato documentato, permessi, mount, strumenti di ispezione, test di corruzione.

### 0.5 — Networking e servizi

- Stack TCP/IP, driver virtio-net/e1000, DHCP, DNS, socket; servizio di configurazione e firewall quando implementabile.
- Bus IPC e supervisore di servizi userspace.

### 0.6 — Assistente AI (servizio userspace separato)

- `services/ai-service/`: processo userspace separato dal kernel, client HTTP(S) per Ollama e Google Gemini, selettore provider (Ollama/Gemini/Automatico), verifica connessione, timeout, errori, streaming se supportato, cronologia, configurazione.
- Segreti solo in archivio protetto o variabili d'ambiente del servizio; mai in kernel, ISO, log o repository.
- Nessun invio di dati a un provider senza consenso; nessuna esecuzione automatica di comandi suggeriti.
- Su Raspberry Pi 1 solo AI remota via rete. Dettagli: [AI.md](AI.md).

### 0.7 — Desktop grafico

- `desktop/`: compositore/UI originale ispirata a Windows 11/Linux, tema scuro, accenti lime e viola, pannello applicazioni, finestre, taskbar.
- `applications/`: terminale, file manager, impostazioni, monitor di sistema, AI Assistant.
- UI framebuffer leggera per hardware limitato (incl. ARMv6).
- La schermata di boot 0.1.0 **non è** un desktop e non finge di esserlo.

### 0.8 — Port ARMv6 Raspberry Pi 1

- `arch/armv6/`: target ARM1176JZF-S / ARMv6ZK, 32-bit, VFPv2, senza NEON e senza istruzioni ARMv7/AArch64.
- Boot via firmware GPU (bootcode.bin → start.elf) con `kernel.img` a `0x8000` e driver PL011, System Timer, mailbox framebuffer, EMMC.
- Immagine `.img` per microSD con checksum; test su hardware reale o emulazione adeguata prima di dichiarare supporto. Dettagli: [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md).

### 0.9 — Installer e immagini distinte

- Installer con partizionamento, copy-on-write delle immagini e verifica SHA256; ISO x86_64, disco virtuale QEMU/VirtualBox, immagine microSD ARMv6.

### 1.0 — Release stabile

- Solo dopo tutti i test previsti: unit test, integration test, boot QEMU BIOS/UEFI, VirtualBox, ARMv6, sicurezza, documentazione e artefatti firmati/verificati.
