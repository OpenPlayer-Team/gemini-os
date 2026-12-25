# Changelog

Tutte le modifiche rilevanti di GEMINI-OS sono registrate in questo file. Il formato segue [Keep a Changelog](https://keepachangelog.com/it/1.1.0/).

## [Unreleased]

### Planned
- 0.4: filesystem e storage
- 0.5: networking e servizi
- 0.6: servizio AI userspace per Ollama e Google Gemini
- 0.7: desktop grafico
- 0.8: port ARMv6 Raspberry Pi 1
- 0.9: installer e immagini distribuite
- 1.0: release stabile solo dopo tutti i test previsti

## [0.3.0] - 2026-12-25

Terzo milestone: terminale interattivo con editor di riga, cronologia in memoria e comandi built-in reali. Verificato in QEMU BIOS e UEFI; VirtualBox e hardware reale restano non verificati.

### Added
- Nuovo crate `crates/gemini-shell` (`no_std`, 15 test host): `LineEditor` con cursore e inserimento in mezzo alla riga, Backspace, Delete, frecce sinistra/destra, Home, End, limite di 69 caratteri; `History` in memoria da 16 voci (salta righe vuote e duplicati consecutivi, scarta la voce più vecchia quando è piena); `SubmittedLine`; `parse_command` che separa nome del comando e argomenti (spazi interni conservati, spazi ai bordi rimossi).
- Decoder PS/2 (`drivers/keyboard-ps2`): nuovi eventi `Delete`, `Left`, `Right`, `Up`, `Down`, `Home`, `End` dagli scancode estesi `E0 53/4B/4D/48/50/47/4F`; i release estesi restano ignorati. 7 test host.
- `TextGrid::set_cursor(row, col)` con clamping ai limiti della griglia; test framebuffer portati a 17.
- Console modificabile (`kernel/src/console_fb.rs`): posizione del prompt memorizzata, `update_input` cancella e riscrive la riga di input e posiziona il cursore al carattere scelto, `end_line`, `print_line`, `clear_screen`. La riga non va a capo (8 celle di prompt + 69 caratteri = 77 su 78 colonne).
- Terminale kernel (`kernel/src/terminal.rs`) con comandi reali: `help`, `mem` (frame PMM liberi/totali e statistica dell'heap), `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`; comando sconosciuto con messaggio e suggerimento `help`. Ogni riga di output è replicata su COM1 con il prefisso `[terminal]`.
- `pmm::stats()` nel kernel; `mem` usa anche `heap::stats()` già esistente.
- Riga di boot `Terminal: line editor ready (max 69 chars, history 16 entries)`; marker `GEMINI-OS:BOOT_OK ... mode=terminal`; cmdline `gemini.mode=terminal` e voce Limine `GEMINI-OS 0.3.0 (x86_64, terminal)`.
- Test QEMU riscritto: 45 controlli sul log seriale, tastiera PS/2 e terminale. Sequenza reale via monitor QEMU: `geminix`+Backspace+Invio (comando sconosciuto `gemini`); `hlp`+Left+Left+`e`+Invio (Left e inserimento → `help`); `elp`+Home+`h`+End+Invio (Home/End → `help`); `mem`, `echo alpha beta`, `ticks`, `uptime`, `version`; Up/Up/Down/Down e `history`; `clear` e nuovi comandi; 30 righe vuote oltre la griglia e `ticks` finale; `GEMINI_SCREENSHOT` per `screendump`.
- Screenshot reale della schermata 0.3.0 in `docs/images/terminal-0.3.0.png`.
- 17 nuovi test host (totale 69: allocatore 8, framebuffer 17, tastiera 7, memoria 16, PIT 3, seriale 3, shell 15).

### Changed
- Versione del workspace portata a 0.3.0; il main loop del kernel usa `LineEditor` e `terminal::execute`; `InputLine` locale rimosso.
- `help` e i messaggi del terminale sono l'unica guida ai comandi; il terminale non esegue programmi esterni, non usa disco e non usa rete.
- Aggiornati CHANGELOG, README IT/EN, roadmap, compatibilità, architettura, build, test, sicurezza, troubleshooting, VirtualBox, note AI/Raspberry Pi e CI.

### Verified
- `cargo fmt --check`, `cargo clippy -D warnings` (host e kernel), 69 test host superati, build kernel + ISO.
- Boot QEMU BIOS e UEFI: 45 controlli, tastiera, editing con Left/Home/End, comandi reali, cronologia, `clear` e scrolling; nessun warning.
- ISO 0.3.0: 4.939.776 byte, SHA256 `8afa919b489bbb705f17b09be53381c149f041b935cb3339d16a182c2ab823cf`; kernel 149.848 byte, entry `0xffffffff80003097`, SHA256 `0faf5a132fbbccc080ded3909d610be2163f0a634a3709deafb73969adf0fbd7`.
- Avvio headless con `scripts/run-qemu.sh` e cattura screenshot da QEMU.

### Not included
- VirtualBox non verificato; hardware x86_64 reale non verificato; CI non osservata su GitHub; nessun supporto o immagine ARMv6/Raspberry Pi 1.
- Nessuno scheduler, userspace/Ring 3, syscall, esecuzione di programmi esterni, filesystem, rete, servizio AI o desktop.
- Cronologia solo in memoria (persa al riavvio); nessun quoting, pipe, redirezione o variabili; nomi dei comandi sensibili alle maiuscole; layout tastiera solo US; nessuna tastiera USB HID.
- Frecce destra e Delete sono coperte dai test host (decoder e editor) ma non dal test QEMU; scrolling con testo lungo e modifica di righe mandate a capo non si applicano (la riga è limitata a 69 caratteri e non va a capo).
- APIC timer/IOAPIC, SMP, NMI e double fault con stack IST configurati ma non esercitati; percorso di panico non forzato in un test automatico.

## [0.2.0] - 2026-12-25

Secondo milestone: memoria gestita dal kernel, interrupt, timer, tastiera PS/2 attiva e console testuale nel framebuffer. Verificato in QEMU BIOS e UEFI; VirtualBox e hardware reale restano non verificati.

### Added
- GDT propria (null, kernel code 64 bit, kernel data, descrittore TSS) e TSS 64 bit con due stack IST per double fault e NMI; caricamento con `lgdt`/far return/`ltr` e verifica di `cs`/`tr` nel boot log (`CS=0x8`, `TR=0x18`).
- IDT propria con 256 vettori: stub assembly in `arch/x86_64/isr.S` (Intel syntax) per eccezioni 0..31 e IRQ 0..15, stub condiviso per i vettori riservati; interrupt gate `0x8E`; salvataggio dei 15 registri generali, allineamento stack SysV, dispatch Rust, `iretq`; verifica con `sidt` e con fault controllato `int3` (`#BP`) che riprende dopo `iretq`.
- Gestore delle eccezioni fatali: qualsiasi eccezione non gestita porta a `GEMINI-OS:PANIC` con vettore, codice errore, RIP, CS e RFLAGS, schermata di panico e halt.
- PIC 8259 rimappato sui vettori 32..47 con maschere mantenute in software; smascheramento di IRQ0 (timer) e IRQ1 (tastiera); EOI.
- Pass-through della PIC attraverso la Local APIC: se l'APIC è attiva, il driver mappa la pagina MMIO dell'APIC con le proprie page table (flag uncached PWT+PCD) e smaschera LINT0 in modalità ExtINT; senza questo passaggio Limine/firmware possono lasciare la PIC pendente ma non consegnata alla CPU.
- Physical memory manager a bitmap (`crates/gemini-memory/src/pmm.rs`, testabile su host): bitmap statica da 128 KiB per fino a 4 GiB di RAM, frame da 4 KiB, prime 1 MiB riservate, regioni `USABLE` della memory map Limine rilasciate, allocazione con hint e riuso dei frame liberati, statistiche.
- Paging proprio per il range heap: nuove page table PML4/PDPT/PD/PT allocate dal PMM e scritte via HHDM, 64 pagine da 4 KiB mappate a `0xffffff0000000000` (slot PML4 510) con verifica di lettura/scrittura tramite alias fisico.
- Heap kernel con allocatore free-list (`crates/gemini-alloc`): header 64 byte, split, coalescing, allineamento arbitrario, validazione dei free, 8 test host; `#[global_allocator]` nel kernel con sezioni critiche a interrupt disabilitati e self-test reale con `Vec`/`Box` (somma 5050, 0 byte trattenuti).
- Timer PIT 8253/8254 canale 0 a 100 Hz (divisore 11932, driver `drivers/pit-8253`), contatore tick atomico su IRQ0, self-test di 10 tick (100 ms nominali).
- Driver tastiera PS/2 (`drivers/keyboard-ps2`): inizializzazione i8042 (IRQ1, traduzione scancode set 2 → set 1, scanning abilitato, ACK), decoder set 1 con Shift, Caps Lock, Enter, Backspace, tastierino esteso; coda eventi fissa riempita da IRQ1 e consumata dal main loop; 6 test host.
- Console testuale framebuffer (`kernel/src/console_fb.rs`) basata su `TextGrid` 78x45 (`drivers/framebuffer/src/text.rs`): prompt `gemini> `, echo dei tasti, Backspace, Invio, a capo automatico e scrolling; rendering con header, footer, cursore e palette scura lime/viola; 9 test host del grid.
- Boot log esteso a 32 righe, con prefissi `[ OK ]`/`[INFO]`/`[WARN]` colorati anche sulla console.
- Test QEMU aggiornato: monitor telnet su localhost per `sendkey`, verifica di 31 voci nel log seriale, iniezione di `geminix` + Backspace + Invio (`Console input: "gemini"`), 30 righe vuote per superare le 45 righe della griglia e input successivo `ok` (scrolling reale), opzione `GEMINI_SCREENSHOT` per `screendump`.
- Screenshot reale della console 0.2.0 in `docs/images/console-0.2.0.png`.
- 36 nuovi test host (totale 52: 8 allocatore, 16 framebuffer di cui 9 grid, 6 tastiera, 16 memoria di cui 7 PMM e 3 indici page table, 3 PIT, 3 seriale).

### Changed
- Versione del workspace portata a 0.2.0; voce di boot `GEMINI-OS 0.2.0 (x86_64, console)`.
- La schermata di boot 0.1 (scheda `BOOT REPORT`) è sostituita dalla console testuale; la schermata di panico resta in `kernel/src/bootui.rs`.
- Il kernel usa `alloc` (con `#[global_allocator]`) e linker script/richieste Limine invariati.
- Aggiornati README, architettura, build, sicurezza, roadmap, matrice di compatibilità, report di test, troubleshooting, VirtualBox, CI e documenti AI/Raspberry Pi (stato invariato: non implementati).

### Verified
- `cargo fmt --check`, `cargo clippy -D warnings` (host e kernel), 52 test host superati, build kernel + ISO.
- Boot QEMU BIOS e UEFI: 31 controlli sul log seriale, tastiera PS/2 con Backspace, scrolling oltre 45 righe; nessun warning.
- ISO 0.2.0: 4.921.344 byte, SHA256 `b2c309cd4d901e807646d5c83e2a49e9dbe5172cce1d19ae5bea8292bfd8b0ac`; kernel 131.408 byte, entry `0xffffffff80002fda`, SHA256 `5df484463caac14c39a4d6393e1a02fecd0bf1a1cf154e627c9e9350adc74e5c`.
- Avvio headless con `scripts/run-qemu.sh` e cattura screenshot da QEMU.

### Not included
- VirtualBox non verificato; hardware x86_64 reale non verificato; nessun supporto o immagine ARMv6/Raspberry Pi 1.
- Nessuno scheduler, userspace/Ring 3, syscall, terminale con comandi (0.3), filesystem, rete, servizio AI o desktop.
- APIC timer/IOAPIC, SMP, NMI e double fault con stack IST configurati ma non esercitati; percorso di panico non forzato in un test automatico.
- Layout tastiera diverso da US; nessun supporto USB HID.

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
