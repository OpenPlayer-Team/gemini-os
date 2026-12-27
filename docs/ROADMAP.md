# Roadmap

La roadmap seguente è quella richiesta per GEMINI-OS. Un milestone è "completato" solo quando i suoi test previsti sono eseguiti e documentati in [TESTING.md](TESTING.md) e [COMPATIBILITY.md](COMPATIBILITY.md). La 1.0 arriva solo dopo tutti i milestone e i test.

| Milestone | Obiettivo | Stato |
|---|---|---|
| **0.1** | Kernel x86_64 con boot verificato in QEMU e VirtualBox | **Completato in QEMU (BIOS e UEFI)**; VirtualBox **non verificato**; hardware reale non verificato |
| **0.2** | Memoria (allocatore, PMM/paging), GDT/IDT, interrupt, timer, seriale, framebuffer, tastiera | **Completato in QEMU (BIOS e UEFI)**; VirtualBox e hardware reale **non verificati** |
| **0.3** | Terminale e input (terminale interattivo, driver tastiera, modalità terminale) | **Completato in QEMU (BIOS e UEFI)**; VirtualBox e hardware reale **non verificati** |
| **0.4** | Filesystem e storage (driver disco, filesystem, permessi, test) | **Completato in QEMU (BIOS e UEFI)**; VirtualBox e hardware reale **non verificati** |
| **0.5** | Networking e servizi (stack TCP/IP, configurazione, servizi, firewall) | **Completato in QEMU (BIOS e UEFI)**; VirtualBox, NIC reale e hardware reale **non verificati** |
| **0.6** | Assistente AI: servizio userspace separato, Ollama e Gemini, provider selector, streaming, cronologia, segreti protetti | **In corso: 0.6-A1 e 0.6-A2 fatti e verificati in QEMU BIOS/UEFI** (processi Ring 3, scheduler preemptivo, ELF loader, syscall `int 0x80`, canali capacità, supervisore, `ai-service` avviato come ELF separato, `ipc status`/`echo` end-to-end, 143 controlli + test host); mancano rete per processi, TLS, HTTP/JSON e servizio AI vero |
| **0.7** | Desktop grafico moderno: tema scuro, lime/viola, finestre, taskbar, terminale, file manager, impostazioni, monitor di sistema, AI Assistant; UI leggera per hardware limitato | **Implementato (desktop «Liquid Glass»)** e verificato in QEMU BIOS: 30 screenshot (app, overlay, finestre sovrapposte, move/resize, riduzione effetti, mouse), vetro sfuocato reale, WM a più finestre, mouse PS/2 (cursore, click, trascinamento, ridimensionamento), statistiche misurate; VirtualBox e hardware reale non verificati. UEFI QEMU stabile solo con timeout estesi |
| **0.8** | Porting ARMv6 Raspberry Pi 1 Model B/B+: kernel ARM1176JZF-S/ARMv6ZK, immagine microSD `.img`, test | Pianificato — solo analisi in [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md) |
| **0.9** | Installer e immagini distribuite (ISO, disco virtuale, microSD) con checksum | Pianificato — non implementato |
| **1.0** | Release stabile solo dopo tutti i test previsti | Non raggiunto |

## Dettaglio 0.6 (in corso: 0.6-A1 fatto)

