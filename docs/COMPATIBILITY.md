# Matrice di compatibilità

Regola: una voce è "verificata" solo se esiste una prova eseguita e registrata in [TESTING.md](TESTING.md). "Non verificato" non significa compatibile. "Non implementato" significa che il codice non esiste.

## Piattaforme di avvio

| Piattaforma / firmware | Formato | Stato 0.3.0 | Prova |
|---|---|---|---|
| QEMU x86_64, BIOS legacy (SeaBIOS), `-machine pc`, 256 MiB | ISO ibrida (`-cdrom`) | **Verificato** | `tests/boot_qemu.sh` (45 controlli + tastiera + terminale) |
| QEMU x86_64, UEFI (OVMF/EDK2), `-machine q35`, 512 MiB | ISO ibrida (El Torito EFI + `EFI/BOOT/BOOTX64.EFI`) | **Verificato** | `tests/boot_qemu.sh uefi` (45 controlli + tastiera + terminale) |
| VirtualBox x86_64 (BIOS legacy) | ISO ibrida | **Non verificato** — VirtualBox non disponibile nell'ambiente di build | — |
| VirtualBox x86_64 (UEFI) | ISO ibrida | **Non verificato** | — |
| PC x86_64 fisico (BIOS o UEFI) | ISO | **Non verificato** | — |
| Raspberry Pi 1 Model B/B+ (BCM2835, ARM1176JZF-S, ARMv6ZK) | Immagine microSD `.img` | **Non implementato / non supportato** — nessun kernel ARMv6, nessuna immagine prodotta | — |
| QEMU ARM (target ARMv6) | — | **Non applicabile** in 0.3.0 | — |

## Funzionalità del kernel 0.3.0

