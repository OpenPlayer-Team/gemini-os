# Report di test — GEMINI-OS 0.4.0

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

Nota sull'ambiente: il container non ha root né QEMU/xorriso preinstallati. QEMU, xorriso, le librerie e OVMF sono estratti da pacchetti Ubuntu in una directory utente e resi disponibili tramite wrapper nel `PATH`; gli script del repository non contengono percorsi specifici dell'ambiente. La CI GitHub installa gli stessi strumenti con `apt-get` su `ubuntu-24.04`.

## Risultati

| # | Verifica | Comando | Esito |
|---|---|---|---|
| 1 | Formattazione | `cargo fmt --all -- --check` | **PASS** (exit 0) |
| 2 | Clippy crate host | `cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings` | **PASS** (exit 0) |
| 3 | Clippy kernel (target bare-metal) | `cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings` | **PASS** (exit 0) |
| 4 | Test host | `cargo test --workspace --exclude gemini-kernel --locked` | **PASS** — 92 test superati, 0 falliti |
| 5 | Build kernel + ISO | `./scripts/build-iso.sh` | **PASS** |
| 6 | Test QEMU BIOS (due avvii, stesso disco) | `GEMINI_SCREENSHOT=build/screen-0.4.ppm ./tests/boot_qemu.sh` | **PASS** — 92 controlli + tastiera + terminale + filesystem + persistenza |
| 7 | Test QEMU UEFI (due avvii, stesso disco) | `OVMF_CODE=... OVMF_VARS=... ./tests/boot_qemu.sh uefi` | **PASS** — 92 controlli + tastiera + terminale + filesystem + persistenza |
| 8 | Schermata del terminale | `screendump` QEMU → `docs/images/terminal-0.4.0.png` | **PASS** — 1280x800, 13.278 byte |
| 9 | Immagine disco vuota | `./scripts/make-disk.sh` | **PASS** — 1.048.576 byte, `.sha256` e manifest |
| 10 | Boot interattivo headless | `timeout 8 ./scripts/run-qemu.sh` | **PASS** — avvio completo, disco rilevato e marker `BOOT_OK`; uscita 124 per timeout (atteso) |
| 11 | Sintassi script | `bash -n scripts/*.sh tests/*.sh` | **PASS** (exit 0) |

### Dettaglio test host (92 test)

