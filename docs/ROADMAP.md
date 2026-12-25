# Roadmap

La roadmap seguente è quella richiesta per GEMINI-OS. Un milestone è "completato" solo quando i suoi test previsti sono eseguiti e documentati in [TESTING.md](TESTING.md) e [COMPATIBILITY.md](COMPATIBILITY.md). La 1.0 arriva solo dopo tutti i milestone e i test.

| Milestone | Obiettivo | Stato |
|---|---|---|
| **0.1** | Kernel x86_64 con boot verificato in QEMU e VirtualBox | **Completato in QEMU (BIOS e UEFI)**; VirtualBox **non verificato**; hardware reale non verificato |
| **0.2** | Memoria (allocatore, PMM/paging), GDT/IDT, interrupt, timer, seriale, framebuffer, tastiera | **Completato in QEMU (BIOS e UEFI)**; VirtualBox e hardware reale **non verificati** |
| **0.3** | Terminale e input (terminale interattivo, driver tastiera, modalità terminale) | **Completato in QEMU (BIOS e UEFI)**; VirtualBox e hardware reale **non verificati** |
| **0.4** | Filesystem e storage (driver disco, filesystem, permessi, test) | **Completato in QEMU (BIOS e UEFI)**; VirtualBox e hardware reale **non verificati** |
| **0.5** | Networking e servizi (stack TCP/IP, configurazione, servizi, firewall) | **Completato in QEMU (BIOS e UEFI)**; VirtualBox, NIC reale e hardware reale **non verificati** |
| **0.6** | Assistente AI: servizio userspace separato, Ollama e Gemini, provider selector, streaming, cronologia, segreti protetti | **In corso**: 0.6-A1 (processi Ring 3, scheduler, ELF loader, syscall), 0.6-A2 (IPC, capability, supervisore) e 0.6-A3 parziale (socket API per processi) fatti e verificati in QEMU BIOS/UEFI; mancano TCP robusto su WAN, TLS, HTTP/JSON e servizio AI |
| **0.7** | Desktop grafico moderno: tema scuro, lime/viola, finestre, taskbar, terminale, file manager, impostazioni, monitor di sistema, AI Assistant; UI leggera per hardware limitato | Pianificato — non implementato |
| **0.8** | Porting ARMv6 Raspberry Pi 1 Model B/B+: kernel ARM1176JZF-S/ARMv6ZK, immagine microSD `.img`, test | Pianificato — solo analisi in [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md) |
| **0.9** | Installer e immagini distribuite (ISO, disco virtuale, microSD) con checksum | Pianificato — non implementato |
| **1.0** | Release stabile solo dopo tutti i test previsti | Non raggiunto |

## Dettaglio 0.6 (in corso: 0.6-A1, 0.6-A2 e 0.6-A3 parziale fatti)

