# Matrice di compatibilità

Stato verificato per la versione **0.5.0** (25 dicembre 2026). "Verificato" significa che il test indicato è stato eseguito davvero in questo ambiente e il risultato è in [TESTING.md](TESTING.md). VirtualBox, hardware reale, Raspberry Pi 1 e CI GitHub **non sono stati verificati**.

## Piattaforme

| Piattaforma | Avvio | Stato | Prova |
|---|---|---|---|
| QEMU x86_64, BIOS (SeaBIOS), 256 MiB | ISO avviabile, Limine 12.12.0 | **Verificato** | `tests/boot_qemu.sh`: 144 controlli + tastiera + terminale + filesystem + rete + persistenza + ring-3 userspace + ipc + sockets, due avvii |
| QEMU x86_64, UEFI (OVMF 4M), 512 MiB | ISO avviabile, Limine 12.12.0 | **Verificato** | `tests/boot_qemu.sh uefi`: 144 controlli + tastiera + terminale + filesystem + rete + persistenza + ring-3 userspace + ipc + sockets, due avvii |
| QEMU x86_64, NIC e1000 82540EM + rete utente | DHCP, ICMP, DNS, TCP, HTTP, firewall | **Verificato** | log BIOS e UEFI + server HTTP locale + `curl` del host |
| QEMU x86_64 senza NIC (`-nic none` o `-net none`) | Avvio, terminale, filesystem; riga `[INFO] Net: no e1000 NIC found` | Solo percorso di codice; non coperto dal test automatico | — |
| VirtualBox x86_64 BIOS/UEFI | — | **Non verificato** | — |
| Hardware x86_64 reale (UEFI e BIOS) | — | **Non verificato** | — |
| NIC Intel e1000 reale (hardware o VirtualBox) | — | **Non verificato** (solo e1000 emulata da QEMU) | — |
| ARMv6 / Raspberry Pi 1 Model B/B+ | — | **Non implementato**, solo analisi in [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md); nessuna immagine ARM | — |
| CI GitHub Actions | — | Workflow aggiornato; esito non osservato in questo ambiente | — |

## Funzionalità verificate in 0.5.0

| Funzionalità | Stato | Note |
|---|---|---|
| Boot BIOS e UEFI da ISO ibrida | Verificato | Limine 12.12.0, revisione protocollo 6 |
| Seriale COM1, framebuffer 1280x800x32, console 78x45 | Verificato | BIOS e UEFI |
| GDT/TSS, IDT, eccezioni `int3`/`#BP`, PIC, PIT 100 Hz, tastiera PS/2 attiva | Verificato | 31+ controlli ereditati da 0.2-0.4 |
| PMM a bitmap, paging proprio (heap 64 pagine + MMIO APIC + MMIO e1000 32 pagine), heap | Verificato | `mem`, log |
| Terminale con editor di riga, cronologia 16 voci, comandi di sistema | Verificato | `sendkey` reale |
| Disco ATA PIO LBA28 (primary master), GemFS v1, permessi, persistenza | Verificato | due avvii con lo stesso disco |
| Driver e1000 82540EM: PCI, MMIO, reset, MAC, ring RX/TX, DMA, polling | Verificato in QEMU | MAC `52:54:00:12:34:56`, link up; 6 test host |
| Stack Ethernet/ARP/IPv4/ICMP/UDP/TCP/DHCP/DNS A | Verificato in QEMU | 14 test host + log reali |
| DHCP automatico al boot e `dhcp` | Verificato | `10.0.2.15/24`, gateway `10.0.2.2`, DNS `10.0.2.3`, lease 86400 s |
| `netconfig IP MASK GATEWAY DNS` | Verificato | `10.0.2.16/24` statico, DNS `10.0.2.3`, lease 0 s; `dhcp` ripristina |
| `ping HOST [COUNT]` | Verificato | `10.0.2.2`, 3 risposte `ttl=255 time<10 ms`; boot B 1 risposta |
| `dns NAME` | Verificato | `example.com` → record A reale via `10.0.2.3` (IP e TTL variano con il resolver del host) |
| Servizio HTTP/1.0 su TCP 8080 | Verificato | `curl` del host via `hostfwd`, corpo reale con stato |
| Client `fetch HOST PORT PATH` | Verificato | `HTTP/1.0 200 OK (220 bytes in 2 segments)` da server `python3` locale |
| Firewall `fw block/allow/remove tcp\|udp PORT` | Verificato per `block`/`allow` su TCP 8080 e per il comando `fw` | `fw remove` e regole UDP non coperte dal test QEMU |
| `net` contatori e stato | Verificato | contatori RX/TX, protocolli, servizio, firewall |
| 119 test host (`cargo test`) | Verificato | 14 `gemini-net`, 6 `gemini-e1000`, 7 `gemini-ipc` in più |
| 0.6-A1: processi Ring 3, ELF64, syscall, isolamento | Verificato in QEMU BIOS/UEFI | `user-selftest`: write, exit 42; fault `#PF` (vector 14) solo per il PID 2; nessun panico |
| 0.6-A2: IPC, handle, capability, supervisore, attesa bloccante | Verificato in QEMU BIOS/UEFI | PID 3 bloccato in `recv`, `ping`/`pong`, timeout `ipc_wait` 30 ms; 7 test host `gemini-ipc` |
| 0.6-A3 parziale: socket API per processi (CAP_NET) | Verificato in QEMU BIOS/UEFI | PID 3 scarica `/index.html` via TCP da `10.0.2.2:39001` con syscall socket, exit 44; limiti: niente ritrasmissione dati/riordino/congestione |

