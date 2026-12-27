# Test e risultati — 0.5.0 + 0.6-A1

Report della build **0.5.0** con il lavoro **0.6-A1** (non rilasciato) verificato il 25 dicembre 2026 in questo ambiente. Tutti i numeri, gli hash e le righe di log qui riportati vengono dalle esecuzioni reali di questa build. Le voci non eseguite sono elencate in [Non eseguito](#non-eseguito).

## 0.6-A1 — processi Ring 3, scheduler e syscall (verificato)

Eseguito su WSL 2 con Ubuntu 24.04, Rust 1.101.0, target `x86_64-unknown-none`, QEMU 8.2.2 (TCG), Limine 12.12.0. La versione del workspace resta `0.5.0`: 0.6-A1 è una fase in corso, non una release.

| Verifica | Comando | Esito |
|---|---|---|
| Formattazione | `cargo fmt --all -- --check` | Pulito |
| Test host | `cargo test --workspace --exclude gemini-kernel --locked --offline` | **123 test superati** (112 di 0.5 + 11 nuovi: 5 ABI + 6 parser ELF) |
| Check kernel | `cargo check -p gemini-kernel --target x86_64-unknown-none` | Compila (0 errori) |
| Build kernel + ISO + ELF utente | `./scripts/build-iso.sh` | ISO 5.052.416 byte, SHA256 `08cf0056…a906`; kernel 241.440 byte, entry `0xffffffff80009218`; `user-selftest` 10.488 byte, `user-fault` 8.896 byte |
| Test QEMU BIOS | `./tests/boot_qemu.sh bios` | **PASSED [bios]**, 135 controlli + tastiera + terminale + filesystem + rete + persistenza |
| Test QEMU UEFI | `./tests/boot_qemu.sh uefi` | **PASSED [uefi]**, 135 controlli + tastiera + terminale + filesystem + rete + persistenza |

Marker 0.6-A1 osservati in entrambi i log seriali (`build/logs/qemu-boot.log`, `build/logs/qemu-boot-uefi.log`):

```text
[gemini] Module: selftest (10488 bytes)
[gemini] Process: pid=1 label=selftest loaded as Ring 3 ELF
[gemini] Module: fault (8896 bytes)
[gemini] Process: pid=2 label=fault loaded as Ring 3 ELF
[gemini] Scheduler: round-robin, quantum 2 ticks, 2 Ring 3 processes ready
[user:1] hello from ring 3
[user:1] selftest yielding done
[user:1] exit code=42
[user:2] fault test: invalid user access
[user:2] fault vector=14 error=0x6 rip=0x400023; process terminated
GEMINI-OS:BOOT_OK version=0.5.0 arch=x86_64 mode=terminal
```

Il processo `user-fault` esegue una scrittura volatile a `0xdead_beef_0000`: il #PF (vettore 14) termina solo quel processo, il kernel continua e il terminale resta utilizzabile (comandi e rete del test 0.5 passano anche con i due processi caricati). Nessun `GEMINI-OS:PANIC` nei log. I due ELF utente sono file separati nella ISO (`/boot/user-selftest.elf`, `/boot/user-fault.elf`), non linkati nel kernel. Il test QEMU usa un ritardo maggiore tra i `sendkey` (0,07/0,12 s) per evitare la perdita occasionale di un tasto sotto il carico dello scheduler.

## Ambiente (0.5.0)

- Linux x86_64 (container), Rust 1.101.0 (`rust-toolchain.toml`), target `x86_64-unknown-none`, `rustfmt`, `clippy`.
- QEMU 8.2.2 (`qemu-system-x86_64`), SeaBIOS per il boot BIOS, OVMF 4M (`OVMF_CODE_4M.fd`, `OVMF_VARS_4M.fd`) per il boot UEFI.
- `xorriso` 1.5.6, GNU Make, `cc`, Python 3.12 (`http.server`), `curl` 8.5, Limine 12.12.0 (scaricato e verificato dallo script di build: SHA256 `8262c94a…`, vedi [BUILD.md](BUILD.md)).
- Nessun root, nessun KVM: QEMU gira in emulazione TCG. Timeout usato per i test: 90 s per singolo avvio.

## Risultati

| # | Verifica | Comando | Esito |
|---|---|---|---|
| 1 | Formattazione | `cargo fmt --all --check` | Pulito |
| 2 | Clippy host | `cargo clippy --workspace --exclude gemini-kernel --all-targets --locked --offline -- -D warnings` | Pulito (0 warning) |
| 3 | Clippy kernel | `cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked --offline -- -D warnings` | Pulito (0 warning) |
| 4 | Test host | `cargo test --workspace --exclude gemini-kernel --locked --offline` | **112 test superati**, 0 falliti |
| 5 | Build kernel + ISO | `./scripts/build-iso.sh` | ISO 5.017.600 byte, SHA256 `4999f5e1…8bbeb83` |
| 6 | Test QEMU BIOS | `GEMINI_SCREENSHOT=build/screen-0.5.ppm ./tests/boot_qemu.sh` | **PASSED** [bios], 0.5.0, 126 controlli + tastiera + terminale + filesystem + networking + persistenza |
| 7 | Test QEMU UEFI | `OVMF_CODE=... OVMF_VARS=... ./tests/boot_qemu.sh uefi` | **PASSED** [uefi], 0.5.0, 126 controlli + tastiera + terminale + filesystem + networking + persistenza |
| 8 | Screenshot | `screendump` QEMU durante il test BIOS | `docs/images/terminal-0.5.0.png`, 23.870 byte, 1280x800, SHA256 `09c1e451…4c205fab` |
| 9 | Disco vuoto | `./scripts/make-disk.sh` | `build/gemini-disk-0.5.0.img`, 1.048.576 byte, SHA256 `30e14955…fcb58` (stessi byte dei dischi dei test `build/gemini-test-disk-{bios,uefi}.img`) |
| 10 | Avvio interattivo headless | `timeout 8 ./scripts/run-qemu.sh` | Boot fino a `BOOT_OK version=0.5.0`, righe `Net:` e DHCP reali; uscita 124 per timeout (atteso) |
| 11 | Sintassi script | `bash -n scripts/*.sh tests/*.sh` | Pulito |

## Test host (112)

Comando: `cargo test --workspace --exclude gemini-kernel --locked --offline`. Nessuna rete, nessun segreto, nessun hardware. I crate con nuovo codice in 0.5:

| Crate | Test | Copertura |
|---|---|---|
| `gemini-net` (`crates/gemini-net`) | 14 | checksum IPv4 (esempio RFC 1071: `0xB861`), header IPv4 e rifiuto di versione/TTL/frammenti, Ethernet (tipo, broadcast, MAC), ARP (request, reply, cache a 8 voci con sostituzione), ICMP echo (request → reply), UDP (checksum con pseudo-header), TCP (checksum, SYN, numeri di sequenza), DHCP (build DISCOVER/REQUEST, parse OFFER/ACK con opzioni 53/54/1/3/6/51), DNS (query A con RD, nome con compressione e CNAME nella risposta), firewall (prima regola, default allow, contatori, rimozione, regole TCP/UDP distinte) |
| `gemini-e1000` (`drivers/e1000`) | 6 | dimensione descrittori RX/TX (16 byte), MAC da word EEPROM, validazione MAC, valori RAL/RAH, bit RCTL/TCTL/TIPG e comando TX, offset dei registri |

Altri crate (invariati dalla 0.4): allocatore 8, ATA 6, framebuffer 17, GemFS 17, tastiera 7, memoria 16, PIT 3, seriale 3, shell 15. Totale 14 + 6 + 86 = **112**.

## Test QEMU (126 controlli)

Script: `tests/boot_qemu.sh` (BIOS) e `tests/boot_qemu.sh uefi`. Ogni esecuzione fa **due avvii** con lo stesso disco e lo stesso ISO; il disco è azzerato all'inizio del test. La rete usa:

```text
-netdev user,id=n0,hostfwd=tcp:127.0.0.1:<PORTA>-:8080 -device e1000,netdev=n0,romfile=
```

con `<PORTA>` scelta libera in `20000..60000` (`pick_port`) e un server HTTP locale `python3 -m http.server` su `127.0.0.1:<HTTP_PORT>` che serve `build/http-root/index.html` (copia di `web/index.html`, che contiene la riga di test `GEMINI-OS fetch test payload 0.5.0`). `GEMINI_HOSTFWD_PORT` e `GEMINI_HTTP_PORT` forzano le porte.

### Boot A (sequenza)

1. Controlli di avvio ereditati da 0.1-0.2 (Limine, framebuffer, memory map, HHDM, GDT/TSS/IDT, `int3`, PIC/PIT, heap, tastiera, comandi `mem`/`ticks`/`uptime`/`version`, `echo`, comando sconosciuto, `help`).
2. Terminale 0.3: editing di riga con `sendkey` (frecce, Home/End, Backspace, Delete), cronologia, `clear`, scrolling.
3. Filesystem 0.4: `disk` (QEMU HARDDISK, 2048 settori), `format`, `mkdir docs`, `write docs/note.txt`, `ls`, `cat`, `chmod 400`, errori permessi, `rm`, `rmdir`, `format` senza `force` rifiutato.
4. **Rete 0.5** (in quest'ordine, output nel log seriale):
   - righe di boot `Net: Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up` e `Net: DHCP 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s`;
   - `net`: NIC/MAC/link, IPv4, contatori;
   - `ping 10.0.2.2 3`: 3 richieste inviate, 3 ricevute, `ttl=255 time<10 ms`, 0% loss;
   - `dns example.com`: record A reale via `10.0.2.3`;
   - `fetch 10.0.2.2 <HTTP_PORT> /index.html`: `HTTP/1.0 200 OK` e corpo `GEMINI-OS fetch test payload 0.5.0`;
   - `curl` del host verso `http://127.0.0.1:<PORTA>/`: risposta con `GEMINI-OS 0.5.0 net service`, `mac=52:54:00:12:34:56`, `ip=10.0.2.15/24 gateway=10.0.2.2 dns=10.0.2.3`, `http_requests=1`; il log seriale riporta `[net] HTTP service: ... bytes sent to 10.0.2.2:<porta>`;
   - `fw block tcp 8080`: nuovo `curl` del host fallisce (nessuna risposta);
   - `fw allow tcp 8080`: nuovo `curl` del host riesce;
   - `fw`: regole e contatori (`default allow, 1 rules, allowed ..., blocked ...`);
   - `netconfig 10.0.2.16 255.255.255.0 10.0.2.2 10.0.2.3`: `IPv4: 10.0.2.16/24 gateway 10.0.2.2 dns 10.0.2.3 (static, lease 0 s)`; nuovo `curl` del host riesce con `ip=10.0.2.16/24`;
   - `dhcp`: `DHCP: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s`; nuovo `curl` del host riesce con `ip=10.0.2.15/24`;
   - sequenza finale di `sendkey` (`net` e `ping 10.0.2.2 1`), screenshot, controlli su testo del terminale e contatori finali.
5. Prima del reset: verifica dei flag `net_ok`, `firewall_ok`, `dhcp_static_ok`, `service_ok`, `blocked_ok`, `allowed_ok`, `restored_ok` e dei testi nel log.

### Boot B (persistenza + rete)

Stesso disco del boot A. Controlla la persistenza di file, directory, permessi e contatori GemFS (come in 0.4), poi `net` (nuova NIC e nuovo DHCP, contatori azzerati) e `ping 10.0.2.2 1` (1 risposta ricevuta), quindi esce con `poweroff` (ACPI) o `reboot` (triple fault). Log in `build/logs/qemu-boot-reboot.log` (BIOS) e `build/logs/qemu-boot-uefi-reboot.log` (UEFI).

## Artefatti 0.5.0 verificati

| Artefatto | Dettagli |
|---|---|
| `build/gemini-os-0.5.0-x86_64.iso` | 5.017.600 byte, SHA256 `4999f5e10697bda8190d3c1ce4d29daabfa03f5550ae754038479ecb98bbeb83`, manifest con built_utc `2026-12-25T16:47:15Z` |
| `target/x86_64-unknown-none/release/gemini-kernel` | 229.368 byte, entry `0xffffffff800076b0`, SHA256 `084c7944ef64e8e783d71376bb0edd4b74ac1a668d4e06f13d361b9b1fbda2ad` |
| `build/gemini-disk-0.5.0.img` | 1.048.576 byte, SHA256 `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58` |
| `docs/images/terminal-0.5.0.png` | 23.870 byte, SHA256 `09c1e451906f7768cf3bb2032de2c666b78eb357a2e6648886ffd81d4c205fab` (da `build/screen-0.5.ppm`, 3.072.016 byte, SHA256 `5cae918433db9f2e5b6c875ccbd69eaae7d209775a96acba71e7231fc8c77ef9`) |
| `build/logs/qemu-boot.log` | Log seriale boot A BIOS, 12.020 byte |
| `build/logs/qemu-boot-reboot.log` | Log seriale boot B BIOS, 3.348 byte |
| `build/logs/qemu-boot-uefi.log` | Log seriale boot A UEFI, 12.352 byte |
| `build/logs/qemu-boot-uefi-reboot.log` | Log seriale boot B UEFI, 3.675 byte |

## Log reali (estratto, boot A BIOS, ISO finale)

Righe di boot e rete (dal log seriale):

```text
[ OK ] Net: Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up
[ OK ] Terminal: line editor ready
[ OK ] Net: DHCP 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s
```

Comandi di rete (output del terminale replicato su seriale):

```text
[terminal] gemini> net
[terminal] Network  : Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up
[terminal] IPv4     : 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3 (dhcp, lease 86400 s)
[terminal] Traffic  : RX .. frames / .. bytes, TX .. frames / .. bytes, dropped ..
[terminal] ARP      : .. entries, rx .., tx ..
[terminal] Protocols: ICMP rx .. tx .., UDP rx .. tx .., TCP rx .. tx ..
[terminal] Service  : HTTP on TCP 8080 (.. requests served)
[terminal] Firewall : default allow, .. rules, allowed .., blocked ..

[terminal] gemini> ping 10.0.2.2 3
[terminal] PING 10.0.2.2: 24 data bytes
[terminal] 24 bytes from 10.0.2.2: icmp_seq=1 ttl=255 time<10 ms
[terminal] 24 bytes from 10.0.2.2: icmp_seq=2 ttl=255 time<10 ms
[terminal] 24 bytes from 10.0.2.2: icmp_seq=3 ttl=255 time<10 ms
[terminal] 3 sent, 3 received, 0% loss

[terminal] gemini> dns example.com
[terminal] DNS example.com -> 172.66.147.243 (A, TTL 207 s, via 10.0.2.3)

[terminal] gemini> fetch 10.0.2.2 <porta> /index.html
[terminal] Fetching http://10.0.2.2:<porta>/index.html ...
[terminal] HTTP/1.0 200 OK (220 bytes in 2 segments)
[terminal] GEMINI-OS fetch test payload 0.5.0

[net] HTTP service: ... bytes sent to 10.0.2.2:<porta>
```

Nota: IP e TTL della risposta DNS dipendono dal resolver del host e cambiano tra un'esecuzione e l'altra (in una esecuzione precedente: `104.20.23.154`, TTL 283 s). I numeri dei contatori nel log dipendono dalla sequenza esatta di pacchetti (incluso il ritentativo SYN di QEMU slirp). Contatori finali osservati nel boot A BIOS: `Traffic: RX 41 frames / 5675 bytes, TX 37 frames / 4451 bytes, dropped 1`; `ARP: 0 entries, rx 2, tx 2`; `Protocols: ICMP rx 3 tx 3, UDP rx 6 tx 6, TCP rx 30 tx 26`; `Service: HTTP on TCP 8080 (4 requests served)`; `Firewall: 1 rules, allowed 4, blocked 1`.

Firewall e configurazione (estratto):

```text
[terminal] gemini> fw block tcp 8080
[terminal] Firewall: rule added (block tcp 8080)
[terminal] gemini> fw allow tcp 8080
[terminal] Firewall: rule added (allow tcp 8080)
[terminal] gemini> fw
[terminal] Firewall: default allow, 1 rules, allowed 2, blocked 1
[terminal] gemini> netconfig 10.0.2.16 255.255.255.0 10.0.2.2 10.0.2.3
[terminal] IPv4: 10.0.2.16/24 gateway 10.0.2.2 dns 10.0.2.3 (static, lease 0 s)
[terminal] gemini> dhcp
[terminal] DHCP: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s
```

Risultato finale:

```text
RESULT: QEMU boot test PASSED [bios] (0.5.0, x86_64, 126 checks + keyboard + terminal + filesystem + networking + persistence)
```

### Boot UEFI

Stesso script con OVMF 4M: righe `Net: Intel e1000 82540EM...` e DHCP reali, `ping`, `dns`, `fetch` `200 OK`, `fw block/allow`, `netconfig`/`dhcp`, `curl` del host verso il servizio, boot B con rete. Risultato:

```text
RESULT: QEMU boot test PASSED [uefi] (0.5.0, x86_64, 126 checks + keyboard + terminal + filesystem + networking + persistence)
```

### Avvio headless (`run-qemu.sh`)

`timeout 8 ./scripts/run-qemu.sh` (log `build/logs/run-qemu-0.5.log`): il kernel arriva a `BOOT_OK version=0.5.0`, stampa le righe `Net:` (NIC e DHCP), monta la console nel framebuffer e resta in attesa di input; il comando termina con uscita 124 perché il timeout interrompe QEMU (atteso).

### Screenshot

`docs/images/terminal-0.5.0.png` è stato ricavato da `build/screen-0.5.ppm` (dump QEMU 1280x800x32) con conversione in PNG ed è stato ispezionato visivamente: header `GEMINI-OS Terminal v0.5.0`, output di `disk`, `ls /`, `ls docs`, `cat docs/note.txt`, `net` (MAC, IP DHCP, contatori, servizio HTTP, firewall) e `ping 10.0.2.2 1` con risposta reale, footer `Milestone 0.5 | e1000 | TCP/IP stack | HTTP :8080 | GemFS v1 | ATA PIO`, cursore lime. Lo screenshot mostra solo output reale del kernel; i contatori sono quelli del momento della cattura.

## Problemi incontrati e risolti

- **Nessuna NIC nel guest:** `run-qemu.sh` usava `-nic none`. Risolto aggiungendo rete utente con `hostfwd` e `-device e1000`. Senza NIC il kernel logga `[INFO] Net: no e1000 NIC found` e continua a funzionare (percorso non coperto dal test automatico).
- **`failed to find romfile "efi-e1000.rom"`:** QEMU 8.2.2 in questo ambiente non trova il ROM iPXE della e1000. Risolto con `romfile=` vuoto nell'argomento `-device` (nessuna opzione ROM, il driver non usa iPXE).
- **Checksum e maschera subnet:** due errori nei test host durante lo sviluppo (valore atteso del checksum di esempio e calcolo broadcast). Corretti nel codice/test prima della build finale.
- **Doppio "HTTP" nel messaggio di `fetch` e `Content-Length` errato:** corretti; la risposta del servizio e il messaggio di `fetch` sono verificati dal test QEMU.
- **`curl` del host dopo `fw block`:** il `curl` non riceve risposta e va in timeout (nessun RST dal guest). Dopo `fw allow` QEMU slirp può ritrasmettere il SYN bloccato e completare una connessione in più: i contatori finali mostrano 4 richieste servite con 3 `curl` riusciti. Il test controlla i flag di blocco/allow e non il numero esatto di richieste.
- **`dns example.com` dipende dal host:** la risposta arriva dal resolver del host tramite il DNS di slirp (`10.0.2.3`). Se il host non ha DNS la risoluzione fallisce: il test controlla la forma della risposta (`DNS example.com ->` e `(A, TTL`) e accetta IP/TTL variabili.

## Non eseguito

- **VirtualBox**: assente in questo ambiente. La ISO non è stata avviata in VirtualBox e la NIC e1000 emulata da VirtualBox non è stata provata.
- **Hardware x86_64 reale** e **NIC Intel e1000 reale**: non verificati.
- **Raspberry Pi 1 / ARMv6**: non implementato, nessuna immagine o test.
- **CI GitHub Actions**: workflow aggiornato per 0.5.0; l'esecuzione su GitHub non è osservata da questo ambiente (la PR #1 risulta in attesa di check).
- **TLS/HTTPS, IPv6, frammentazione IP, UDP applicativo, DHCP renew, DNS oltre A, `fetch` HTTP/1.0 oltre il caso semplice, TCP multi-connessione, firewall con stato/in uscita**: non implementati, quindi non testati.
- **Comandi `fw remove`, errori di sintassi dei comandi rete, `ping`/`fetch` con nomi DNS, timeout ARP/DNS/DHCP, boot senza NIC, contemporaneità di client e server**: non coperti dal test QEMU (solo test host parziali di protocollo).
- **QEMU con reti isolate/tap, più guest, inoltro UDP**: non testato.
- **Desktop grafico (0.7)**: desktop «Liquid Glass» in `kernel/src/desktop/` + `desktop.rs`; `tests/desktop_qemu.py` (via `tests/desktop_qemu.sh`) passa in QEMU BIOS: **30 screenshot**, 78 marker `DESKTOP_FRAME`, 16 eventi `DESKTOP_MOUSE`, 5 superfici app, tab Network/Storage del monitor, overlay launcher/impostazioni rapide/notifiche/calendario/About, massimizza/chiudi/sovrapposizione/minimizza, modalità move (`W`) e resize (`R`), effetti ridotti verificati (`mode=reduced`), mouse PS/2 (`Mouse: PS/2 enabled on IRQ12 ... ACK ok`, `DESKTOP_POINTER x=640 y=400`): click su pillola impostazioni rapide, riga 2 (orologio 24 ore), dock Settings, riga 3 (FPS), swatch accento Cyan, trascinamento della barra del titolo (`drag_end target=move` +36,+28), ridimensionamento dal grip (`drag_end target=resize` -48,-36), minimizza e chiudi Files; handoff al terminale (`DESKTOP_EXIT` → `BOOT_OK mode=terminal`) e `DESKTOP_STATS`. Misure QEMU TCG senza KVM: init wallpaper+cache blur 206,4 ms; frame 1 114,2 ms (sfondo 3,4 ms, finestre 81,0 ms con vetro 41,9 ms, ombre 5,6 ms, titolo 7,1 ms, contenuto 27,8 ms; barra superiore 14,6 ms; dock 7,9 ms; toast 3,3 ms); frame con una finestra 89,9–114,2 ms (~9–11 fps); 200–320 ms con 3+ finestre o animazioni live; sessione: 177 frame, media 322,1 ms, `fps_cap` 3–5, CPU GUI 54%, heap 0 B, PMM 127.060 frame liberi su 131.072. Nell'ultima esecuzione (host carico) la sessione ha misurato 292 frame, media 713,5 ms, 1–2 fps: i tempi variano molto con il carico del host, mentre la correttezza del test (30 screenshot, 78 marker, 16 eventi mouse) è stabile. **Non verificati:** UEFI stabile senza timeout estesi, VirtualBox, hardware reale, mouse fisico, persistenza impostazioni. Screenshot in `build/desktop-screenshots/` (30 PNG + PPM), log in `build/logs/qemu-desktop.log`. Il terminale non è un'app del desktop: dock, launcher e Settings non hanno voci Terminale; il tasto `T` resta la scorciatoia di uscita usata dal test di handoff.

## Come riprodurre

```bash
export PATH="$HOME/tools/bin:$HOME/.cargo/bin:$PATH"   # se la toolchain non è già nel PATH
cargo fmt --all --check
cargo clippy --workspace --exclude gemini-kernel --all-targets --locked --offline -- -D warnings
cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked --offline -- -D warnings
cargo test --workspace --exclude gemini-kernel --locked --offline
./scripts/build-iso.sh
bash -n scripts/*.sh tests/*.sh
GEMINI_SCREENSHOT=build/screen-0.5.ppm ./tests/boot_qemu.sh
OVMF_CODE="$HOME/tools/sysroot/usr/share/OVMF/OVMF_CODE_4M.fd" \
OVMF_VARS="$HOME/tools/sysroot/usr/share/OVMF/OVMF_VARS_4M.fd" \
  ./tests/boot_qemu.sh uefi
```

Requisiti aggiuntivi per i test QEMU 0.5: `python3` (server HTTP locale) e `curl` (prova del servizio 8080). Le porte sono scelte a caso in `20000..60000`; si possono forzare con `GEMINI_HOSTFWD_PORT` e `GEMINI_HTTP_PORT`. Output dei test in `build/test-0.5-bios.out` e `build/test-0.5-uefi.out`, log seriali in `build/logs/`. Il flusso CI (`.github/workflows/ci.yml`) esegue gli stessi passi su `ubuntu-24.04` e pubblica ISO, manifest, screenshot (`terminal-0.5.0.png`) e log di boot A/B. La CI GitHub non è stata osservata in questo ambiente.