- Progettazione completa in [AI_SERVICE_DESIGN.md](AI_SERVICE_DESIGN.md): architettura, prerequisiti reali mancanti, fasi 0.6-A (piattaforma), 0.6-B (servizio), 0.6-C (verifica), criteri di accettazione, rischi e limiti dichiarati.
- **0.6-A1 fatto e verificato in QEMU BIOS/UEFI** (132 controlli, 25 dicembre 2026): task terminale separato, task utente preemptiti dal timer (quantum 20 ms), cambio contesto via `int 0x81`, GDT con segmenti utente (`USER_CS=0x2B`, `USER_DS=0x33`), `TSS.rsp0`, NX globale, PML4 proprio e stack 32 KiB con guard page per processo, loader ELF64, syscall `int 0x80` (`exit`, `write`, `getpid`, `yield`) con validazione puntatori, fault in Ring 3 isolati al processo. Crate `gemini-abi`, servizio di test `services/user-selftest` caricato come modulo Limine: `hello from ring 3`, exit 42, secondo processo terminato da `#PF` (vector 14) senza panico.
- **0.6-A2 fatto e verificato in QEMU BIOS/UEFI** (139 controlli, 25 dicembre 2026): crate `gemini-ipc` con ring buffer limitato da 8 KiB e messaggi incorniciati (7 test host), canali kernel con due endpoint, handle per processo (massimo 4), chiusura con EOF/`EPIPE`, capacita per processo (`CAP_CONSOLE`, `CAP_IPC`, riservate per rete/filesystem/orologio/random), syscall `ipc_send`, `ipc_recv` bloccante, `ipc_wait` con timeout, stato `Blocked` con risveglio su timer/yield, supervisore kernel che carica il servizio da modulo Limine, crea il canale e concede solo `console+ipc`. Test: il servizio PID 3 si blocca in `recv`, riceve `ping`, risponde `pong`, verifica un timeout di 30 ms ed esce con codice 43.
- **0.6-A3 parziale fatto e verificato in QEMU BIOS/UEFI** (144 controlli, 25 dicembre 2026): syscall socket `net_socket`, `net_connect` (SYN + ritrasmissione con RTO esponenziale + timeout bloccante), `net_send`, `net_recv` (buffer kernel 16 KiB, attesa bloccante, FIN/RST/timeout), `net_close` (FIN), `net_resolve` (IPv4 letterale e DNS A asincrono bloccante), capacita `CAP_NET`. Test Ring 3: PID 3 apre una socket verso `10.0.2.2:39001` (server HTTP host), scarica `/index.html` con HTTP/1.0 e logga `net-selftest: HTTP/1.0 200 OK`.
- Limiti dichiarati di 0.6-A3: un solo socket per processo, nessuna ritrasmissione dei dati (solo SYN), nessun riassemblaggio fuori ordine, nessun controllo di congestione (slow start/AIMD), nessun TIME_WAIT, nessun keep-alive. Restano da fare: TCP robusto su WAN, HTTP/1.1 con chunked/streaming, JSON parser, TLS 1.3 con verifica certificati, CSPRNG, RTC UTC, bundle CA, servizio `services/ai-service/`, test con CA e server mock.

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

1. ~~**0.6-A1 Processi e syscall**~~ **FATTO** (132 controlli QEMU BIOS/UEFI, 112 test host): scheduler preemptivo, Ring 3 con PML4 proprio, ELF64 loader, GDT utente, `TSS.rsp0`, NX, syscall `int 0x80` con validazione puntatori, isolamento e fault in Ring 3.
2. ~~**0.6-A2 IPC e supervisore**~~ **FATTO** (139 controlli QEMU BIOS/UEFI, 119 test host): canali con handle/capability, supervisore kernel, attesa bloccante, timeout; il servizio AI reale arriva in 0.6-B.
3. ~~**0.6-A3 Rete per processi**~~ **PARZIALE** (144 controlli QEMU BIOS/UEFI): socket API `socket/connect/send/recv/close/resolve` con `CAP_NET`, attesa bloccante, buffer 16 KiB, DNS A asincrono, test HTTP reale da Ring 3 via `10.0.2.2:39001`; mancano ritrasmissione dati, riordino, congestione e più socket per processo.
4. **0.6-A4 TLS e fondamenta**: RTC CMOS, CSPRNG, bundle CA, crate TLS 1.3 con verifica catena/hostname/scadenza (candidato `embedded-tls` + `rustls-webpki`, da confermare con spike; alternativa `rustls` no_std quando pronto); test con CA di test e certificati negativi.
5. **0.6-A5 HTTP/1.1 e JSON**: client con chunked, streaming SSE/NDJSON, timeout, limiti; parser JSON; configurazione minima in GemFS.
6. **0.6-B Servizio AI**: `services/ai-service/` con selettore provider, Ollama, Gemini, streaming, cronologia con limiti dichiarati, consenso, segreti in memoria e redazione.
7. **0.6-C Verifica**: mock Ollama HTTP e mock Gemini HTTPS in CI; Ollama reale su rete locale fuori CI; Gemini reale solo manuale con chiave utente; aggiornare test, compatibilità, architettura, sicurezza, CHANGELOG. VirtualBox, hardware reale e Pi 1 restano non verificati.

## Criteri di uscita per ogni milestone

- Codice reale, niente stub o schermate finte.
- Test automatici riproducibili in CI e report aggiornato con output osservato.
- Nessuna dichiarazione di supporto hardware senza prova su hardware o emulazione adeguata.
- Nessun segreto nel repository, nella ISO o nei log.
