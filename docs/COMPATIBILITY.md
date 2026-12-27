# Matrice di compatibilità

Stato verificato per la versione **0.5.0** con il lavoro **0.6-A1** (non rilasciato) (25 dicembre 2026). "Verificato" significa che il test indicato è stato eseguito davvero in questo ambiente e il risultato è in [TESTING.md](TESTING.md). VirtualBox, hardware reale, Raspberry Pi 1 e CI GitHub **non sono stati verificati**.

## Piattaforme

| Piattaforma | Avvio | Stato | Prova |
|---|---|---|---|
| QEMU x86_64, BIOS (SeaBIOS), 256 MiB | ISO avviabile, Limine 12.12.0 | **Verificato** | `tests/boot_qemu.sh`: 135 controlli + tastiera + terminale + filesystem + rete + persistenza, due avvii |
| QEMU x86_64, UEFI (OVMF 4M), 512 MiB | ISO avviabile, Limine 12.12.0 | **Verificato** | `tests/boot_qemu.sh uefi`: 135 controlli + tastiera + terminale + filesystem + rete + persistenza, due avvii |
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
| Anteprima desktop 0.7 (`kernel/src/desktop.rs`: finestre, taskbar, file manager, monitor, impostazioni, AI Assistant) | Verificato in QEMU BIOS | 5 screenshot, navigazione da tastiera, ritorno al terminale (`DESKTOP_EXIT` → `BOOT_OK mode=terminal`) |
| Canali capacità IPC + supervisore 0.6-A2 (`kernel/src/ipc.rs`, `kernel/src/proc/`, `services/ai-service/`) | Verificato in QEMU BIOS | canale handle/capability, `ai-service` ELF separato pid=3, `ipc status`/`echo` end-to-end, contatori sent/recv/waits/wakes |
| Servizio HTTP/1.0 su TCP 8080 | Verificato | `curl` del host via `hostfwd`, corpo reale con stato |
| Client `fetch HOST PORT PATH` | Verificato | `HTTP/1.0 200 OK (220 bytes in 2 segments)` da server `python3` locale |
| Firewall `fw block/allow/remove tcp\|udp PORT` | Verificato per `block`/`allow` su TCP 8080 e per il comando `fw` | `fw remove` e regole UDP non coperte dal test QEMU |
| `net` contatori e stato | Verificato | contatori RX/TX, protocolli, servizio, firewall |
| 112 test host (`cargo test`) | Verificato | 14 `gemini-net`, 6 `gemini-e1000` in più |
| 0.6-A1: processi Ring 3, PML4 proprio, GDT utente, NX, stack kernel/utente | **Verificato in QEMU BIOS e UEFI** | due moduli Limine (`user-selftest`, `user-fault`), logger `[user:<pid>]` |
| 0.6-A1: scheduler preemptivo round-robin, quantum 20 ms | **Verificato in QEMU BIOS e UEFI** | due processi Ring 3 + task kernel; terminale e rete restano reattivi |
| 0.6-A1: ELF64 loader (`ET_EXEC`) e syscall `int 0x80` (exit/write/getpid/yield) | **Verificato in QEMU BIOS e UEFI** | `hello from ring 3`, `exit code=42`, PID letto via syscall |
| 0.6-A1: validazione puntatori e isolamento fault | **Verificato in QEMU BIOS e UEFI** | #PF in `user-fault` (vettore 14) termina solo il processo, nessun panico |
| 0.6-A1: 11 nuovi test host (`gemini-abi`) | Verificato | 5 ABI + 6 parser ELF; totale 123 test host |

## Funzionalità non presenti o non verificate in 0.5.0

- **Non verificate:** VirtualBox (BIOS/UEFI, disco, NIC e1000, rete utente/NAT), hardware x86_64 reale, NIC Intel reale, CI GitHub, QEMU senza NIC, QEMU con reti isolate/tap, DHCP senza server.
- **Non presenti:** TLS/HTTPS, IPv6, frammentazione IP (i frammenti sono scartati), UDP applicativo oltre DHCP/DNS, rinnovo automatico del lease DHCP, DNS oltre record A, `fetch` HTTP/1.0 senza chunked/redirect/proxy, TCP multi-connessione/ritrasmissione completa/controllo di congestione, firewall con stato o in uscita o per indirizzo, servizio HTTP in chiaro senza autenticazione.
- **Non presenti (milestone futuri parziali):** assistente AI (0.6: progettazione in [AI_SERVICE_DESIGN.md](AI_SERVICE_DESIGN.md) e 0.6-A1 fatto; mancano IPC, percorso di rete per i processi e TLS con verifica certificati), desktop grafico 0.7 solo come anteprima in QEMU BIOS (`kernel/src/desktop.rs`, `tests/desktop_qemu.sh`), ARMv6/Pi 1 (0.8), installer e immagini disco distribuite (0.9).
- **Limiti ereditati:** utente unico root, permessi solo proprietario, nessuno scheduler/userspace/syscall, disco solo primary master LBA28 (max 2 MiB per GemFS), tastiera solo US PS/2, NMI/double fault non esercitati, APIC timer/IOAPIC/SMP assenti.

## Dettaglio artefatto 0.5.0 verificato

| Campo | Valore |
|---|---|
| ISO | `build/gemini-os-0.5.0-x86_64.iso`, 5.085.184 byte (include i moduli Ring 3) |
| SHA256 ISO | `a02467d770b235361fa08fb1d50e70c2fe08a3e48838184fe4beb94d14c3d898` |
| Manifest | `build/gemini-os-0.5.0-x86_64.manifest.txt`, built_utc `2026-12-25T21:54:16Z` |
| Kernel | `target/x86_64-unknown-none/release/gemini-kernel`, 241.440 byte, entry `0xffffffff80009218` |
| SHA256 kernel | `9902bfa37951eaaa174676559a5cb060a659bacd2f40cbc3e597f08a5e6fe592` |
| ELF utente | `user-selftest` 10.488 byte (`90e09d0f…ac1d50`), `user-fault` 8.896 byte (`b907276a…239004`) |
| Disco vuoto | `build/gemini-disk-0.5.0.img`, 1.048.576 byte, SHA256 `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58` |
| Screenshot | `docs/images/terminal-0.5.0.png`, 23.870 byte, SHA256 `09c1e451906f7768cf3bb2032de2c666b78eb357a2e6648886ffd81d4c205fab` |
| Test QEMU BIOS | PASSED, 143 controlli, versione 0.5.0 + 0.6-A1 + 0.6-A2 |
| Test QEMU UEFI | PASSED, 143 controlli (flaky sotto carico WSL; con timeout 120 s) |
| Test host | 123 superati + 26 crate `cargo test` verdi |

La ISO non è firmata e non è riproducibile bit per bit.