- Progettazione completa in [AI_SERVICE_DESIGN.md](AI_SERVICE_DESIGN.md): architettura, prerequisiti reali mancanti, fasi 0.6-A (piattaforma), 0.6-B (servizio), 0.6-C (verifica), criteri di accettazione, rischi e limiti dichiarati.
- **0.6-A1 fatto e verificato in QEMU BIOS/UEFI (135 controlli, 123 test host, 25 dicembre 2026)**: task kernel e processi Ring 3 con PML4 proprio, stack utente da 32 KiB con guard page, stack kernel da 16 KiB e `TSS.rsp0`, NX globale (EFER.NXE), GDT con selettori utente (`USER_CS=0x2B`, `USER_DS=0x33`), scheduler round-robin preemptivo (quantum 20 ms) tramite salvataggio del frame IRQ0, ELF64 loader per `ET_EXEC` da modulo Limine, syscall `int 0x80` (`exit`, `write`, `getpid`, `yield`) con validazione dei puntatori, fault in Ring 3 isolati al processo. Crate `gemini-abi` (11 test host); servizi di test `services/user-selftest/` (`user-selftest`: `hello from ring 3`, `exit 42`; `user-fault`: #PF volontario) caricati come moduli Limine separati. Dettagli e log in [TESTING.md](TESTING.md) e [COMPATIBILITY.md](COMPATIBILITY.md).
- Ancora mancanti in 0.6: rete per processi (socket API e TCP robusto), HTTP/1.1 con chunked/streaming, JSON parser, TLS 1.3 con verifica certificati, CSPRNG, RTC UTC, bundle CA, servizio `services/ai-service/` vero (provider selector Ollama/Gemini, streaming, cronologia, consenso, segreti), test con CA e server mock. GemFS v1 (file 4 KiB) basta solo per configurazione minima e cronologia ridotta. **Fatto:** IPC/capability e supervisore (canali con handle, `ai-service` avviato come ELF separato, attesa bloccante, `ipc status`/`echo` end-to-end).

## Dettaglio 0.7 (implementato: desktop «Liquid Glass»)

- **Compositing vetro reale** (`kernel/src/desktop/wallpaper.rs`, `glass.rs`): wallpaper aurora generato all'avvio in fixed-point intero, sfocato davvero a un quarto di risoluzione (box blur separabile a due passate) e ricampionato bilinearmente in due cache native (`WALL`, `BLUR`). Ogni pannello di vetro mescola il backdrop sfocato con tinta (opacità 50–90%), sheen superiore, bordo speculare e ombra morbida; le cornici sono anti-aliasate. I frame sono composti in un back buffer RAM e presentati in un'unica copia (doppio buffering). Tutte le primitive per-pixel sono state riscritte in aritmetica intera/fixed-point perché in QEMU TCG il floating point è interpretato in software ed è molto lento.
- **Window manager** (`kernel/src/desktop/wm.rs`): fino a 5 finestre sovrapposte con z-order, focus, transizioni animate di apertura/chiusura/minimizzazione/massimizzazione/ripristino, modalità spostamento (`W`) e ridimensionamento (`R`) da tastiera, barra titolo con icona, sottotitolo, chip di stato e controlli minimizza/massimizza/chiudi.
- **Chrome e overlay** (`kernel/src/desktop/panels.rs`, `state.rs`): barra superiore con orologio/data RTC, chip modalità, chip FPS, pulsanti impostazioni rapide/notifiche; dock inferiore con icone vettoriali, indicatori di app aperte e tooltip; toast scorrevoli; launcher app (`SPACE`), impostazioni rapide (`Q`), centro notifiche (`N`), calendario RTC (`C`), dialogo About (`I`).
- **Mouse PS/2** (`drivers/mouse-ps2` `gemini-mouse`, `kernel/src/input.rs`, `kernel/src/desktop/{panels,wm,apps,state}.rs`): porta ausiliaria i8042 e IRQ12, decoder dei pacchetti a 3 byte, cursore freccia visibile, click per focus e pulsanti (controlli delle finestre, dock, barra superiore, launcher, impostazioni rapide, notifiche, About, righe di Settings, tab del monitor, righe di Files, tile della Dashboard), trascinamento della barra del titolo per spostare e del grip in basso a destra per ridimensionare; 6 test host del decoder.
- **App e componenti** (`kernel/src/desktop/apps.rs`, `ui.rs`, `design.rs`): Dashboard, Files (GemFS reale), System Monitor (tempo frame, FPS, carico CPU, grafico storico, memoria, kernel, rete, storage — dati misurati reali), Settings interattive (accento, opacità vetro, effetti ridotti, chip FPS, orologio 24h, non disturbare, About), AI Assistant (fatti reali del servizio Ring 3 e checklist; backend provider non attivo). Il terminale non è un'app del desktop (niente dock, launcher o voce Settings): il tasto `T` lascia il desktop e avvia il terminale testuale. Componenti riutilizzabili: card, bottoni, tab, toggle, slider, chip, keycap, tooltip, spinner, progress, badge, campi input, banner di errore.
- **Effetti ridotti**: modalità da impostazioni rapide o Settings che disattiva blur, ombre e animazioni e usa pannelli piatti opachi; impostazioni solo in memoria (nessun file utente toccato).
- **Test e misurazioni** (`tests/desktop_qemu.py`): **QEMU BIOS PASSED**, 30 screenshot reali del framebuffer, 78 marker `DESKTOP_FRAME`, 16 eventi `DESKTOP_MOUSE`, 5 superfici app, tab del monitor, 5 overlay, massimizza/chiudi/sovrapposizione/minimizza, move e resize, click e trascinamento del mouse (sposta e ridimensiona la finestra Settings), effetti ridotti attivati e verificati (`mode=reduced`), ritorno al terminale (`DESKTOP_EXIT` → `BOOT_OK mode=terminal`) e `DESKTOP_STATS`. Misure in QEMU TCG senza KVM: init wallpaper+cache blur ~206 ms; frame tipico ~90–115 ms con una finestra (profilo frame 1: sfondo 3,4 ms, finestre 81 ms di cui vetro 42 ms, ombre 5,6 ms, contenuto 28 ms; barra superiore 14,6 ms; dock 7,9 ms); ~200–320 ms con più finestre sovrapposte o animazioni; sessione di test: 177 frame, media 322 ms, `fps_cap` 3–5. Heap: 0 B allocati; PMM 127.060 frame liberi su 131.072 (~16 MB usati con cache e back buffer).
- **Non verificato:** VirtualBox, hardware reale, UEFI QEMU stabile senza timeout estesi, mouse fisico (testato solo il mouse PS/2 emulato da QEMU), AI reale (backend provider non attivo), persistenza delle impostazioni desktop. Il servizio AI vero resta parte di 0.6-B.
- Correzioni di test/fiabilità introdotte in precedenza: limite di poll ATA 2 M → 20 M (`drivers/ata-pio/src/lib.rs`); `tests/boot_qemu.sh` con timeout boot 120 s e controllo `iretq resumed kernel` tollerante all'interleaving seriale.

## Dettaglio 0.5.0 (fatto)

- Driver Intel e1000 82540EM (`drivers/e1000`, crate `gemini-e1000`, 6 test host; driver kernel in `kernel/src/net/e1000.rs`): scansione PCI (porte `0xCF8`/`0xCFC`, vendor `0x8086`, device `0x100E`, memory space + bus master), BAR0 MMIO da 128 KiB mappato in una finestra uncached dedicata (`0xffffff0020000000`, 32 pagine con PWT+PCD), reset, MAC da RAL/RAH con fallback EEPROM, ring RX da 32 descrittori e TX da 16 con buffer in frame PMM raggiunti via HHDM, interrupt mascherati (`IMC=0xFFFFFFFF`), polling. In QEMU: MAC `52:54:00:12:34:56`, link up.
- Stack IPv4 reale (`crates/gemini-net`, 14 test host): Ethernet II, ARP con cache da 8 voci e risposta alle richieste, IPv4 senza frammentazione, ICMP echo request/reply, UDP, TCP con checksum pseudo-header, DHCP client, DNS A con compressione nomi, firewall a regole (max 8, default allow, prima regola corrispondente).
- Kernel (`kernel/src/net/`): DHCP automatico al boot (`DISCOVER`/`OFFER`/`REQUEST`/`ACK`, lease 86400 s, IP `10.0.2.15/24`, gateway `10.0.2.2`, DNS `10.0.2.3`), configurazione statica con `netconfig`, `ping` ICMP reale verso gateway/nomi, `dns` con risoluzione A, `fetch` HTTP/1.0 su TCP, servizio HTTP/1.0 in-guest sulla porta 8080 con corpo reale (versione, MAC, IP, contatori), firewall in ingresso per la porta 8080 con contatori. `net::poll()` gira nel main loop a ogni tick e nei cicli di attesa dei comandi.
- Comandi del terminale: `net`, `netconfig IP MASK GATEWAY DNS`, `dhcp`, `ping HOST [COUNT]`, `dns NAME`, `fetch HOST PORT PATH`, `fw [block|allow|remove] tcp|udp PORT`; `help` aggiornato (prima riga invariata). Riga di boot `Net: Intel e1000 82540EM, MAC ..., link up` e `Net: DHCP ..., lease 86400 s`.
- Script e test: `scripts/run-qemu.sh` con `-netdev user,id=n0,hostfwd=...` e `-device e1000,netdev=n0,romfile=`; `tests/boot_qemu.sh` con rete utente, server HTTP locale `python3` per `fetch`, `curl` host verso il servizio 8080, test firewall block/allow, `netconfig`/`dhcp` e verifica rete al secondo avvio. BIOS e UEFI: **126 controlli** + tastiera + terminale + filesystem + rete + persistenza.
- 112 test host totali (92 precedenti + 14 `gemini-net` + 6 `gemini-e1000`); screenshot `docs/images/terminal-0.5.0.png`; documentazione, CI e CHANGELOG aggiornati. VirtualBox, NIC reale e hardware reale restano non verificati.

## Dettaglio 0.4.0 (fatto)

- Driver ATA PIO (`drivers/ata-pio`, 6 test host): bus primario `0x1F0`-`0x1F7` + alternate status `0x3F6`, primary master, LBA28, un settore da 512 byte per comando, `IDENTIFY`, lettura, scrittura, `FLUSH CACHE`, polling con limite, IRQ14 disabilitato. In QEMU: `QEMU HARDDISK`, 2048 settori (1 MiB).
- Filesystem originale GemFS v1 (`crates/gemini-fs`, 17 test host): blocchi da 512 byte, superblocco `GEMIFS01`, 64 inode da 128 byte con 8 puntatori diretti (file fino a 4096 byte, directory fino a 128 voci), bitmap dei blocchi dati, nomi fino a 29 caratteri, path fino a 4 componenti, massimo 4096 blocchi (2 MiB), permessi a 9 bit con applicazione dei soli bit del proprietario (uid 0), rollback dei blocchi su errore, controllo di coerenza di superblocco, inode, puntatori e voci.
- Kernel: `disk.rs` (disco statico, `KernelDisk` come `BlockDevice`, interrupt disabilitati durante il PIO), `fs.rs` (`fs::with`), riga di boot `Disk: ATA PIO primary master, ...`.
- Terminale: `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH`; output reale da disco; `format` rifiuta un disco già formattato senza `force`.
- Script `scripts/make-disk.sh` (immagine raw vuota da 1 MiB, `.sha256`, manifest); `scripts/run-qemu.sh` allega il disco come primary master e crea l'immagine se manca.
- Test QEMU BIOS e UEFI a due avvii con lo stesso disco: boot A (sequenza 0.3 + filesystem + permessi + screenshot) e boot B (persistenza di file, directory, permessi, contatori, nuova scrittura); 92 controlli + tastiera + terminale + filesystem + persistenza.
- 92 test host totali; screenshot `docs/images/terminal-0.4.0.png`; documentazione, CI e CHANGELOG aggiornati.

## Dettaglio 0.3.0 (fatto)

- Terminale interattivo nella console framebuffer 78x45 con prompt `gemini> ` e riga modificabile: cursore mobile, inserimento in mezzo alla riga, Backspace, Delete, frecce sinistra/destra, Home, End. Limite riga 69 caratteri (la riga non va a capo).
- Cronologia in memoria da 16 voci: Up/Down per scorrere, bozza ripristinata con Down dopo l'ultima voce, righe vuote e duplicati consecutivi non salvati, voce più vecchia scartata quando piena. Non è persistente.
- Comandi built-in reali: `help`, `mem` (frame PMM e heap), `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`. Comando sconosciuto con messaggio. Output replicato sul seriale con `[terminal]`.
- Decoder PS/2 esteso con frecce, Home, End, Delete; 7 test host.
- Nuovo crate `crates/gemini-shell` con 15 test host; console con `update_input`/`clear_screen`; cursore `TextGrid::set_cursor`.
- Test QEMU BIOS e UEFI: 45 controlli + tastiera + terminale, con editing reale via `sendkey`, comandi reali, cronologia, `clear` e scrolling; screenshot `docs/images/terminal-0.3.0.png`.
- 69 test host totali; documentazione, CI e CHANGELOG aggiornati.

## Dettaglio 0.2.0 (fatto)

- GDT/TSS propri con stack IST per double fault e NMI; IDT con 256 vettori, stub assembly per 32 eccezioni e 16 IRQ, gestore comune, `iretq`; fault controllato `int3` (`#BP`) verificato in QEMU.
- PIC 8259 rimappato (vettori 32..47) con maschere software; pass-through LINT0 ExtINT tramite Local APIC quando l'APIC è attiva; pagina MMIO APIC mappata con page table proprie (uncached).
- PMM a bitmap (fino a 4 GiB, prime 1 MiB riservate) dalla memory map Limine, paging proprio per 64 pagine heap (256 KiB) a `0xffffff0000000000`, heap free-list con `#[global_allocator]` e self-test `Vec`/`Box`.
- PIT canale 0 a 100 Hz, contatore tick su IRQ0, self-test di 10 tick; tastiera PS/2 attiva su IRQ1 (scancode set 1, Shift, Caps Lock, Backspace, Invio) con coda eventi.
- Console testuale framebuffer 78x45 con prompt `gemini> `, echo, Backspace, a capo e scrolling; test QEMU con 31 controlli, input reale via monitor QEMU (tastiera + Backspace + scrolling) su BIOS e UEFI.
- 52 test host; documentazione, CI, screenshot `docs/images/console-0.2.0.png` e CHANGELOG aggiornati.

## Dettaglio 0.1.0 (fatto)

- Kernel Rust bare-metal `no_std` x86_64 con Limine 12.12.0, protocollo base revision 6.
- Seriale COM1 16550 con self-test loopback, framebuffer 32 bpp RGB con boot report reale, riepilogo memory map/HHDM, panic handler.
- ISO ibrida BIOS/UEFI generata dallo script con checksum SHA256 e manifest.
- Test automatico QEMU con timeout e log seriale: BIOS e UEFI superati.
- CI, documentazione e modulo AI/Raspberry Pi solo come progetto (nessuna implementazione finta).

## Prossima attività (0.6, implementazione)

Ordine obbligato (criterio di ingresso della fase successiva: test QEMU BIOS/UEFI verdi e documentati):

1. **0.6-A1 Processi e syscall — FATTO**: scheduler preemptivo, processi Ring 3 con PML4 proprio, ELF64 loader, GDT utente, `TSS.rsp0`, NX/W^X, syscall `int 0x80` con validazione di puntatori; isolamento e fault in Ring 3 verificati in BIOS e UEFI.
2. **0.6-A2 IPC e supervisore**: canali con handle/capability, avvio di `ai-service` come ELF separato, attesa bloccante.
3. **0.6-A3 Rete per processi**: socket API (connect/send/recv/close) sopra lo stack kernel, TCP con più connessioni, MSS, ritrasmissione, congestione minima, buffer 16 KiB, DNS resolve; test con server locale via `10.0.2.2`.
4. **0.6-A4 TLS e fondamenta**: RTC CMOS, CSPRNG, bundle CA, crate TLS 1.3 con verifica catena/hostname/scadenza (candidato `embedded-tls` + `rustls-webpki`, da confermare con spike; alternativa `rustls` no_std quando pronto); test con CA di test e certificati negativi.
5. **0.6-A5 HTTP/1.1 e JSON**: client con chunked, streaming SSE/NDJSON, timeout, limiti; parser JSON; configurazione minima in GemFS.
6. **0.6-B Servizio AI**: `services/ai-service/` con selettore provider, Ollama, Gemini, streaming, cronologia con limiti dichiarati, consenso, segreti in memoria e redazione.
7. **0.6-C Verifica**: mock Ollama HTTP e mock Gemini HTTPS in CI; Ollama reale su rete locale fuori CI; Gemini reale solo manuale con chiave utente; aggiornare test, compatibilità, architettura, sicurezza, CHANGELOG. VirtualBox, hardware reale e Pi 1 restano non verificati.

## Criteri di uscita per ogni milestone

- Codice reale, niente stub o schermate finte.
- Test automatici riproducibili in CI e report aggiornato con output osservato.
- Nessuna dichiarazione di supporto hardware senza prova su hardware o emulazione adeguata.
- Nessun segreto nel repository, nella ISO o nei log.
