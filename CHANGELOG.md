# Changelog

Tutte le modifiche rilevanti di GEMINI-OS sono registrate in questo file. Il formato segue [Keep a Changelog](https://keepachangelog.com/it/1.1.0/).

## [Unreleased]

### Fixed
- **Settings con finestra corta**: l'hit-test del mouse ora usa lo stesso offset di scroll del disegno (`settings_scroll_offset`) e cambia accento/opacità solo cliccando sugli swatch o sullo slider, non sull'intera riga.
- **Launcher completo**: aggiunta la tile Terminal (6 app, 2 righe da 3) e navigazione da tastiera aggiornata a 6 elementi.
- **Test di boot**: `build/http-root/index.html` ora è una copia di `web/index.html` (pagina completa GEMINI-OS con la riga di test entro i primi 600 byte), invece del payload di una riga.
- **Ombre morbide senza gradini** (`drivers/framebuffer/src/lib.rs`, `Framebuffer::soft_shadow`): i pixel venivano saltati in base al rettangolo dell'ombra *traslato* anziché a quello del pannello, quindi la striscia sotto ogni pannello (dock, tooltip, finestre) restava non scurita e seguiva una banda scura a bordo duro (misurato: rosso 108 → 57 → 33 tra y=787 e y=796 sotto il dock). Ora il salto usa il rettangolo reale del pannello e l'intensità sfuma con la distanza dal bordo (108 → 30, 31, 33, 35, 37, 40, 42).
- **Terminale raggiungibile dal desktop**: l'app `App::Terminal` esisteva ma la mappa tasti accettava solo `1..=5` e il dock aveva 6 voci fisse, quindi non si poteva aprire (nel test QEMU il tasto `6` non faceva nulla e la digitazione di `help` apriva il menu Power con la `p`). Ora `6` apre la finestra Terminal e il dock mostra la settima icona; `tests/desktop_qemu.py` la apre, esegue `help` e `uptime` e salva gli screenshot `31-terminal-window`, `32-terminal-help`, `33-terminal-uptime` (coordinate mouse del dock aggiornate: Settings 690, Files 590).
- Test `tests/desktop_qemu.py`: aggiunti passi per la finestra Terminal (3 screenshot, ora 33 in totale).

### Changed
- Testo di aiuto del terminale: rimossi i riferimenti al tasto `T` per tornare al terminale (scorciatoia non più esistente); ora indica l'app Terminal nel dock (tasto `6`).
- Correzione del CHANGELOG qui sotto: la voce «Desktop 0.7» dice che il terminale «non è più un elemento del desktop»; dalla 0.7 il terminale è un'app del desktop (dock, tasto `6`, finestra gestita dal WM).

### Added
- **Desktop 0.7 «Liquid Glass» (restyle grafico, branch di sviluppo)**: compositore nativo `no_std` riscritto in `kernel/src/desktop.rs` + `kernel/src/desktop/{wallpaper,glass,wm,state,apps,panels}.rs`, con nuovi moduli `kernel/src/ui.rs` (componenti e icone vettoriali 24x24), `kernel/src/design.rs` (Design System), `kernel/src/rtc.rs` (CMOS RTC + calendario). Vetro sfuocato reale (wallpaper generato e sfocato con box blur a un quarto di risoluzione, cache `WALL`/`BLUR`, tinta 50–90%, sheen, bordo speculare, ombre morbide), doppio buffering (back buffer RAM 4 MiB + presentazione atomica), finestre sovrapposte (fino a 5) con focus, z-order, transizioni animate apri/chiudi/minimizza/massimizza/ripristina, move (`W`) e resize (`R`) da tastiera, barra superiore con orologio/data RTC, chip modalità/FPS, impostazioni rapide (`Q`), centro notifiche (`N`), calendario (`C`), launcher app (`SPACE`), dialogo About (`I`), dock con icone e indicatori, toast, effetti ridotti, tema accento Lime/Violet/Cyan/Amber e opacità vetro regolabile. App ridisegnate: Dashboard, Files, System Monitor (dati reali misurati), Settings interattive, AI Assistant (checklist reale, backend inattivo). Il terminale non è più un elemento del desktop: rimossi la voce dal dock, la tile dal launcher e la riga «Open terminal» da Settings (era fuorviante, perché usciva dal desktop); il tasto `T` resta la scorciatoia per lasciare il desktop e avviare il terminale testuale, come richiesto dal test di handoff.
- **Mouse PS/2 nel desktop (0.7)**: nuovo crate `drivers/mouse-ps2` (`gemini-mouse`, 6 test host): inizializzazione della porta ausiliaria i8042 (porta mouse abilitata, IRQ12 attiva, clock ausiliario acceso, comandi `0xF6`/`0xF4` con ACK) e decoder puro dei pacchetti a 3 byte (bit di sincronia, segni, pulsanti, overflow, risincronizzazione). `kernel/src/input.rs` smista i byte dallo status bit 5 (AUX) tra tastiera e mouse, l'IRQ12 (vettore 44, IRQ2 slave smascherato) chiama `input::on_mouse_irq` e `input::mouse_take` consegna al desktop il movimento accumulato e lo stato dei pulsanti. `kernel/src/desktop/panels.rs` disegna il cursore freccia (12x18) e fornisce l'hit testing di barra superiore, dock, overlay, launcher, impostazioni rapide, notifiche e About; `wm.rs` aggiunge `WinHit` (contenuto, titolo, minimizza, massimizza, chiudi, grip di ridimensionamento) e `drag_move`/`drag_resize`; `apps.rs` espone l'hit testing di Settings (accenti, slider vetro, righe), tab del monitor, righe di Files e tile della Dashboard; `state.rs` gestisce click, focus, trascinamento del titolo per spostare e del grip in basso a destra per ridimensionare. Eventi seriali `GEMINI-OS:DESKTOP_MOUSE` e `DESKTOP_WINDOW`/`DESKTOP_POINTER` per il test. Il cursore è disegnato in ogni frame dopo overlay e hint; la voce del terminale resta fuori dal desktop (`T` per uscire).
- **Driver framebuffer**: primitive anti-aliasate intere (round rect, stroke, cerchi, linee, ombre SDF, `dim_area`, `round_rect_coverage256`), `blit_span` veloce, `with_clip`/`with_backing`/`present_from` per il compositing; 23 test host. **Tastiera**: `KeyEvent::Escape` e `KeyEvent::Tab` (7 test host).
- **0.6-A1 (fase in corso, non release)**: processi Ring 3 e scheduler preemptivo single-core (quantum 20 ms) con commutazione tramite frame IRQ0, PML4 per processo con copia dei slot supervisor, bit U/S su tutti i livelli di pagina e NX globale (EFER.NXE), GDT con selettori utente `0x2B`/`0x33`, TSS.rsp0, stack utente 32 KiB con guard page e stack kernel 16 KiB per processo.
- Nuovo crate `crates/gemini-abi` (11 test host): numeri syscall, errori, selettori utente e parser ELF64 difensivo per immagini `ET_EXEC` x86_64 con W^X e limiti di indirizzo.
- Syscall `int 0x80` (gate DPL 3): `exit`, `write`, `getpid`, `yield`; copia dei buffer utente solo dopo validazione degli intervalli mappati (`kernel/src/proc/uaccess.rs`). Le eccezioni in Ring 3 terminano il processo colpevole senza panico del kernel.
- Loader ELF64 in `kernel/src/proc/` e due ELF utente separati in `services/user-selftest/` (`user-selftest`: saluto, PID, yield, `exit 42`; `user-fault`: #PF volontario), caricati come moduli Limine da `boot/limine.conf` e inclusi nella ISO da `scripts/build-iso.sh`.
- Progettazione 0.6 in `docs/AI_SERVICE_DESIGN.md`: servizio AI userspace separato con Ollama e Google Gemini, percorso di rete per i processi (socket API, TCP robusto), TLS 1.3 con verifica certificati (CSPRNG, RTC, bundle CA), HTTP/1.1 streaming, JSON, cronologia, segreti, fasi 0.6-A/0.6-B/0.6-C e criteri di accettazione. **Solo progettazione**: nessun codice 0.6, nessuna dipendenza TLS, nessun servizio.

### Changed
- Aggiornati AI.md, ROADMAP.md, ARCHITECTURE.md, COMPATIBILITY.md, SECURITY.md, TESTING.md e README IT/EN con lo stato 0.6-A1 e i prerequisiti ancora mancanti per il 0.6.
- `scripts/build-iso.sh` rimuove il `\r` dal numero di versione letto da `Cargo.toml` (i checkout CRLF generavano nomi di artefatto con un ritorno carrello) e costruisce i due ELF utente con `-C relocation-model=static` e linker script a basso indirizzo.
- `tests/boot_qemu.sh`: 9 nuovi controlli 0.6-A1 e ritardo maggiore tra i `sendkey` per evitare tasti persi con lo scheduler attivo.
- Build e test portabili su host Windows/MSYS: `scripts/build-iso.sh` usa il tool Limine Windows precompilato incluso nell'archivio ufficiale (con fallback alla compilazione) e passa i linker script in formato nativo; `tests/desktop_qemu.sh` delega a `tests/desktop_qemu.py` (socket Python persistente, percorsi nativi) per essere indipendente dalla shell.
- Desktop AI Assistant: spaziature compatte nella finestra standard così tutte e cinque le voci della readiness checklist sono visibili senza ritagli.
- Revisione del restyle desktop (26/12/2026): aggiunta la card `KERNEL` mancante nel monitor (ora ogni sezione ha la sua card), titoli e didascalie delle card del monitor adattivi/truncati per non uscire dalla card, icona dedicata `Layers` per Glass opacity (prima una lente), badge notifiche spostato sull'angolo della pillola campanella (prima copriva l'etichetta `N`), finestra standard minima portata a 640x420 con elenco Settings scorrevole e ritagliato all'area contenuto, rimossi codice morto e duplicato (seconda copia del grip di ridimensionamento, funzioni e costanti inutilizzate, stub `_unused`, `mac_prefix`, `let _ =` superflui); il modulo desktop del kernel compila senza warning.

### Verified
- `cargo test --workspace --exclude gemini-kernel`: 26 crate verdi (exit 0); `cargo check -p gemini-kernel --target x86_64-unknown-none`.
- `tests/boot_qemu.sh bios`: **PASSED**, 143 check + tastiera + terminale + filesystem + networking + IPC + persistence, due avvii con lo stesso disco, nessun panico. `ipc_ok=1` (canale capacità kernel <-> `ai-service` pid=3, `status`/`echo` end-to-end). Log in `docs/TESTING.md`.
- `tests/desktop_qemu.py` (via `tests/desktop_qemu.sh`), desktop 0.7 «Liquid Glass»: **PASSED** in QEMU BIOS — desktop entry, **30 screenshot** framebuffer reali (5 superfici app, tab Network e Storage del monitor, launcher, impostazioni rapide, notifiche, calendario, About, finestre sovrapposte, massimizza/chiudi/minimizza, hint e risultato move/resize, effetti ridotti, cursore e mouse: click su pillola impostazioni rapide e riga 2, click dock su Settings, toggle riga 3, swatch accento Cyan, trascinamento titolo, ridimensionamento dal grip, minimizza e chiudi), 78 marker `DESKTOP_FRAME`, 16 eventi `DESKTOP_MOUSE`, `mode=reduced` verificato, `DESKTOP_STATS` e ritorno al terminale (`DESKTOP_EXIT` → `BOOT_OK mode=terminal`). Misure QEMU TCG senza KVM: `DESKTOP_WALLPAPER` 206,4 ms; frame 1 114,2 ms (sfondo 3,4, finestre 81,0 con vetro 41,9, ombre 5,6, contenuto 27,8; top bar 14,6; dock 7,9; toast 3,3); frame con una finestra 89,9–114,2 ms (~9–11 fps); 200–320 ms con 3+ finestre o animazioni live; sessione 177 frame, media 322,1 ms, `fps_cap` 3–5, CPU GUI 54%, heap 0 B, PMM 127.060 frame liberi su 131.072. `cargo test -p gemini-framebuffer`: 23 passati; `-p gemini-keyboard`: 7 passati. Screenshot in `build/desktop-screenshots/` (PNG e PPM), log in `build/logs/qemu-desktop.log`. Test host aggiuntivi: `cargo test -p gemini-mouse` 6 passati. **Non verificati:** UEFI stabile senza timeout estesi, VirtualBox, hardware reale, mouse fisico, persistenza impostazioni.
- ISO `build/gemini-os-0.5.0-x86_64.iso`, 5.085.184 byte, SHA256 `a02467d770b235361fa08fb1d50e70c2fe08a3e48838184fe4beb94d14c3d898`; kernel 241.440 byte, entry `0xffffffff80009218`; ELF utente `user-selftest`, `user-fault`, `ai-service` come moduli Limine separati.
- `POLL_LIMIT` ATA 2 M → 20 M (`drivers/ata-pio/src/lib.rs`) per eliminare gli `I/O error` intermittenti su scrittura; test QEMU resi robusti al drop di tasti/spazi sotto carico WSL (ritardi `sendkey`, attesa dopo `Invio`, retry su `netconfig`).

### Planned
- 0.6: servizio AI userspace per Ollama e Google Gemini (0.6-A1 e 0.6-A2 IPC/supervisore/`ai-service` fatti; mancano rete per processi, TLS 1.3, HTTP/1.1, JSON, CSPRNG, RTC, bundle CA, provider selector, streaming, cronologia, segreti)
- 0.7: desktop grafico — **restyle «Liquid Glass» implementato e verificato** in QEMU BIOS (`kernel/src/desktop/` + `tests/desktop_qemu.py`); mouse, persistenza impostazioni, AI reale, VirtualBox/hardware e UEFI stabile non verificati.
- 0.8: port ARMv6 Raspberry Pi 1
- 0.9: installer e immagini distribuite
- 1.0: release stabile solo dopo tutti i test previsti

## [0.5.0] - 2026-12-25

Quinto milestone: networking e servizi. Driver Intel e1000 82540EM con DMA e polling, stack IPv4 reale (Ethernet, ARP, ICMP, UDP, TCP, DHCP, DNS, firewall), configurazione DHCP e statica, servizio HTTP/1.0 in-guest sulla porta 8080, client HTTP `fetch` e comandi di rete nel terminale. Verificato in QEMU BIOS e UEFI con rete utente e1000; VirtualBox, NIC reale e hardware reale restano non verificati.

### Added
- Nuovo crate `drivers/e1000` (`gemini-e1000`, `no_std`, 6 test host): costanti dei registri e dei bit (CTRL, STATUS, EERD, RCTL, TCTL, TIPG, MAC RAL/RAH, MTA, ring RX/TX), descrittori legacy `RxDesc`/`TxDesc` da 16 byte, helper per MAC da word EEPROM, validazione MAC, RAL/RAH, valori di controllo e comando TX.
- Nuovo crate `crates/gemini-net` (`gemini-net`, `no_std`, senza allocazioni, 14 test host): Ethernet II, ARP con cache a 8 voci e sostituzione round-robin, IPv4 (header 20 byte, checksum RFC 1071, rifiuto frammenti e TTL 0), ICMP echo, UDP, TCP (flag, numeri di sequenza, checksum pseudo-header, finestra 4096), DHCP (costruzione DISCOVER/REQUEST, parsing OFFER/ACK con opzioni 53/54/1/3/6/51), DNS (query A con RD, parsing risposta con compressione nomi e salto CNAME, RCODE), firewall a regole (massimo 8, prima regola corrispondente, default allow, contatori allowed/blocked).
- Kernel 0.5: `arch/x86_64/port.rs` aggiunge `inl`/`outl`; `kernel/src/pci.rs` scansiona i bus PCI 0..15 con meccanismo #1 (`0xCF8`/`0xCFC`), trova Intel `8086:100E`, abilita memory space e bus master e legge BAR0; `kernel/src/net/e1000.rs` mappa il BAR MMIO da 128 KiB a `0xffffff0020000000` (32 pagine uncached PWT+PCD), esegue reset, legge il MAC (RAL/RAH, fallback EEPROM), prepara ring RX (32 descrittori, 32 buffer) e TX (16 descrittori, 16 buffer) in frame PMM via HHDM, maschera gli interrupt (`IMC=0xFFFFFFFF`) e fa polling di ricezione e trasmissione con DMA.
- Stack di rete nel kernel (`kernel/src/net/mod.rs`): DHCP client automatico al boot (broadcast, xid, OFFER → REQUEST → ACK, fallback gateway/DNS al server id), comando `dhcp` e configurazione statica `netconfig IP MASK GATEWAY DNS`; ARP request/reply con cache; `ping HOST [COUNT]` con ICMP echo reale (id `0x4745`, 24 byte di dati, TTL e tempo in tick); `dns NAME` con query A; `fetch HOST PORT PATH` con TCP attivo e HTTP/1.0; servizio HTTP/1.0 su TCP 8080 (listen, SYN/SYN-ACK/ACK, richiesta fino a `\r\n\r\n`, risposta `200 OK` con `Content-Length` e corpo reale: versione, MAC, IP/maschera, gateway, DNS, contatori RX/TX e richieste servite, FIN); firewall in ingresso per la porta 8080 con `fw [block|allow|remove] tcp|udp PORT`; contatori RX/TX per frame, byte, protocolli, drop, ARP, firewall e richieste HTTP. `net::poll()` viene chiamato nel main loop a ogni risveglio del timer e nei cicli di attesa dei comandi.
- Comandi del terminale: `net` (NIC/MAC/link, IPv4, traffico, ARP, protocolli, servizio HTTP, firewall), `netconfig`, `dhcp`, `ping`, `dns`, `fetch`, `fw`; `help` ha due nuove righe di rete (le righe 0.3/0.4 restano). Riga di boot `Net: Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up` e `Net: DHCP 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s` (o `[INFO]` se manca la NIC o il DHCP fallisce).
- Script `scripts/run-qemu.sh`: rete utente QEMU `-netdev user,id=n0,hostfwd=tcp:127.0.0.1:<porta>-:8080` (porta host da `GEMINI_HOSTFWD_PORT`, default 18080) e NIC `-device e1000,netdev=n0,romfile=` (il `romfile=` vuoto evita la dipendenza dal ROM iPXE `efi-e1000.rom`, assente in alcune installazioni QEMU).
- Test QEMU 0.5 esteso (BIOS e UEFI, due avvii con lo stesso disco): rete utente e1000 con `hostfwd` casuale sulla 8080, server HTTP locale `python3` su `127.0.0.1` servito a `build/http-root/index.html`, `curl` del host verso il servizio del guest, sequenza `net`, `ping 10.0.2.2 3`, `dns example.com`, `fetch 10.0.2.2 <porta> /index.html`, `fw block tcp 8080` (curl fallisce), `fw allow tcp 8080` (curl riesce), `fw`, `netconfig`, `dhcp`, secondo `net`, nuova `net` e `ping` per lo screenshot, boot B con `net` e `ping 10.0.2.2 1`; 126 controlli + tastiera + terminale + filesystem + rete + persistenza. Aggiunti helper `pick_port`, `cleanup_all`/`stop_http` e `check_cond`; nuove variabili `GEMINI_HOSTFWD_PORT` e `GEMINI_HTTP_PORT`.
- Screenshot reale della schermata 0.5.0 in `docs/images/terminal-0.5.0.png` (1280x800, 23.870 byte) con `disk`, `ls`, `cat`, `net` e `ping`.
- 20 nuovi test host (totale 112: allocatore 8, ATA 6, framebuffer 17, GemFS 17, tastiera 7, memoria 16, `gemini-net` 14, `gemini-e1000` 6, PIT 3, seriale 3, shell 15).

### Changed
- Versione del workspace portata a 0.5.0; voce Limine `GEMINI-OS 0.5.0 (x86_64, terminal)`; footer della console `Milestone 0.5 | e1000 | TCP/IP stack | HTTP :8080 | GemFS v1 | ATA PIO`. `Cargo.lock` aggiornato con i due nuovi crate.
- Il kernel esegue `net::init()` (scansione PCI e bring-up NIC) prima di smascherare IRQ0/IRQ1, poi il DHCP dopo lo `sti` e il self-test del timer, prima della riga `Terminal: line editor ready`; il main loop chiama `net::poll()` dopo `sti; hlt`.
- Aggiornati CHANGELOG, README IT/EN, roadmap, compatibilità, architettura, build, test, sicurezza, troubleshooting, VirtualBox, note AI/Raspberry Pi e CI (artefatto `gemini-os-0.5.0-x86_64-iso`, log di entrambi gli avvii).

### Verified
- `cargo fmt --check`, `cargo clippy -D warnings` (host e kernel), 112 test host superati (di cui 14 `gemini-net` e 6 `gemini-e1000`), build kernel + ISO.
- Boot QEMU BIOS: `RESULT: QEMU boot test PASSED [bios] (0.5.0, x86_64, 126 checks + keyboard + terminal + filesystem + networking + persistence)`; boot QEMU UEFI: `RESULT: QEMU boot test PASSED [uefi] (0.5.0, x86_64, 126 checks + keyboard + terminal + filesystem + networking + persistence)`; nessun warning.
- Rete reale in QEMU (rete utente, NIC e1000): MAC `52:54:00:12:34:56`, link up; DHCP `10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s`; `ping 10.0.2.2 3` → 3 ricevuti su 3, `ttl=255 time<10 ms`; `dns example.com` → `172.66.147.243 (A, TTL 207 s, via 10.0.2.3)` nella build finale (in un'esecuzione precedente `104.20.23.154`, TTL 283 s: la risposta dipende dal resolver del host); `fetch 10.0.2.2 <porta> /index.html` → `HTTP/1.0 200 OK (220 bytes in 2 segments)` e corpo `GEMINI-OS fetch test payload 0.5.0`; host `curl` → guest TCP 8080 → corpo con `GEMINI-OS 0.5.0 net service`, `mac=52:54:00:12:34:56`, `ip=10.0.2.15/24 gateway=10.0.2.2 dns=10.0.2.3`; `fw block tcp 8080` → curl del host fallisce; `fw allow tcp 8080` → curl riesce; `netconfig 10.0.2.16 ...` → `(static, lease 0 s)`; `dhcp` → ripristina `10.0.2.15/24`, nuovo curl riesce. Boot B: nuova NIC e nuovo DHCP, `ping 10.0.2.2 1` ricevuto.
- ISO 0.5.0: 5.017.600 byte, SHA256 `4999f5e10697bda8190d3c1ce4d29daabfa03f5550ae754038479ecb98bbeb83`; kernel 229.368 byte, entry `0xffffffff800076b0`, SHA256 `084c7944ef64e8e783d71376bb0edd4b74ac1a668d4e06f13d361b9b1fbda2ad`; screenshot `docs/images/terminal-0.5.0.png` 23.870 byte, SHA256 `09c1e451906f7768cf3bb2032de2c666b78eb357a2e6648886ffd81d4c205fab`.
- Avvio headless con `timeout 8 ./scripts/run-qemu.sh` fino a `BOOT_OK version=0.5.0` con righe `Net: ...` e rete utente; uscita 124 per timeout (atteso).

### Not included
- VirtualBox non verificato (nemmeno la NIC e1000 emulata); NIC Intel reale e hardware x86_64 reale non verificati; CI non osservata su GitHub; nessun supporto o immagine ARMv6/Raspberry Pi 1.
- Nessuno scheduler, userspace/Ring 3, syscall, esecuzione di programmi esterni, servizio AI o desktop. Lo stack di rete gira in Ring 0 dentro il kernel.
- Rete limitata: IPv4 soltanto, nessuna frammentazione IP (i frammenti sono scartati), nessun IPv6, nessun TLS/HTTPS, nessun UDP applicativo oltre DHCP/DNS, un solo server HTTP e un solo client TCP alla volta (senza ritrasmissione completa, controllo di congestione o finestra dinamica), DNS solo record A, `fetch` solo HTTP/1.0 senza chunked/redirect/proxy, nessun rinnovo automatico del lease DHCP, nessuna riconfigurazione automatica al cambio link.
- Firewall: solo in ingresso sulla porta TCP 8080, senza stato, senza filtro in uscita, senza regole per indirizzo; la verifica del blocco avviene sul SYN. Dopo `fw block` l'host `curl` va in timeout; QEMU slirp può ritrasmettere il SYN e completare la connessione bloccata dopo `fw allow` (contatori osservati: 4 richieste servite dopo tre curl del host, 3 riuscite e una bloccata).
- Comandi non coperti dal test QEMU: `fw remove`, errori di sintassi dei comandi rete, `ping` verso nomi DNS, `fetch` verso nomi DNS o errori HTTP, timeout ARP/DNS, DHCP senza server (fallback `netconfig` non esercitato nel test automatico, solo il percorso statico `netconfig`), `net` senza NIC. Sono coperti solo in parte dai test host di protocollo.
- `net`/`ping`/`dns`/`fetch`/`dhcp` bloccano il terminale con polling fino a timeout (1-4 s) se la rete non risponde; il main loop non è rientrante e la tastiera resta in coda durante l'attesa.

## [0.4.0] - 2026-12-25

Quarto milestone: storage e filesystem. Driver ATA PIO per il disco primary master in QEMU, filesystem originale GemFS v1 con permessi, comandi del terminale per gestire file e directory, immagine disco con checksum e manifest, test QEMU a due avvii con persistenza dopo il riavvio. Verificato in QEMU BIOS e UEFI; VirtualBox e hardware reale restano non verificati (nessuno dei due è stato provato).

### Added
- Nuovo crate `drivers/ata-pio` (`gemini-ata`, `no_std`, 6 test host): driver ATA PIO sul bus primario (porte `0x1F0`-`0x1F7`, alternate status `0x3F6`), LBA28, un settore da 512 byte per comando, `IDENTIFY` con parsing di modello, settori e supporto LBA, `READ SECTORS` (`0x20`), `WRITE SECTORS` (`0x30`), `FLUSH CACHE` (`0xE7`), polling con limite, IRQ14 disabilitato, drive primary master. Test spostati in `drivers/ata-pio/src/tests.rs` per evitare item dopo il modulo di test.
- Nuovo crate `crates/gemini-fs` (`gemini-fs`, `no_std`, 17 test host su un disco in memoria): filesystem originale **GemFS v1** su blocchi da 512 byte, senza allocazioni e senza cache. Superblocco al blocco 0 (magic `GEMIFS01`, versione 1, geometria); tabella inode ai blocchi 1..16 (64 inode da 128 byte, 4 per blocco); bitmap dei blocchi dati al blocco 17; dati dal blocco 18. Inode 0 = root (directory, `0755`). Ogni inode ha 8 puntatori diretti: file fino a 4096 byte, directory fino a 128 voci. Voci directory da 32 byte (inode, lunghezza, nome fino a 29 caratteri `A-Z a-z 0-9 . _ -`); profondità massima dei path 4; tombstone riusati per primi; capacita massima 4096 blocchi (2 MiB), minimo 34 blocchi.
- Permessi in stile Unix (9 bit, `chmod` in ottale): il solo utente è root (uid 0), quindi vengono applicati i bit del proprietario: lettura `0400`, scrittura `0200`, esecuzione/attraversamento `0100`; file nuovi `0644`, directory nuove `0755`. Errori tipizzati `FsError` con messaggi leggibili (per esempio `filesystem not formatted`, `permission denied`, `directory not empty`, `file too large (max 4096 bytes)`).
- API `GemFs`: `BlockDevice` trait (`block_count`, `read_block`, `write_block`, `flush`), `format`, `info`, `stats`, `stat`, `list`, `read_file`, `write_file`, `make_dir`, `remove_file`, `remove_dir`, `chmod`; `format_mode` per le stringhe tipo `-rw-r--r--`; controlli di coerenza su superblock, inode, puntatori di blocco e voci directory; rollback dei blocchi allocati se una scrittura fallisce.
- Kernel 0.4: `kernel/src/disk.rs` (stato statico del disco, `init()`, `available()`, `summary()`, `KernelDisk` come `BlockDevice` con interrupt disabilitati durante il PIO) e `kernel/src/fs.rs` (`fs::with` sull'istanza globale GemFS). Riga di boot `Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)` (o `[INFO]` se il disco manca).
- Nuovi comandi del terminale: `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH`; `help` ora ha tre righe (prima riga invariata). `format` rifiuta un disco già formattato senza `force`. Output di `ls` con tipo, permessi, dimensione e nome (`drwxr-xr-x    32 docs/`, `-rw-------    11 locked.txt`).
- Script `scripts/make-disk.sh`: crea l'immagine raw `build/gemini-disk-0.4.0.img` da 1 MiB (2048 settori, vuota), il file `.sha256` e il manifest `build/gemini-disk-0.4.0.manifest.txt`; `--force` la ricrea. `scripts/run-qemu.sh` allega il disco come primary master e crea l'immagine se manca.
- Test QEMU 0.4 riscritto per due avvii con lo stesso disco (immagine di test da 1 MiB ricreata a ogni esecuzione): boot A (sequenza tastiera/terminale 0.3 invariata, poi `disk`, `ls`, `format`, secondo `format` rifiutato, `mkdir`, `write`, `chmod`, permesso negato, `cat`, `ls`, `rmdir`, `rm`, cambio permessi, `disk`, `clear`, screenshot, 30 righe vuote e `ticks`); boot B (nuovo processo QEMU sullo stesso disco: `disk`, `ls /`, `ls docs`, `cat`, permesso negato persistente, directory non vuota, scrittura di `reboot.txt`, contatori aggiornati). Log separati `build/logs/qemu-boot.log`/`qemu-boot-reboot.log` e `qemu-boot-uefi.log`/`qemu-boot-uefi-reboot.log`; 92 controlli + tastiera + terminale + filesystem + persistenza.
- Test UEFI spostato su `-machine pc` (OVMF con pflash), come il BIOS; il disco IDE convive con il CD-ROM.
- Screenshot reale della schermata 0.4.0 in `docs/images/terminal-0.4.0.png` (1280x800, 13.278 byte).
- 23 nuovi test host (totale 92: allocatore 8, ATA 6, framebuffer 17, GemFS 17, tastiera 7, memoria 16, PIT 3, seriale 3, shell 15).

### Changed
- Versione del workspace portata a 0.4.0; voce Limine `GEMINI-OS 0.4.0 (x86_64, terminal)`; footer della console `Milestone 0.4 | terminal | GemFS v1 | ATA PIO | PIT 100 Hz | PS/2 IRQ1`. Il terminale ora esegue comandi built-in che leggono e scrivono davvero il disco; non avvia ancora programmi esterni.
- Output di `disk` compatto per stare in una riga della console 78x45 (`GemFS v1: 2048 blocks (1024 KiB), 2026/2030 blocks free, 60/64 inodes free`); `help` divide i comandi filesystem su due righe.
- Aggiornati CHANGELOG, README IT/EN, roadmap, compatibilità, architettura, build, test, sicurezza, troubleshooting, VirtualBox, note AI/Raspberry Pi e CI (artefatto `gemini-os-0.4.0-x86_64-iso`, log di entrambi gli avvii).

### Verified
- `cargo fmt --check`, `cargo clippy -D warnings` (host e kernel), 92 test host superati, build kernel + ISO.
- Boot QEMU BIOS: `RESULT: QEMU boot test PASSED [bios] (0.4.0, x86_64, 92 checks + keyboard + terminal + filesystem + persistence)`; boot QEMU UEFI: `RESULT: QEMU boot test PASSED [uefi] (0.4.0, x86_64, 92 checks + keyboard + terminal + filesystem + persistence)`; nessun warning.
- ISO 0.4.0: 4.970.496 byte, SHA256 `175db8d4d8448dfe67a0857dff99033c1dec338545f3ba932ba906b0b1898f62`; kernel 180.920 byte, entry `0xffffffff8000442e`, SHA256 `033e6e6e6541780f4ce66745341c296aa64fe5109f0355fa545053da52726419`.
- Immagine disco vuota: 1.048.576 byte, SHA256 `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58`; `scripts/make-disk.sh` crea anche `.sha256` e manifest.
- Persistenza verificata a livello di block device: il boot B, in un nuovo processo QEMU, legge gli stessi file, directory, permessi e contatori scritti dal boot A; `write` dopo il riavvio funziona e i contatori si aggiornano.
- Avvio headless con `scripts/run-qemu.sh` (timeout 8) fino a `BOOT_OK`; nessun display disponibile per la finestra grafica.

### Not included
- VirtualBox non verificato; hardware x86_64 reale non verificato; CI non osservata su GitHub; nessun supporto o immagine ARMv6/Raspberry Pi 1.
- Nessuno scheduler, userspace/Ring 3, syscall, esecuzione di programmi esterni, rete, servizio AI o desktop.
- GemFS non ha journal, cache, fsck, link simbolici o hard link, mount multipli, utenti diversi da root, ACL: i permessi coprono solo i bit del proprietario. Il campo `links` esiste nell'inode ma non viene applicato.
- Limiti GemFS: file fino a 4096 byte (8 blocchi diretti), 64 inode, 128 voci per directory, path fino a 4 componenti, nomi fino a 29 caratteri, massimo 4096 blocchi (2 MiB) anche su dischi più grandi. `cat` stampa testo UTF-8; un file binario viene segnalato come `binary data`; righe oltre 160 caratteri vengono troncate nell'output del terminale.
- Comandi non coperti dal test QEMU: `format force`, `mkdir` su path profondi, `rmdir` con successo su directory non vuota (solo il rifiuto), `rm` di una directory (solo `rmdir` di un file), `chmod` con modo non valido, `ls` su directory vuota, errori `name too long`/`invalid name`/`path too deep`/`no space`; sono coperti dai test host di GemFS dove applicabile.
- ATA: un solo disco primary master, LBA28, polling, nessun DMA, nessun IRQ14, nessun ATAPI/CD-ROM, nessun LBA48. Hard disk reale e controller diversi da IDE PIIX di QEMU non provati.
- `..` e `.` non hanno significato speciale: sono nomi di file ordinari validi. Non esistono link simbolici né mount point, quindi i path restano sempre sotto la root.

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