| Funzionalità | Stato | Note |
|---|---|---|
| Boot Limine protocollo base revision 6 | Verificato in QEMU | Richieste scritte a mano, marker start/end, ELF `ET_EXEC` higher half non-PIE; cmdline `gemini.mode=terminal` |
| Framebuffer 32 bpp RGB (1280x800 in QEMU) | Verificato | Solo 32 bpp, modello RGB, canali 8 bit; altri formati generano un warning e boot serial-only |
| Output seriale COM1 16550 | Verificato in QEMU | Polled, 115200 8N1, loopback self-test superato in QEMU |
| Console testuale framebuffer 78x45 con scrolling | Verificato | Testo monospace 8x8 (scala 2), prompt `gemini> `, output dei comandi, cursore lime; scrolling esercitato in QEMU con 30 righe vuote e un comando `ticks` dopo lo scroll; screenshot `docs/images/terminal-0.3.0.png` |
| Terminale interattivo con comandi built-in | Verificato in QEMU | `help`, `mem`, `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`, comando sconosciuto con messaggio; nessun programma esterno, nessun disco, nessuna rete |
| Editor di riga con cursore | Verificato in QEMU (Left, Home, End, Backspace) + test host (anche Right, Delete) | Inserimento in mezzo alla riga, limite 69 caratteri, la riga non va a capo; Right e Delete sono esercitati solo dai test host del decoder e di `gemini-shell` |
| Cronologia comandi in memoria | Verificato in QEMU | Up/Down via `sendkey`, `history` elenca le voci; 16 voci, salta righe vuote e duplicati consecutivi, non persistente; bozza ripristinata con Down |
| Parser dei comandi | Verificato in QEMU + test host | Nome = prima parola, argomenti = testo restante senza spazi ai bordi; nessun quoting, pipe o redirezione; nomi sensibili alle maiuscole |
| GDT propria e TSS 64 bit | Verificato in QEMU | Selettori `CS=0x8`, `TR=0x18`; IST1 per double fault e IST2 per NMI configurati (non esercitati) |
| IDT propria (256 vettori) | Verificato in QEMU | 48 stub assembly + stub riservato; `sidt` verifica base/limite; fault controllato `int3` (`#BP`) risolto con `iretq` |
| Eccezioni fatali | Implementato, non forzato nel test | Qualsiasi eccezione non gestita porta a panic seriale + schermata di panico + halt; percorso non esercitato da test automatico |
| PIC 8259 (rimappatura, maschere, EOI) | Verificato in QEMU | Vettori 32..47; IRQ0 (timer) e IRQ1 (tastiera) attivi |
| Local APIC: solo pass-through LINT0 ExtINT | Verificato in QEMU | Necessario perché Limine/firmware lasciano l'APIC attiva con LINT0 mascherato; pagina MMIO APIC mappata con page table proprie uncached (PWT+PCD). APIC timer, IPI e IOAPIC **non implementati** |
| Timer PIT 8253/8254 canale 0 | Verificato in QEMU | 100 Hz, divisore 11932, contatore tick su IRQ0; self-test di 10 tick; `ticks` e `uptime` leggono il contatore reale |
| Tastiera PS/2 su IRQ1 | Verificato in QEMU (BIOS e UEFI) | Scancode set 1 tramite traduzione i8042; lettere, cifre, simboli, Shift, Caps Lock, Backspace, Invio, frecce, Home, End, Delete, tastierino esteso; solo layout US; nessun supporto USB HID |
| PMM a bitmap | Verificato in QEMU | Frame da 4 KiB, fino a 4 GiB con bitmap statica da 128 KiB; prime 1 MiB riservate; `mem` mostra i contatori reali |
| Paging proprio per il range heap | Verificato in QEMU | 64 pagine da 4 KiB a `0xffffff0000000000` (PML4 510), page table allocate dal PMM, verifica lettura/scrittura via alias HHDM; pagine heap RW senza NX |
| Heap free-list + `#[global_allocator]` | Verificato in QEMU | 256 KiB, self-test `Vec`/`Box`, somma 5050, 0 byte trattenuti; `mem` mostra `0 B used, 262144 B free, 0 live allocations` a terminale pronto |
| Lettura memory map e HHDM | Verificato | Riepilogo e uso reale per PMM/paging |
| Panic handler | Implementato, non esercitato nel boot normale | Marker `GEMINI-OS:PANIC`, schermata di panico, halt |
| Scheduler / multitasking | Non implementato | Single CPU, main loop con `hlt`; previsto nei milestone successivi |
| Userspace / Ring 3 / syscall | Non implementato | Tutto il codice gira in Ring 0 |
| Esecuzione di programmi esterni dal terminale | Non implementato | Il terminale esegue solo comandi built-in del kernel |
| Filesystem / storage | Non implementato | Milestone 0.4 |
| Networking / firewall | Non implementato | Milestone 0.5 |
| Assistente AI (Ollama/Gemini) | Non implementato | Milestone 0.6; solo progetto in `docs/AI.md` |
| Desktop grafico (finestre, taskbar, app) | Non implementato | Milestone 0.7 |
| VirtualBox | Non verificato | Vedere `docs/VIRTUALBOX.md` |
| Raspberry Pi 1 / ARMv6 | Non implementato | Milestone 0.8; nessuna immagine ARM |
| SMP / APIC timer / IOAPIC / NMI / double fault | Non implementato o non esercitato | L'IST per `#DF`/NMI è configurato ma non è stato provocato un fault; single CPU |

## Dettaglio ISO 0.3.0

- Filesystem: ISO 9660 + Rock Ridge + Joliet, HFS+ (ibrida), protective MBR/GPT.
- Avvio BIOS: El Torito no-emulation `boot/limine/limine-bios-cd.bin`, stage BIOS installato con `limine bios-install`.
- Avvio UEFI: `boot/limine/limine-uefi-cd.bin` e `EFI/BOOT/BOOTX64.EFI` (più `BOOTIA32.EFI` per completezza).
- Configurazione: `/boot/limine/limine.conf` (timeout 0, una voce: `GEMINI-OS 0.3.0 (x86_64, terminal)`, cmdline `gemini.mode=terminal`, risoluzione 1280x800x32).
- Kernel: `boot/gemini-kernel`, ELF64 x86-64 `ET_EXEC`, entry `0xffffffff80003097`, 149.848 byte nella build verificata, 4 segmenti `PT_LOAD`.
- Limine: 12.12.0, SHA256 archivio `112c67884dcd7c9d3c2305fa039776915ac1bd7d3eb971cb3e744ebb9218ad30`.
- Artefatto verificato: `gemini-os-0.3.0-x86_64.iso`, 4.939.776 byte, SHA256 `8afa919b489bbb705f17b09be53381c149f041b935cb3339d16a182c2ab823cf`.
- Screenshot delle versioni: `docs/images/terminal-0.3.0.png` (0.3.0), `docs/images/console-0.2.0.png` (0.2.0, storico), `docs/images/boot-0.1.0.png` (0.1.0, storico).