- `gemini-alloc`: 8 test (init e allineamento, alloc/free, allineamenti, split e riuso, coalescing, richieste fuori dimensione, free invalidi/doppi, stress deterministico).
- `gemini-ata`: 6 test (parsing di modello e settori da `IDENTIFY`, trim di spazi e padding, rifiuto di buffer zero e bus flottante, supporto LBA mancante, modello vuoto, divisione dei registri LBA28 e limiti).
- `gemini-framebuffer`: 17 test (7 del driver: configurazioni, packing RGB/BGR, clipping, bounds, glifi, non ASCII; 10 del `TextGrid`: stili, wrap a fine colonna, newline con scroll, `scroll_up`, backspace senza cancellare il prompt, tab, caratteri non stampabili, `clear`, griglia 0x0, `set_cursor` con clamping).
- `gemini-fs`: 17 test su un disco in memoria: format e info (disco non formattato rifiutato, geometria, root, statistiche), dimensione minima e limite a 4096 blocchi, scrittura/lettura/elenco con buffer piccolo, sovrascrittura e rilascio blocchi, limite 4096 byte e spazio esaurito senza perdite, directory e path annidati, nomi/path non validi e operazioni su root, rimozione di file e directory vuote con conteggio blocchi, permessi file e conservazione del modo dopo sovrascrittura, permessi directory (lettura, scrittura, attraversamento), permessi di root, persistenza dopo rimontaggio con permessi, superblocco non formattato/corrotto/troncato, puntatori di blocco corrotti, stringhe di modo, limite inode e riuso, tombstone e directory su più blocchi.
- `gemini-keyboard`: 7 test (lettere/cifre/simboli, Shift, Caps Lock, tasti estesi con frecce/Home/End/Delete e keypad Enter, codici estesi sconosciuti ignorati, codici sconosciuti, byte di configurazione controller).
- `gemini-memory`: 16 test (6 memory map, 7 PMM bitmap, 3 indici page table e indirizzi canonici).
- `gemini-pit`: 3 test (divisori standard, frequenze fuori range, frequenza reale).
- `gemini-serial`: 3 test (divisori di baud, baud non validi, CRLF).
- `gemini-shell`: 15 test (ordine cronologia; salto di righe vuote e duplicati consecutivi; scarto della voce più vecchia quando piena; sanificazione/truncamento a 69 caratteri; inserimento al cursore; rifiuto di caratteri non stampabili e limite riga; Backspace/Delete attorno al cursore; navigazione con limiti; Up/Down con ripristino della bozza; uscita dalla cronologia dopo una modifica; `accept` registra e azzera; riga inviata indipendente dall'editor; parsing di comando e argomenti; rifiuto di righe vuote; argomenti opzionali).

### Artefatti della build verificata

```text
artifact: gemini-os-0.4.0-x86_64.iso
version: 0.4.0
target: x86_64 (Limine protocol, base revision 6)
bootloader: Limine 12.12.0
iso_filesystem: ISO 9660 + Rock Ridge + Joliet + El Torito (BIOS/UEFI) + HFS+
size_bytes: 4970496
sha256: 175db8d4d8448dfe67a0857dff99033c1dec338545f3ba932ba906b0b1898f62
built_utc: 2026-12-25T15:50:33Z
```

Kernel ELF (`target/x86_64-unknown-none/release/gemini-kernel`): 180.920 byte, SHA256 `033e6e6e6541780f4ce66745341c296aa64fe5109f0355fa545053da52726419`, ELF64 `ET_EXEC`, macchina AMD x86-64, entry `0xffffffff8000442e`, 4 segmenti `PT_LOAD`.

Immagine disco vuota (`./scripts/make-disk.sh`):

```text
artifact: gemini-disk-0.4.0.img
version: 0.4.0
format: raw disk image (attached as ATA primary master)
geometry: 1048576 bytes (2048 sectors of 512 bytes, 1024 KiB)
filesystem: none (blank; run 'format' in the GEMINI-OS terminal, GemFS v1)
size_bytes: 1048576
sha256: 30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58
created_utc: 2026-12-25T15:40:09Z
```

La ISO non è riproducibile bit per bit: ogni build genera nuovi timestamp e quindi un nuovo SHA256. I valori sopra sono quelli della build su cui sono stati eseguiti i test 6-10. Il disco di test usato dai test 6 e 7 è un'immagine separata da 1 MiB ricreata da zero a ogni esecuzione (`build/gemini-test-disk-bios.img` e `build/gemini-test-disk-uefi.img`).

### Log seriale — QEMU BIOS, boot A (`build/logs/qemu-boot.log`, estratto)

Boot (la memoria utilizzabile può variare di 1 MiB tra un avvio e l'altro; questo è il valore osservato in questa esecuzione):

```text
[gemini] Serial COM1: 16550 UART, 115200 8N1, loopback passed
[gemini] Limine handoff: Limine 12.12.0, protocol base revision 6
[gemini] Kernel cmdline: gemini.mode=terminal
[gemini] Firmware: x86 BIOS
[gemini] Framebuffer: 1280x800, pitch 5120, 32 bpp RGB
[gemini] HHDM: direct map offset 0xffff800000000000
[gemini] Memory map: 17 regions, 253 MiB usable in 3 ranges
[gemini] CPU: GDT loaded (CS=0x8), TSS active (TR=0x18)
[gemini] CPU: IDT loaded (256 vectors, limit 4095)
[gemini] PIC: 8259 remapped to vectors 32-47
[gemini] PMM: bitmap, 64984 of 65352 frames free (253 MiB)
[gemini] Paging: 64 pages mapped at 0xffffff0000000000 (own PT)
[gemini] Heap: 256 KiB free-list, Vec/Box self-test OK (sum 5050, leaked 0 B)
[gemini] APIC: LINT0 ExtINT unmasked (0x00008700) for PIC pass-through
[gemini] Timer: PIT channel 0 at 100 Hz armed (divisor 11932)
[gemini] Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok
[gemini] Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)
[gemini] Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel
[gemini] Timer: tick self-test passed (10 IRQ0 ticks)
[gemini] Terminal: line editor ready (max 69 chars, history 16 entries)
[gemini] Kernel: GEMINI-OS 0.4.0 x86_64, interrupts active
GEMINI-OS:BOOT_OK version=0.4.0 arch=x86_64 mode=terminal
```

Prima la sequenza 0.3 invariata (tastiera, `help`, `mem`, `echo alpha beta`, `ticks`, `uptime`, `version`, cronologia con 8 voci, `clear`). Poi i comandi filesystem sul disco vuoto:

```text
[gemini] Console input: "disk"
[terminal] ATA PIO primary master: QEMU HARDDISK, 2048 sectors (1024 KiB)
[terminal] GemFS: not formatted (use 'format')
[gemini] Console input: "ls"
[terminal] ls: /: filesystem not formatted
[gemini] Console input: "format"
[terminal] GemFS: formatted, v1, 2048 blocks (1024 KiB), 2030 data blocks, 64 inodes
[gemini] Console input: "format"
[terminal] GemFS: already formatted; use 'format force' to erase it
[gemini] Console input: "disk"
[terminal] ATA PIO primary master: QEMU HARDDISK, 2048 sectors (1024 KiB)
[terminal] GemFS v1: 2048 blocks (1024 KiB), 2030/2030 blocks free, 63/64 inodes free
[gemini] Console input: "mkdir docs"
[terminal] Created directory docs
[gemini] Console input: "mkdir empty"
[terminal] Created directory empty
[gemini] Console input: "write docs/note.txt hello gemini os"
[terminal] Wrote 15 bytes to docs/note.txt
[gemini] Console input: "chmod 400 docs/note.txt"
[terminal] Changed mode of docs/note.txt to 400
[gemini] Console input: "write docs/note.txt blocked"
[terminal] write: docs/note.txt: permission denied
[gemini] Console input: "cat docs/note.txt"
[terminal] hello gemini os
[gemini] Console input: "ls docs"
[terminal] ls docs: 1 entries
[terminal]   -r--------    15 note.txt
[gemini] Console input: "rmdir docs"
[terminal] rmdir: docs: directory not empty
[gemini] Console input: "rmdir empty"
[terminal] Removed directory empty
[gemini] Console input: "rm missing.txt"
[terminal] rm: missing.txt: not found
[gemini] Console input: "cat docs"
[terminal] cat: docs: is a directory
[gemini] Console input: "write locked.txt secret data"
[terminal] Wrote 11 bytes to locked.txt
[gemini] Console input: "chmod 000 locked.txt"
[terminal] Changed mode of locked.txt to 000
[gemini] Console input: "cat locked.txt"
[terminal] cat: locked.txt: permission denied
[gemini] Console input: "write tmp.txt temporary"
[terminal] Wrote 9 bytes to tmp.txt
[gemini] Console input: "rm tmp.txt"
[terminal] Removed file tmp.txt
[gemini] Console input: "chmod 600 locked.txt"
[terminal] Changed mode of locked.txt to 600
[gemini] Console input: "cat locked.txt"
[terminal] secret data
[gemini] Console input: "ls /"
[terminal] ls /: 2 entries
[terminal]   drwxr-xr-x    32 docs/
[terminal]   -rw-------    11 locked.txt
[gemini] Console input: "disk"
[terminal] GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free
```

Note sui numeri reali: la creazione di `docs` non occupa blocchi dati finché la directory è vuota; la prima voce in una directory (`docs/note.txt`, `locked.txt`) alloca un blocco da 512 byte per le voci. Per questo i blocchi usati sono 4 (blocco della root, blocco di `docs`, `note.txt`, `locked.txt`): 2030 − 4 = 2026 liberi. Gli inode usati sono 4 su 64 (root, `docs`, `note.txt`, `locked.txt`): 60 liberi. La dimensione mostrata per una directory è il segnaposto più alto delle voci (32 byte per voce): `docs/` mostra `32`. Dopo `clear`, il test ripete `disk`, `ls /`, `ls docs`, `cat docs/note.txt` per lo screenshot; poi 30 Invio e `ticks` finale (scrolling e terminale reattivo).

### Log seriale — QEMU BIOS, boot B (`build/logs/qemu-boot-reboot.log`, estratto)

Nuovo processo QEMU, stesso disco, nessun `format`:

```text
[gemini] Kernel cmdline: gemini.mode=terminal
[gemini] Firmware: x86 BIOS
[gemini] Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)
[gemini] Kernel: GEMINI-OS 0.4.0 x86_64, interrupts active
GEMINI-OS:BOOT_OK version=0.4.0 arch=x86_64 mode=terminal
[gemini] Console input: "disk"
[terminal] ATA PIO primary master: QEMU HARDDISK, 2048 sectors (1024 KiB)
[terminal] GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free
[gemini] Console input: "ls /"
[terminal] ls /: 2 entries
[terminal]   drwxr-xr-x    32 docs/
[terminal]   -rw-------    11 locked.txt
[gemini] Console input: "ls docs"
[terminal] ls docs: 1 entries
[terminal]   -r--------    15 note.txt
[gemini] Console input: "cat docs/note.txt"
[terminal] hello gemini os
[gemini] Console input: "cat locked.txt"
[terminal] secret data
[gemini] Console input: "write docs/note.txt changed"
[terminal] write: docs/note.txt: permission denied
[gemini] Console input: "rmdir docs"
[terminal] rmdir: docs: directory not empty
[gemini] Console input: "write reboot.txt persisted after reboot"
[terminal] Wrote 22 bytes to reboot.txt
[gemini] Console input: "cat reboot.txt"
[terminal] persisted after reboot
[gemini] Console input: "disk"
[terminal] GemFS v1: 2048 blocks (1024 KiB), 2025/2030 blocks free, 59/64 inodes free
```

Il boot B dimostra la persistenza reale su disco: contenuto dei file, directory, permessi (`0400` su `docs/note.txt`, `0600` su `locked.txt`), rifiuto di scrittura per permesso, directory non vuota e contatori dei blocchi/inode. Dopo il riavvio una nuova scrittura (`reboot.txt`, 22 byte) riesce e i contatori scendono a 2025 blocchi e 59 inode liberi.

### Log seriale — QEMU UEFI (`build/logs/qemu-boot-uefi.log` e `-reboot.log`, righe chiave)

```text
[gemini] Firmware: EFI64
[gemini] Memory map: 33 regions, 466 MiB usable in 9 ranges
[gemini] PMM: bitmap, 119304 of 130679 frames free (466 MiB)
[gemini] APIC: LINT0 ExtINT unmasked (0x00000700) for PIC pass-through
[gemini] Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)
[gemini] Kernel: GEMINI-OS 0.4.0 x86_64, interrupts active
GEMINI-OS:BOOT_OK version=0.4.0 arch=x86_64 mode=terminal
[terminal] GemFS: not formatted (use 'format')
[terminal] GemFS: formatted, v1, 2048 blocks (1024 KiB), 2030 data blocks, 64 inodes
[terminal] GemFS: already formatted; use 'format force' to erase it
[terminal] GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free
[terminal] GemFS v1: 2048 blocks (1024 KiB), 2025/2030 blocks free, 59/64 inodes free
[terminal] persisted after reboot
```

Anche in UEFI il test esegue due avvii con lo stesso disco e supera 92 controlli + tastiera + terminale + filesystem + persistenza. Il test UEFI usa `-machine pc` con OVMF (pflash) e disco IDE primary master.

### Controlli automatici (uguali per BIOS e UEFI, 92 voci)

**Boot A (log A):** `GEMINI-OS:BOOT_OK version=0.4.0 arch=x86_64 mode=terminal`, handoff Limine con base revision 6, cmdline `gemini.mode=terminal`, firmware atteso, loopback COM1, framebuffer 32 bpp RGB, HHDM, memory map con MiB utilizzabili, GDT/TSS (`CS=0x8`, `TR=0x18`), IDT, rimappatura PIC, pass-through APIC LINT0, PMM, paging 64 pagine a `0xffffff0000000000`, heap con self-test 5050/0 B, PIT 100 Hz (divisore 11932), tastiera PS/2 attiva con ACK, riga `Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)`, `#BP` con `iretq`, self-test 10 tick, `Terminal: line editor ready (max 69 chars, history 16 entries)`, kernel 0.4.0 con interrupt attivi; input `gemini` con messaggio di comando sconosciuto; `help` (prima riga, due righe filesystem, riga di editing), `mem`, `echo alpha beta`, `ticks`, `uptime`, `version` con `GEMINI-OS 0.4.0 (x86_64, bare-metal, no_std)`, `History: 8 entries (oldest first)` e voce `4  echo alpha beta`, `clear` con `Screen cleared.`; filesystem: `Disk` nel comando `disk`, `GemFS: not formatted (use 'format')`, `ls: /: filesystem not formatted`, `GemFS: formatted, v1, 2048 blocks (1024 KiB), 2030 data blocks, 64 inodes`, rifiuto del secondo `format`, contatori `2030/2030` e `63/64`, `Created directory docs`, `Created directory empty`, `Wrote 15 bytes to docs/note.txt`, `Changed mode of docs/note.txt to 400`, `write: docs/note.txt: permission denied`, `hello gemini os`, `ls docs: 1 entries`, `-r--------    15 note.txt`, `rmdir: docs: directory not empty`, `Removed directory empty`, `rm: missing.txt: not found`, `cat: docs: is a directory`, `Wrote 11 bytes to locked.txt`, `Changed mode of locked.txt to 000`, `cat: locked.txt: permission denied`, `Wrote 9 bytes to tmp.txt`, `Removed file tmp.txt`, `Changed mode of locked.txt to 600`, `secret data`, `ls /: 2 entries`, `drwxr-xr-x    32 docs/`, `-rw-------    11 locked.txt`, contatori `2026/2030` e `60/64`.

**Boot B (log B):** `BOOT_OK` 0.4.0, firmware atteso, contatori `2026/2030` e `60/64`, `ls /: 2 entries`, `drwxr-xr-x    32 docs/`, `-rw-------    11 locked.txt`, `ls docs: 1 entries`, `-r--------    15 note.txt`, `hello gemini os`, `secret data`, `write: docs/note.txt: permission denied`, `rmdir: docs: directory not empty`, `Wrote 22 bytes to reboot.txt`, `persisted after reboot`, contatori `2025/2030` e `59/64`.

**Assenze in entrambi i log:** `GEMINI-OS:PANIC`, `GEMINI-OS:BOOT_FAIL`, `WARN:`, `loopback FAILED`. Il test verifica inoltre i flag `boot_a_ok`, `boot_b_ok`, `keyboard_ok`, `edit_ok`, `nav_ok`, `commands_ok`, `history_ok`, `clear_ok`, `fs_ok`, `perm_ok`, `scroll_ok`, `persist_ok`.

### Sequenza di input nel test QEMU

Il test avvia QEMU con `-monitor telnet:127.0.0.1:<porta>,server=on,wait=off` (porta casuale; `QEMU_MONITOR_PORT` per forzarla) e invia comandi `sendkey` tramite `/dev/tcp` di bash. Il disco di test viene ricreato vuoto con `truncate -s 1048576`.

**Boot A:**

1. attende `GEMINI-OS:BOOT_OK`;
2. `g e m i n i x`, `backspace`, `ret` → `Console input: "gemini"` e comando sconosciuto;
3. `h l p`, `left`, `left`, `e`, `ret` → `help` (freccia sinistra e inserimento in mezzo);
4. `e l p`, `home`, `h`, `end`, `ret` → di nuovo `help` (Home, End);
5. `mem`, `echo alpha beta`, `ticks`, `uptime`, `version` + Invio → output reali nel log;
6. `up`, `ret` → riesegue `version`; poi `up`, `up`, `down`, `down`, `history`, `ret` → elenco di 8 voci;
7. `clear` + Invio; poi `help`, `mem`, `uptime` sulla schermata pulita;
8. filesystem: `disk`, `ls`, `format`, `format` (rifiutato), `disk`, `mkdir docs`, `mkdir empty`, `write docs/note.txt hello gemini os`, `chmod 400 docs/note.txt`, `write docs/note.txt blocked`, `cat docs/note.txt`, `ls docs`, `rmdir docs`, `rmdir empty`, `rm missing.txt`, `cat docs`, `write locked.txt secret data`, `chmod 000 locked.txt`, `cat locked.txt`, `write tmp.txt temporary`, `rm tmp.txt`, `chmod 600 locked.txt`, `cat locked.txt`, `ls /`, `disk`;
9. `clear`; poi `disk`, `ls /`, `ls docs`, `cat docs/note.txt`; se `GEMINI_SCREENSHOT` è impostato esegue `screendump`;
10. 30 `ret` (30 righe vuote oltre le 45 righe della griglia) e poi `ticks` + Invio → seconda riga `Ticks:` (scrolling e terminale ancora reattivo).

**Boot B (nuovo processo QEMU, stesso disco, nessun `format`):**

1. attende `GEMINI-OS:BOOT_OK`;
2. `disk`, `ls /`, `ls docs`, `cat docs/note.txt`, `cat locked.txt`, `write docs/note.txt changed` (deve fallire), `rmdir docs` (deve fallire), `write reboot.txt persisted after reboot`, `cat reboot.txt`, `disk`.

Nota: la freccia destra e Delete sono coperte dai test host (decoder PS/2 e `LineEditor`), ma non dalla sequenza QEMU. Il tasto Invio del tastierino e gli altri simboli sono coperti dai test host del decoder.

### Schermata del terminale

`screendump` QEMU (BIOS, 1280x800, `-vga std`) → `build/screen-0.4.ppm` → `docs/images/terminal-0.4.0.png` (13.278 byte, SHA256 `1430a2d7c66a5f295a7f9826c992941997ff4091dc516169266ffc043bb2e3e9`). Ispezionata visivamente: header `GEMINI-OS v0.4.0` con logo e etichetta `TERMINAL | x86_64`, banner `GEMINI-OS terminal - type 'help' for commands`, output di `disk` (`ATA PIO primary master: QEMU HARDDISK, 2048 sectors (1024 KiB)` e `GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free`), `ls /` (`docs/` con `drwxr-xr-x`, `locked.txt` con `-rw-------`), `ls docs` (`note.txt` con `-r--------`), `cat docs/note.txt` (`hello gemini os`), prompt `gemini> ` con cursore lime, footer `Milestone 0.4 | terminal | GemFS v1 | ATA PIO | PIT 100 Hz | PS/2 IRQ1`. Tutte le righe stanno nella griglia 78x45 senza andare a capo. Non è un desktop e non contiene dati inventati.

### `run-qemu.sh` (headless)

Eseguito con `timeout 8 ./scripts/run-qemu.sh` in assenza di display: lo script ha allegato `build/gemini-disk-0.4.0.img` come primary master e il log ha mostrato `[gemini] Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)` e `GEMINI-OS:BOOT_OK version=0.4.0 arch=x86_64 mode=terminal`; uscita 124 (timeout richiesto, il kernel resta nel loop interattivo). La modalità con finestra grafica non è stata provata (nessun display nell'ambiente). Dopo l'esecuzione l'immagine disco è rimasta vuota (SHA256 invariato).

## Problemi incontrati e risolti durante lo sviluppo

1. **Test ATA con esadecimale sbagliato.** Il test dei registri LBA28 usava `0x0ABC_DEF` aspettandosi `drive = 0xEA`; quel valore è in realtà `0x00AB_CDEF` (6 cifre esadecimali significative), quindi il nibble alto è 0 e `drive` è `0xE0`. Corretto il caso di prova in `0x0A_BC_DE_F0` con attese `0xEA`, `0xF0`, `0xDE`, `0xBC`.
2. **Clippy: test prima di altri item.** In `drivers/ata-pio/src/lib.rs` il modulo `tests` era prima di `AtaDrive`: spostato in `drivers/ata-pio/src/tests.rs` con `#[cfg(test)] mod tests;`. In `gemini-fs`, Clippy ha richiesto `*b"rwxrwxrwx"` e `(MIN_BLOCKS..=MAX_BLOCKS).contains(&block_count)`.
3. **Conteggio blocchi liberi nei test GemFS.** I primi test si aspettavano che il primo file occupasse solo i propri blocchi; in realtà la voce nella directory root alloca anche il primo blocco della directory (512 byte). Attese corrette (per esempio `free0 - 3` per un file da 1024 byte nella root vuota) e verificato che non ci siano perdite dopo scritture fallite.
4. **Dimensione delle directory.** Il test QEMU si aspettava `0` come dimensione di `docs/`; GemFS memorizza in `size` il segnaposto più alto delle voci (32 byte per voce), quindi `ls /` mostra `32 docs/`. Corretta l'attesa del test (comportamento documentato), non il filesystem.
5. **Script QEMU senza CD-ROM.** La prima versione riscritta dello script ometteva `-cdrom "$ISO" -boot d`: QEMU partiva dal disco vuoto e il log seriale restava vuoto. Aggiunti i due argomenti alla base di `QEMU_ARGS`.
6. **Righe troppo lunghe nella console 78x45.** La riga di stato GemFS andava a capo a metà parola nello screenshot. Output compatto (`GemFS v1: ... 2026/2030 blocks free, 60/64 inodes free`), messaggio `already formatted` più corto e `help` diviso in due righe filesystem; aggiornati i controlli del test e rigenerato screenshot.

## Non eseguito (nessuna dichiarazione di riuscita)

- **VirtualBox**: non installato nell'ambiente; nessun avvio della ISO in VirtualBox (BIOS o UEFI), nessuna prova della ISO con disco VirtualBox.
- **Hardware x86_64 reale**: nessuna prova su PC fisico, nessun disco ATA reale (solo disco IDE emulato da QEMU su `-machine pc`).
- **Raspberry Pi 1 / ARMv6**: non implementato; nessun kernel ARMv6, nessuna immagine microSD, nessun test su hardware o emulazione ARM.
- **Freccia destra e Delete in QEMU**: decodifica ed editing coperti solo dai test host, non dalla sequenza `sendkey`.
- **`format force`**: il rifiuto di `format` su disco formattato è testato in QEMU; l'azzeramento con `format force` è coperto solo indirettamente dai test host di `GemFS::format` (nuova formattazione su disco già usato), non da un comando nel test QEMU.
- **Casi limite del terminale filesystem**: `ls` su directory vuota, `chmod` con modo non valido o mancante, `mkdir` con path profondi, `rmdir` con successo su una directory, `rm` di una directory, errori `name too long`, `invalid name or path`, `path too deep`, `no space left on device`, `file too large`, superblock corrotto e disco pieno non sono forzati nel test QEMU; i casi corrispondenti sono coperti dai test host di `gemini-fs` dove applicabile.
- **ATA**: IRQ14, DMA, LBA48, ATAPI/CD-ROM, dischi slave/secondari e più dischi non sono implementati né testati; nessuna prova su controller IDE/SATA/AHCI reali.
- **Persistenza anomala**: nessun test di spegnimento durante una scrittura, crash o corruzione indotta sul disco reale (i test host coprono superblocco e puntatori di blocco corrotti in memoria); GemFS non ha journal.
- **Esecuzione di programmi esterni, quoting, pipe, redirezione**: non implementati; il terminale esegue solo i comandi built-in.
- **Panic handler ed eccezioni fatali**: la schermata e il marker `GEMINI-OS:PANIC` sono compilati, ma nessun test automatico provoca un'eccezione fatale o un panico; solo `int3` (`#BP`) è esercitato.
- **NMI e double fault con stack IST**: configurati in GDT/TSS ma non provocati.
- **APIC timer, IPI, IOAPIC, SMP**: non implementati (si usa PIC + PIT).
- **Layout tastiera diverso da US** e **tastiere USB HID**: non supportati.
- **GitHub Actions**: il workflow `.github/workflows/ci.yml` è aggiornato ma non è stato eseguito su GitHub durante questa sessione; gli stessi comandi sono stati eseguiti localmente come sopra.
- **KVM**: QEMU ha girato senza accelerazione KVM; non è stata misurata la velocità del boot né del disco.
- **Finestra grafica di `run-qemu.sh`**: nessun display nell'ambiente.

## Riproduzione

```bash
# prerequisiti: Rust (rustup), qemu-system-x86, xorriso, build-essential, curl, ovmf
cargo fmt --all -- --check
cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings
cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings
cargo test --workspace --exclude gemini-kernel --locked
./scripts/build-iso.sh
./scripts/make-disk.sh
./tests/boot_qemu.sh
./tests/boot_qemu.sh uefi
GEMINI_SCREENSHOT=build/screen-0.4.ppm ./tests/boot_qemu.sh   # screenshot opzionale
ffmpeg -y -i build/screen-0.4.ppm docs/images/terminal-0.4.0.png
```

I log completi e i manifest sono prodotti in `build/` (non versionato): `build/logs/qemu-boot.log`, `build/logs/qemu-boot-reboot.log`, `build/logs/qemu-boot-uefi.log`, `build/logs/qemu-boot-uefi-reboot.log`. Il test richiede `bash` con `/dev/tcp` (supportato da bash su Ubuntu) e una porta TCP locale libera per il monitor QEMU.