## Funzionalità non presenti o non verificate in 0.5.0

- **Non verificate:** VirtualBox (BIOS/UEFI, disco, NIC e1000, rete utente/NAT), hardware x86_64 reale, NIC Intel reale, CI GitHub, QEMU senza NIC, QEMU con reti isolate/tap, DHCP senza server.
- **Non presenti:** TLS/HTTPS, IPv6, frammentazione IP (i frammenti sono scartati), UDP applicativo oltre DHCP/DNS, rinnovo automatico del lease DHCP, DNS oltre record A, `fetch` HTTP/1.0 senza chunked/redirect/proxy, TCP multi-connessione/ritrasmissione completa/controllo di congestione, firewall con stato o in uscita o per indirizzo, servizio HTTP in chiaro senza autenticazione.
- **Non presenti (0.6 in corso):** IPC e supervisore, socket API per processi, TCP robusto, HTTP/1.1, JSON, TLS 1.3 con verifica certificati, CSPRNG, RTC UTC, bundle CA, servizio AI `services/ai-service/` (progettazione in [AI_SERVICE_DESIGN.md](AI_SERVICE_DESIGN.md)), consenso e cronologia. Desktop grafico (0.7), ARMv6/Pi 1 (0.8), installer e immagini disco distribuite (0.9).
- **Limiti ereditati:** utente unico root, permessi solo proprietario, nessuno scheduler/userspace/syscall, disco solo primary master LBA28 (max 2 MiB per GemFS), tastiera solo US PS/2, NMI/double fault non esercitati, APIC timer/IOAPIC/SMP assenti.

## Dettaglio artefatto 0.5.0 verificato

| Campo | Valore |
|---|---|
| ISO | `build/gemini-os-0.5.0-x86_64.iso`, 5.017.600 byte |
| SHA256 ISO | `4999f5e10697bda8190d3c1ce4d29daabfa03f5550ae754038479ecb98bbeb83` |
| Manifest | `build/gemini-os-0.5.0-x86_64.manifest.txt`, built_utc `2026-12-25T16:47:15Z` |
| Kernel | `target/x86_64-unknown-none/release/gemini-kernel`, 229.368 byte, entry `0xffffffff800076b0` |
| SHA256 kernel | `084c7944ef64e8e783d71376bb0edd4b74ac1a668d4e06f13d361b9b1fbda2ad` |
| Disco vuoto | `build/gemini-disk-0.5.0.img`, 1.048.576 byte, SHA256 `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58` |
| Screenshot | `docs/images/terminal-0.5.0.png`, 23.870 byte, SHA256 `09c1e451906f7768cf3bb2032de2c666b78eb357a2e6648886ffd81d4c205fab` |
| Test QEMU BIOS | PASSED, 126 controlli, versione 0.5.0 |
| Test QEMU UEFI | PASSED, 126 controlli, versione 0.5.0 |
| Test host | 112 superati |

La ISO non è firmata e non è riproducibile bit per bit.
