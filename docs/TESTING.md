# Report di test — GEMINI-OS 0.3.0

Data dell'esecuzione: **2026-12-25** (UTC). Questo report riporta solo test realmente eseguiti in questo ambiente. Tutto ciò che non è stato eseguito è elencato in "Non eseguito".

## Ambiente

| Voce | Valore |
|---|---|
| Host | Ubuntu 24.04.5 LTS, x86_64, 2 vCPU, 4 GiB RAM, container senza root/sudo |
| Rust | `rustc 1.101.0 (4fe83d837 2026-12-22)`, `cargo 1.101.0`, target `x86_64-unknown-none` |
| Limine | 12.12.0 (archivio `limine-binary.tar.xz`, SHA256 `112c67884dcd7c9d3c2305fa039776915ac1bd7d3eb971cb3e744ebb9218ad30`) |
| xorriso | 1.5.6 |
| QEMU | 8.2.2 (pacchetto Ubuntu 1:8.2.2+ds-0ubuntu1), avviato senza `-enable-kvm` |
| OVMF | 2024.02-2 (solo per il test UEFI) |

Nota sull'ambiente: il container non ha root né QEMU/xorriso preinstallati. QEMU, xorriso, le librerie e OVMF sono estratti da pacchetti Ubuntu in una directory utente e resi disponibili tramite wrapper nel `PATH` (`QEMU=...`); gli script del repository non contengono percorsi specifici dell'ambiente. La CI GitHub installa gli stessi strumenti con `apt-get` su `ubuntu-24.04`.

## Risultati

| # | Verifica | Comando | Esito |
|---|---|---|---|
| 1 | Formattazione | `cargo fmt --all -- --check` | **PASS** (exit 0) |
| 2 | Clippy crate host | `cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings` | **PASS** (exit 0) |
| 3 | Clippy kernel (target bare-metal) | `cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings` | **PASS** (exit 0) |
| 4 | Test host | `cargo test --workspace --exclude gemini-kernel --locked` | **PASS** — 69 test superati, 0 falliti |
| 5 | Build kernel + ISO | `./scripts/build-iso.sh` | **PASS** |
| 6 | Boot QEMU BIOS + terminale | `GEMINI_SCREENSHOT=build/screen-0.3.ppm ./tests/boot_qemu.sh` | **PASS** — 45 controlli + tastiera + terminale |
| 7 | Boot QEMU UEFI + terminale | `OVMF_CODE=... OVMF_VARS=... ./tests/boot_qemu.sh uefi` | **PASS** — 45 controlli + tastiera + terminale |
| 8 | Schermata del terminale | `screendump` QEMU → `docs/images/terminal-0.3.0.png` | **PASS** — 1280x800, 14.587 byte |
| 9 | Boot interattivo headless | `timeout 8 ./scripts/run-qemu.sh` | **PASS** — avvio completo e marker `BOOT_OK`; uscita 124 per timeout (atteso) |
| 10 | Sintassi script | `bash -n scripts/*.sh tests/*.sh` | **PASS** (exit 0) |

### Dettaglio test host (69 test)

- `gemini-alloc`: 8 test (init e allineamento, alloc/free, allineamenti, split e riuso, coalescing, richieste fuori dimensione, free invalidi/doppi, stress deterministico).
- `gemini-framebuffer`: 17 test (7 del driver: configurazioni, packing RGB/BGR, clipping, bounds, glifi, non ASCII; 10 del `TextGrid`: stili, wrap a fine colonna, newline con scroll, `scroll_up`, backspace senza cancellare il prompt, tab, caratteri non stampabili, `clear`, griglia 0x0, `set_cursor` con clamping).
- `gemini-keyboard`: 7 test (lettere/cifre/simboli, Shift, Caps Lock, tasti estesi con frecce/Home/End/Delete e keypad Enter, codici estesi sconosciuti ignorati, codici sconosciuti, byte di configurazione controller).
- `gemini-memory`: 16 test (6 memory map, 7 PMM bitmap, 3 indici page table e indirizzi canonici).
- `gemini-pit`: 3 test (divisori standard, frequenze fuori range, frequenza reale).
- `gemini-serial`: 3 test (divisori di baud, baud non validi, CRLF).
- `gemini-shell`: 15 test (ordine cronologia; salto di righe vuote e duplicati consecutivi; scarto della voce più vecchia quando piena; sanificazione/truncamento a 69 caratteri; inserimento al cursore; rifiuto di caratteri non stampabili e limite riga; Backspace/Delete attorno al cursore; navigazione con limiti; Up/Down con ripristino della bozza; uscita dalla cronologia dopo una modifica; `accept` registra e azzera; riga inviata indipendente dall'editor; parsing di comando e argomenti; rifiuto di righe vuote; argomenti opzionali).

### Artefatti della build verificata

```text
artifact: gemini-os-0.3.0-x86_64.iso
version: 0.3.0
target: x86_64 (Limine protocol, base revision 6)
bootloader: Limine 12.12.0
iso_filesystem: ISO 9660 + Rock Ridge + Joliet + El Torito (BIOS/UEFI) + HFS+
size_bytes: 4939776
sha256: 8afa919b489bbb705f17b09be53381c149f041b935cb3339d16a182c2ab823cf
built_utc: 2026-12-25T15:09:15Z
```

Kernel ELF (`target/x86_64-unknown-none/release/gemini-kernel`): 149.848 byte, SHA256 `0faf5a132fbbccc080ded3909d610be2163f0a634a3709deafb73969adf0fbd7`, ELF64 `ET_EXEC`, macchina AMD x86-64, entry `0xffffffff80003097`.

La ISO non è riproducibile bit per bit: ogni build genera nuovi timestamp e quindi un nuovo SHA256. I valori sopra sono quelli della build su cui sono stati eseguiti i test 6-9.

### Log seriale — QEMU BIOS (`build/logs/qemu-boot.log`, estratto)

```text
[gemini] Serial COM1: 16550 UART, 115200 8N1, loopback passed
[gemini] Limine handoff: Limine 12.12.0, protocol base revision 6
[gemini] Kernel cmdline: gemini.mode=terminal
[gemini] Firmware: x86 BIOS
[gemini] Framebuffer: 1280x800, pitch 5120, 32 bpp RGB
[gemini] HHDM: direct map offset 0xffff800000000000
[gemini] Memory map: 17 regions, 254 MiB usable in 3 ranges
[gemini] CPU: GDT loaded (CS=0x8), TSS active (TR=0x18)
[gemini] CPU: IDT loaded (256 vectors, limit 4095)
[gemini] PIC: 8259 remapped to vectors 32-47
[gemini] PMM: bitmap, 65027 of 65381 frames free (254 MiB)
[gemini] Paging: 64 pages mapped at 0xffffff0000000000 (own PT)
[gemini] Heap: 256 KiB free-list, Vec/Box self-test OK (sum 5050, leaked 0 B)
[gemini] APIC: LINT0 ExtINT unmasked (0x00008700) for PIC pass-through
[gemini] Timer: PIT channel 0 at 100 Hz armed (divisor 11932)
[gemini] Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok
[gemini] Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel
[gemini] Timer: tick self-test passed (10 IRQ0 ticks)
[gemini] Terminal: line editor ready (max 69 chars, history 16 entries)
[gemini] Kernel: GEMINI-OS 0.3.0 x86_64, interrupts active
GEMINI-OS:BOOT_OK version=0.3.0 arch=x86_64 mode=terminal
[gemini] Console input: "gemini"
[terminal] Unknown command: 'gemini'. Type 'help' for the list.
[gemini] Console input: "help"
[terminal] Commands: help, mem, ticks, uptime, version, history, echo, clear
[terminal] Line editing: Left/Right, Home/End, Delete, Backspace; Up/Down history.
[gemini] Console input: "help"
[terminal] Commands: help, mem, ticks, uptime, version, history, echo, clear
[terminal] Line editing: Left/Right, Home/End, Delete, Backspace; Up/Down history.
[gemini] Console input: "mem"
[terminal] Physical memory: 253 MiB free of 255 MiB (64959 / 65381 frames of 4 KiB)
[terminal] Kernel heap: 256 KiB total, 0 B used, 262144 B free, 0 live allocations
[gemini] Console input: "echo alpha beta"
[terminal] alpha beta
[gemini] Console input: "ticks"
[terminal] Ticks: 899 (100 Hz PIT)
[gemini] Console input: "uptime"
[terminal] Uptime: 10.20 s (1020 ticks at 100 Hz)
[gemini] Console input: "version"
[terminal] GEMINI-OS 0.3.0 (x86_64, bare-metal, no_std)
[gemini] Console input: "version"
[terminal] GEMINI-OS 0.3.0 (x86_64, bare-metal, no_std)
[gemini] Console input: "history"
[terminal] History: 8 entries (oldest first)
[terminal]    1  gemini
[terminal]    2  help
[terminal]    3  mem
[terminal]    4  echo alpha beta
[terminal]    5  ticks
[terminal]    6  uptime
[terminal]    7  version
[terminal]    8  history
[gemini] Console input: "clear"
[terminal] Screen cleared.
[gemini] Console input: "help"
[terminal] Commands: help, mem, ticks, uptime, version, history, echo, clear
[terminal] Line editing: Left/Right, Home/End, Delete, Backspace; Up/Down history.
[gemini] Console input: "mem"
[terminal] Physical memory: 253 MiB free of 255 MiB (64959 / 65381 frames of 4 KiB)
[terminal] Kernel heap: 256 KiB total, 0 B used, 262144 B free, 0 live allocations
[gemini] Console input: "uptime"
[terminal] Uptime: 17.83 s (1783 ticks at 100 Hz)
```

Dopo `uptime` il test invia 30 Invio: il log contiene 30 righe `[gemini] Console input: ""` (omesse qui; 30 in totale, nessun output perché la riga vuota non è un comando) e infine:

```text
[gemini] Console input: "ticks"
[terminal] Ticks: 2481 (100 Hz PIT)
```

Le 30 righe vuote portano la console oltre le 45 righe della griglia e verificano lo scrolling reale; il comando `ticks` eseguito dopo lo scroll conferma che il terminale risponde ancora.

### Log seriale — QEMU UEFI (`build/logs/qemu-boot-uefi.log`, righe chiave)

```text
[gemini] Kernel cmdline: gemini.mode=terminal
[gemini] Firmware: EFI64
[gemini] Memory map: 34 regions, 465 MiB usable in 9 ranges
[gemini] PMM: bitmap, 119079 of 130679 frames free (465 MiB)
[gemini] APIC: LINT0 ExtINT unmasked (0x00000700) for PIC pass-through
[gemini] Terminal: line editor ready (max 69 chars, history 16 entries)
GEMINI-OS:BOOT_OK version=0.3.0 arch=x86_64 mode=terminal
[terminal] History: 8 entries (oldest first)
[terminal] Screen cleared.
```

Anche in UEFI il test supera 45 controlli + tastiera + terminale (30 righe `Console input: ""` e `ticks` finale).

### Controlli automatici (uguali per BIOS e UEFI, 45 voci)

Presenza di: `GEMINI-OS:BOOT_OK version=0.3.0 arch=x86_64 mode=terminal`, handoff Limine con base revision 6, cmdline `gemini.mode=terminal`, firmware atteso, loopback COM1, framebuffer 32 bpp RGB, HHDM, memory map con MiB utilizzabili, GDT/TSS (`CS=0x8`, `TR=0x18`), IDT, rimappatura PIC, pass-through APIC LINT0, PMM, paging 64 pagine a `0xffffff0000000000`, heap con self-test 5050/0 B, PIT 100 Hz (divisore 11932), tastiera PS/2 attiva con ACK, `#BP` con `iretq`, self-test 10 tick, `Terminal: line editor ready (max 69 chars, history 16 entries)`, kernel 0.3.0 con interrupt attivi; input `gemini` con messaggio `Unknown command: 'gemini'. Type 'help' for the list.`; `Console input: "help"` e lista comandi; `mem` con memoria fisica e heap; `echo alpha beta` con output `alpha beta`; `ticks`; `uptime`; `version` con `GEMINI-OS 0.3.0 (x86_64, bare-metal, no_std)`; `History: 8 entries (oldest first)` e voce `4  echo alpha beta`; `clear` con `Screen cleared.`; `Console input: "history"`; assenza di `GEMINI-OS:PANIC`, `GEMINI-OS:BOOT_FAIL`, `WARN:`, `loopback FAILED`. Inoltre il test verifica i flag `keyboard_ok`, `edit_ok`, `nav_ok`, `commands_ok`, `history_ok`, `clear_ok`, `scroll_ok`.

### Sequenza di input nel test QEMU

Il test avvia QEMU con `-monitor telnet:127.0.0.1:<porta>,server=on,wait=off` (porta casuale; `QEMU_MONITOR_PORT` per forzarla) e invia comandi `sendkey` tramite `/dev/tcp` di bash, senza dipendenze extra:

1. attende `GEMINI-OS:BOOT_OK`;
2. `g e m i n i x`, `backspace`, `ret` → `Console input: "gemini"` e comando sconosciuto (Backspace, Invio, IRQ1, decoder, terminale);
3. `h l p`, `left`, `left`, `e`, `ret` → la riga diventa `help` e il terminale stampa la lista comandi (freccia sinistra e inserimento in mezzo);
4. `e l p`, `home`, `h`, `end`, `ret` → la riga diventa `help` e il terminale stampa di nuovo la lista (Home, End);
5. `mem`, `echo alpha beta`, `ticks`, `uptime`, `version` + Invio → output reali nel log;
6. `up`, `ret` → riesegue `version` (seconda riga `GEMINI-OS 0.3.0 ...`); poi `up`, `up`, `down`, `down`, `history`, `ret` → elenco di 8 voci;
7. `clear` + Invio → `Screen cleared.`; poi `help`, `mem`, `uptime` sulla schermata pulita; se `GEMINI_SCREENSHOT` è impostato esegue `screendump`;
8. 30 `ret` (30 righe vuote oltre le 45 righe della griglia) e poi `ticks` + Invio → seconda riga `Ticks:` (scrolling e terminale ancora reattivo).

Nota: la freccia destra e Delete sono coperte dai test host (decoder PS/2 e `LineEditor`), ma non dalla sequenza QEMU. Il tasto Invio del tastierino e gli altri simboli sono coperti dai test host del decoder.

### Schermata del terminale

`screendump` QEMU (BIOS, 1280x800, `-vga std`) → `build/screen-0.3.ppm` → `docs/images/terminal-0.3.0.png` (14.587 byte). Ispezionata visivamente: header `GEMINI-OS v0.3.0` con logo e etichetta `TERMINAL | x86_64`, banner `GEMINI-OS terminal - type 'help' for commands`, output di `help`, `mem` (`Physical memory: 253 MiB free of 255 MiB (64959 / 65381 frames of 4 KiB)`, `Kernel heap: 256 KiB total, 0 B used, 262144 B free, 0 live allocations`), `uptime` (`Uptime: 17.83 s (1783 ticks at 100 Hz)`), prompt `gemini> ` con cursore lime, footer `Milestone 0.3 | terminal | line editor | history | PIT 100 Hz | PS/2 IRQ1`. Non è un desktop e non contiene dati inventati.

### `run-qemu.sh` (headless)

Eseguito con `timeout 8 ./scripts/run-qemu.sh` in assenza di display: log completo fino a `[gemini] Terminal: line editor ready (max 69 chars, history 16 entries)`, `[gemini] Kernel: GEMINI-OS 0.3.0 x86_64, interrupts active` e `GEMINI-OS:BOOT_OK version=0.3.0 arch=x86_64 mode=terminal`; uscita 124 (timeout richiesto, il kernel resta nel loop interattivo). La modalità con finestra grafica non è stata provata (nessun display nell'ambiente).

## Problemi incontrati e risolti durante lo sviluppo

1. **Limite della riga e a capo della griglia.** `TextGrid::put_char` va a capo quando il cursore raggiunge la colonna 78; con 8 celle di prompt una riga da 70 caratteri avrebbe portato il cursore sulla riga successiva, rompendo l'editing a riga singola. Limite fissato a 69 caratteri (8 + 69 = 77) e `update_input` cancella sempre esattamente 69 celle dopo il prompt.
2. **Attesa sbagliata nel test QEMU per `history`.** Il primo test si aspettava 7 voci, ma il comando `history` viene registrato nella cronologia prima di essere eseguito (comportamento voluto, come in una shell comune): le voci reali sono 8. Corretta l'attesa del test, non il comportamento.
3. **Due test host nuovi sbagliati.** Il test di `set_cursor` si aspettava che scrivere in mezzo alla riga spostasse il carattere esistente (non è così: lo sovrascrive), e il test di Backspace/Delete aveva un'aspettativa errata sulla stringa intermedia. Corretti i test in base al comportamento corretto del codice.

## Non eseguito (nessuna dichiarazione di riuscita)

- **VirtualBox**: non installato nell'ambiente; nessun avvio della ISO in VirtualBox (BIOS o UEFI).
- **Hardware x86_64 reale**: nessuna prova su PC fisico.
- **Raspberry Pi 1 / ARMv6**: non implementato; nessun kernel ARMv6, nessuna immagine microSD, nessun test su hardware o emulazione ARM.
- **Freccia destra e Delete in QEMU**: decodifica ed editing coperti solo dai test host, non dalla sequenza `sendkey`.
- **Persistenza della cronologia**: non esiste (solo memoria); nessun test di riavvio.
- **Esecuzione di programmi esterni, quoting, pipe, redirezione**: non implementati; il terminale esegue solo i comandi built-in.
- **Panic handler ed eccezioni fatali**: la schermata e il marker `GEMINI-OS:PANIC` sono compilati, ma nessun test automatico provoca un'eccezione fatale o un panico; solo `int3` (`#BP`) è esercitato.
- **NMI e double fault con stack IST**: configurati in GDT/TSS ma non provocati.
- **APIC timer, IPI, IOAPIC, SMP**: non implementati (si usa PIC + PIT).
- **Layout tastiera diverso da US** e **tastiere USB HID**: non supportati.
- **GitHub Actions**: il workflow `.github/workflows/ci.yml` è aggiornato ma non è stato eseguito su GitHub durante questa sessione; gli stessi comandi sono stati eseguiti localmente come sopra.
- **KVM**: QEMU ha girato senza accelerazione KVM; non è stata misurata la velocità del boot.
- **Finestra grafica di `run-qemu.sh`**: nessun display nell'ambiente.

## Riproduzione

```bash
# prerequisiti: Rust (rustup), qemu-system-x86, xorriso, build-essential, curl, ovmf
cargo fmt --all -- --check
cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings
cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings
cargo test --workspace --exclude gemini-kernel --locked
./scripts/build-iso.sh
./tests/boot_qemu.sh
./tests/boot_qemu.sh uefi
GEMINI_SCREENSHOT=build/screen-0.3.ppm ./tests/boot_qemu.sh   # screenshot opzionale
ffmpeg -y -i build/screen-0.3.ppm docs/images/terminal-0.3.0.png
```

I log completi e il manifest sono prodotti in `build/` (non versionato). Il test richiede `bash` con `/dev/tcp` (supportato da bash su Ubuntu) e una porta TCP locale libera per il monitor QEMU.
