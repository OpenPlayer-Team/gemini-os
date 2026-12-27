# Architettura

Questo documento descrive l'architettura **implementata** in GEMINI-OS 0.5.0. Le sezioni finali descrivono solo i milestone futuri e sono marcate come progetto.

## Principi

- **Kernel bare-metal in Rust**: niente Linux sotto, niente boot finto, niente schermate finte. Il codice che gira in QEMU è lo stesso del repository.
- **`no_std`, senza dipendenze runtime**: il kernel usa solo `core` e `alloc` (con un allocatore proprio); i crate di driver, memoria, shell e filesystem sono `no_std` e testabili su host.
- **Logica testabile separata dall'hardware**: driver e crate contengono logica pura coperta da test host; il codice kernel contiene solo l'accesso all'hardware.
- **Solo x86_64 implementato**: il supporto ARMv6/Raspberry Pi 1 è previsto per il milestone 0.8 e non esiste ancora.
- **Nessuna funzionalità dichiarata senza prova**: lo stato reale è in [COMPATIBILITY.md](COMPATIBILITY.md) e [TESTING.md](TESTING.md).

## Struttura del repository

```text
drivers/
  serial-16550/         gemini-serial: driver UART 16550 (no_std, 3 test host)
  framebuffer/          gemini-framebuffer: framebuffer 32 bpp, primitive intere AA (round rect, ombre, cerchi, linee), doppio buffering e TextGrid (no_std, 23 test host)
  keyboard-ps2/         gemini-keyboard: i8042 + decoder scancode set 1 (no_std, 7 test host)
  pit-8253/             gemini-pit: PIT 8253/8254 (no_std, 3 test host)
  ata-pio/              gemini-ata: driver ATA PIO LBA28 primary master (no_std, 6 test host)
  e1000/                gemini-e1000: registri, descrittori e helper e1000 82540EM (no_std, 6 test host)
crates/
  gemini-abi/           numeri syscall, errori, selettori utente e parser ELF64 (11 test host)
  gemini-memory/        memory map Limine, PMM bitmap, indici page table (no_std, 16 test host)
  gemini-alloc/         allocatore free-list (no_std, 8 test host)
  gemini-shell/         line editor, cronologia, parser comandi (no_std, 15 test host)
  gemini-fs/            GemFS v1: superblocco, inode, bitmap, directory, permessi (no_std, 17 test host)
  gemini-net/           stack eth, arp, ipv4, icmp, udp, tcp, dhcp, dns, firewall (no_std, 14 test host)
arch/x86_64/            linker.ld, isr.S
kernel/src/
  main.rs               entry point, sequenza di boot e loop del terminale
  bootlog.rs            log di boot copiato in una lista statica (32 righe)
  console_fb.rs         console/terminale 78x45 nel framebuffer con riga modificabile
  terminal.rs           comandi built-in del terminale (sistema, filesystem, rete)
  desktop.rs            desktop 0.7 «Liquid Glass»: entry, loop hlt+input, statistiche frame
  desktop/              wallpaper.rs (generatore + cache blur quarto di risoluzione), glass.rs (vetro, ombre, dim),
                        wm.rs (finestre, focus, z-order, transizioni, move/resize), state.rs (stato, input, stats RDTSC),
                        apps.rs (Dashboard, Files, Monitor, Settings, Assistant), panels.rs (top bar, dock, toast, overlay)
  ui.rs                 componenti UI riutilizzabili e icone vettoriali 24x24
  design.rs             Design System Liquid Glass: palette, raggi, spaziature, motion, helper
  rtc.rs                lettura CMOS RTC (data/ora), calendario e test
  disk.rs               stato del disco ATA, init, KernelDisk come BlockDevice
  fs.rs                 istanza globale GemFS e fs::with
  pci.rs                scansione PCI (0xCF8/0xCFC), ricerca e1000 8086:100E, BAR0
  net/mod.rs            stack di rete nel kernel, stato, DHCP, ping, DNS, TCP/HTTP, firewall
  net/e1000.rs          driver kernel e1000: MMIO, reset, MAC, ring RX/TX, DMA, polling
  bootui.rs             schermata di panico
  pmm.rs                PMM bitmap statica da 4 GiB
  paging.rs             page table proprie per heap, MMIO APIC, MMIO e1000 e processi U/S+NX
  proc/                 processi Ring 3, PML4 per processo, ELF loader, scheduler, syscall, uaccess
  heap.rs               #[global_allocator] con sezioni critiche
  memory.rs             setup memoria: PMM, heap, self-test
  timer.rs              tick PIT su IRQ0 e self-test
  input.rs              coda eventi tastiera
  sync.rs               sync primitive minime
  arch/x86_64/          port.rs, gdt.rs, idt.rs, pic.rs, apic.rs
services/user-selftest/ due ELF64 Ring 3 di test (`user-selftest`, `user-fault`) caricati come moduli Limine
boot/limine.conf        configurazione Limine
scripts/                build-iso.sh, make-disk.sh, run-qemu.sh
tests/boot_qemu.sh      test QEMU BIOS/UEFI a due avvii (tastiera, terminale, filesystem, rete, persistenza)
docs/                   documentazione e screenshot reali
```

## Flusso di avvio 0.5.0

```text
Firmware (BIOS o UEFI)
  └─ Limine 12.12.0 (protocollo base revision 6)
       ├─ carica boot/gemini-kernel in higher half (0xffffffff80000000)
       ├─ fornisce HHDM, framebuffer, memory map, cmdline
       └─ salta a _start → kmain
            ├─ cli, COM1 16550 (8N1, loopback self-test)
            ├─ validazione risposte Limine (base revision, firmware, framebuffer, memory map)
            ├─ console testuale framebuffer (78x45) + replay del log di boot
            ├─ GDT/TSS (CS=0x8, TR=0x18)
            ├─ IDT (256 vettori, 48 stub + stub riservato)
            ├─ PIC 8259 rimappato (vettori 32..47, maschere software)
            ├─ PMM bitmap (frame 4 KiB, prime 1 MiB riservate)
            ├─ heap: 64 pagine a 0xffffff0000000000 + self-test Vec/Box
            ├─ APIC: LINT0 ExtINT pass-through per la PIC
            ├─ PIT 100 Hz (IRQ0), tastiera PS/2 (IRQ1) e coda eventi
            ├─ scansione PCI: Intel e1000 8086:100E, BAR0 MMIO 128 KiB → finestra uncached, reset, ring RX/TX, link up
            ├─ sonda ATA PIO del primary master (IDENTIFY) → stato disco statico
            ├─ sti; self-test #BP (int3) e 10 tick PIT
            ├─ DHCP automatico (DISCOVER/OFFER/REQUEST/ACK) → IP, maschera, gateway, DNS, lease
            ├─ log Terminal: line editor ready; marker GEMINI-OS:BOOT_OK mode=terminal
            └─ main loop: sti; hlt → eventi tastiera → LineEditor → comandi → console/seriale; net::poll() a ogni risveglio
```

La sonda del disco e il bring-up della NIC avvengono prima di smascherare IRQ0/IRQ1, quindi con interrupt disabilitati. Se il disco manca il boot prosegue con una riga `[INFO]` e i comandi filesystem rispondono con `I/O error`. Se la NIC manca, il boot prosegue con `[INFO] Net: no e1000 NIC found` e i comandi di rete rispondono che la rete non è disponibile. Il DHCP usa IRQ0 (timer) per i timeout, quindi parte dopo lo `sti`; se fallisce, la riga `[WARN] Net: DHCP failed ...` lascia la configurazione vuota e si può usare `netconfig` o riprovare con `dhcp`.

## Memoria

- **HHDM**: offset `0xffff800000000000` fornito da Limine; usato per accedere alle strutture fisiche (page table, memoria map). L'HHDM non copre il MMIO dell'APIC.
- **PMM** (`kernel/src/pmm.rs`, logica in `crates/gemini-memory/src/pmm.rs`): bitmap statica di 128 KiB (32768 frame da 4 KiB = 128 MiB indirizzi → 4 GiB con 1 bit per frame), inizializzata a "occupato". Le regioni `USABLE` della memory map vengono rilasciate; le prime 1 MiB restano riservate. Allocazione con hint, `free_frame` con controllo, statistiche `free_frames`/`total_frames`.
- **Paging proprio**: `paging.rs` alloca PML4/PDPT/PD/PT dal PMM e le scrive via HHDM. L'heap occupa 64 pagine (256 KiB) a `HEAP_VIRT_BASE = 0xffffff0000000000` (slot PML4 510) con una PT dedicata. La pagina MMIO dell'APIC è mappata a `APIC_VIRT_BASE = HEAP_VIRT_BASE + 0x1000_0000` con PWT+PCD (uncached). Dopo la mappatura viene eseguita una verifica di scrittura/lettura tramite alias fisico HHDM. Le pagine heap sono RW senza NX.
- **Heap** (`crates/gemini-alloc`): free-list con header di 64 byte, split, coalescing, allineamenti arbitrari e validazione; `#[global_allocator]` in `kernel/src/heap.rs` esegue le operazioni con interrupt disabilitati (single CPU). Self-test reale nel boot: `Vec` + `Box`, somma 5050, 0 byte trattenuti. Dimensione fissa 256 KiB: esaurimento o doppio free portano a panic. Il terminale usa l'heap per il buffer di lettura (`cat`, 4096 byte) e per l'elenco di `ls` (128 voci `DirEntry`).

## CPU, interrupt e timer

- **GDT/TSS** (`arch/x86_64/gdt.rs`): 5 slot: null, kernel code 64 bit (`0x08`), kernel data (`0x10`) e descrittore TSS a 16 byte che occupa due slot (`0x18`). Il TSS ha due stack IST (IST1 per double fault, IST2 per NMI) da 8 KiB ciascuno. Caricamento con `lgdt`, far return, `ltr`, ricaricamento di `ds/es/ss`; il boot log verifica `cs` e `tr`.
- **IDT** (`arch/x86_64/idt.rs`, stub in `arch/x86_64/isr.S`): 256 vettori con gate `0x8E` (interrupt gate, DPL 0). Stub assembly per eccezioni 0..31 e IRQ 0..15; stub comune per i vettori riservati; uno stub condiviso `isr_common` salva i 15 registri generali, allinea lo stack per la ABI SysV, chiama `isr_dispatch` e ripristina tutto con `iretq`. Nota: gli stub usano la sintassi Intel richiesta da `global_asm!`.
- **Eccezioni**: `#BP` (int3) e le eccezioni da 8 a 14 sono trattate come fatali (panic); le altre eccezioni non gestite portano a panic con vettore, codice errore, RIP, CS, RFLAGS. Il panico scrive `GEMINI-OS:PANIC`, mostra la schermata di panico e ferma la CPU.
- **PIC 8259** (`arch/x86_64/pic.rs`): rimappata sui vettori 32..47, maschere tenute in software (non si rilegge l'IMR), EOI; IRQ0 (timer) e IRQ1 (tastiera) smascherati.
- **Local APIC** (`arch/x86_64/apic.rs`): usata solo per il pass-through. Limine/firmware possono lasciare l'APIC attiva con LINT0 mascherato, bloccando gli interrupt della PIC. Il driver abilita la SVR, smaschera LINT0 in modalità ExtINT (bit di maschera = bit 16 del registro LVT0) e mappa la pagina MMIO dell'APIC con le proprie page table. In QEMU: `0x00008700` in BIOS, `0x00000700` in UEFI. APIC timer, IPI e IOAPIC non sono implementati.
- **Timer** (`kernel/src/timer.rs`, `drivers/pit-8253`): PIT canale 0 in modalità 3, 100 Hz (divisore 11932), contatore `AtomicU64` incrementato su IRQ0; self-test di 10 tick (100 ms nominali) dopo lo `sti`.
- **Self-test interrupt**: `int3` viene eseguito con un gestore speciale che verifica il ritorno tramite `iretq`; il log riporta `Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel`.

## Storage e filesystem (0.4)

### Driver ATA PIO (`drivers/ata-pio`, crate `gemini-ata`)

- Bus primario: data `0x1F0`, error/features `0x1F1`, sector count `0x1F2`, LBA low/mid/high `0x1F3`-`0x1F5`, drive/head `0x1F6`, status/command `0x1F7`, alternate status/control `0x3F6`.
- Un solo disco: **primary master** (`0xA0` per `IDENTIFY`, poi `0xE0 | ((lba >> 24) & 0x0F)` per LBA28). IRQ14 disabilitato scrivendo `0x02` nel control register; il driver usa polling con limite di tentativi e `delay_400ns` (4 letture dell'alternate status).
- `probe()` esegue `IDENTIFY` (`0xEC`), scarta bus flottante (`0xFF`), firme non ATA (per esempio ATAPI: LBA mid/high diversi da zero) e dischi senza LBA; legge 256 word e ne ricava modello (word 27..46, big-endian, trim di spazi e padding), settori (word 60-61) e supporto LBA (word 49 bit 9).
- `read_sector` (`0x20`) e `write_sector` (`0x30`) trasferiscono un settore da 512 byte con `inw`/`outw` sul data port; `flush_cache` (`0xE7`) attende la fine del comando. Errori: `NoDevice`, `Timeout`, `DeviceFault`, `Unsupported`.
- La logica pura (registri LBA28 e parsing di `IDENTIFY`) è testata su host; le funzioni di port I/O sono usate solo nel kernel.

### GemFS v1 (`crates/gemini-fs`, crate `gemini-fs`)

Filesystem originale su blocchi da 512 byte, `no_std`, senza allocazioni e **senza cache**: ogni operazione legge e scrive i blocchi attraverso il trait `BlockDevice` (`block_count`, `read_block`, `write_block`, `flush`).

| Blocco | Contenuto |
|---|---|
| 0 | Superblocco: magic `GEMIFS01` (8 byte), versione (1), `block_size` (512), `block_count`, `inode_count` (64), inizio tabella inode (1), blocchi tabella inode (16), inizio bitmap (17), blocchi bitmap (1), inizio dati (18), blocchi dati, `max_file_blocks` (8) |
| 1..16 | Tabella inode: 64 inode da 128 byte, 4 per blocco. Inode 0 = root (directory, `0755`) |
| 17 | Bitmap dei blocchi dati: 1 bit per blocco, bit `i` = blocco dati `i` in uso (fino a 4096 blocchi) |
| 18.. | Blocchi dati per file e directory |

Formato di un inode (128 byte, little-endian): `used` (u8), `kind` (u8: 1 file, 2 directory), `mode` (u16), `uid` (u16), `links` (u16), `size` (u32), `blocks` (`[u32; 8]`). I campi `uid` e `links` esistono nel formato ma non sono applicati.

- **File**: fino a 8 blocchi diretti = 4096 byte; `size` è la lunghezza reale. I blocchi oltre la fine non esistono.
- **Directory**: il contenuto è una sequenza di voci da 32 byte: `inode` (u16), `name_len` (u8), `name` (`[u8; 29]`). `size` è il segnaposto più alto usato (32 byte per voce), quindi `ls` mostra per una directory la dimensione in byte delle voci, non il numero di file. Fino a 128 voci e 8 blocchi. Una voce cancellata lascia un tombstone (`inode = 0`) che viene riusato per primo; i blocchi della directory non vengono accorciati finché la directory non viene rimossa.
- **Nomi e path**: nomi di 1..29 caratteri da `A-Z a-z 0-9 . _ -`; path relativi alla root con `/`, massimo 4 componenti, niente componenti vuote; `""` e `"/"` sono la root. `.` e `..` sono nomi ordinari, non hanno significato speciale. Le chiamate accettano path con o senza `/` iniziale.
- **Capacità**: minimo 34 blocchi (14 dati), massimo 4096 blocchi (4078 dati, 2 MiB) anche se il disco è più grande. Sull'immagine da 1 MiB (2048 settori) i blocchi dati sono 2030.
- **Permessi**: 9 bit in stile Unix; `chmod` li imposta tutti, ma l'unico utente è root (uid 0) e vengono controllati solo i bit del proprietario: `0400` lettura, `0200` scrittura, `0100` esecuzione/attraversamento. File nuovi `0644`, directory nuove `0755`. Le directory richiedono `EXEC` per attraversarle e trovare un nome, `READ` per `ls`, `WRITE|EXEC` per creare/rimuovere voci; un file richiede `WRITE` per sovrascrivere e `READ` per `cat`. `stat` e `chmod` richiedono solo l'attraversamento dei parent.
- **Coerenza**: `info()` verifica magic, versione, geometria, `data_blocks == block_count - 18`, `block_count` tra 34 e 4096 e non oltre il disco; ogni operazione pubblica parte da `info()`, quindi un disco non formattato risponde `NotFormatted`. Inode, tipo, puntatori di blocco (intervallo dati) e voci directory vengono validati durante lettura, elenco e rimozione. `format()` azzera la tabella inode e la bitmap, crea la root e scrive il superblocco per ultimo; `write_file`/`mkdir`/`remove` liberano i blocchi e ripristinano l'inode se una scrittura fallisce.
- **Errori**: `FsError` con messaggi leggibili: `NotFormatted`, `Corrupt`, `IoError`, `TooSmall`, `NoSpace`, `NotFound`, `AlreadyExists`, `NotADirectory`, `IsADirectory`, `NotEmpty`, `PermissionDenied`, `InvalidName`, `NameTooLong`, `PathTooDeep`, `FileTooLarge`, `BufferTooSmall`.

### Integrazione nel kernel

- **`kernel/src/disk.rs`**: `init()` sonda il primary master una volta durante il boot e salva `AtaInfo` + `AtaDrive` in uno stato statico; `KernelDisk` implementa `BlockDevice` e esegue ogni accesso con `without_interrupts` (single CPU) traducendo gli errori ATA in `FsError::IoError`.
- **`kernel/src/fs.rs`**: istanza globale `GemFs<KernelDisk>` in `SyncUnsafeCell`; `fs::with(|fs| ...)` è l'unico accesso e restituisce `IoError` se non c'è disco.
- **`kernel/src/terminal.rs`**: i comandi filesystem eseguono operazioni reali su GemFS e replicano ogni riga su COM1 con `[terminal]`. `ls` usa un buffer heap da 128 `DirEntry`; `cat` legge al massimo 4096 byte in heap, stampa testo UTF-8 riga per riga (un file binario è segnalato come `binary data`) e tronca le righe oltre 160 caratteri (`MAX_OUTPUT`). `format` chiama `info()`: se il disco è già formattato e non c'è l'argomento `force`, rifiuta.
- **Test QEMU**: due avvii sullo stesso file disco (boot A e boot B), log separati, controlli incrociati; il disco di test è ricreato vuoto a ogni esecuzione.

## Networking e servizi (0.5)

### Driver e1000 (`drivers/e1000` + `kernel/src/net/e1000.rs`)

- **PCI** (`kernel/src/pci.rs`): meccanismo #1 con porte `0xCF8`/`0xCFC`, scansione bus 0..15, device 0..31, function 0. Cerca vendor `0x8086` device `0x100E` (Intel 82540EM, la NIC emulata da `-device e1000` di QEMU). Abilita memory space e bus master nel command register, legge BAR0 (maschera i bit di I/O, la finestra e' da 128 KiB).
- **MMIO**: la finestra del BAR viene mappata a `HEAP_VIRT_BASE + 0x2000_0000` (`0xffffff0020000000`, 32 pagine da 4 KiB) con PWT+PCD (uncached) tramite `map_mmio_page`, senza usare l'HHDM. I registri si leggono e scrivono con accessi volatili a 32 bit.
- **Inizializzazione**: reset software (`CTRL_RST`), attesa, maschera di tutti gli interrupt (`IMC=0xFFFFFFFF`, il driver usa solo polling), MAC da `RAL0/RAH0` con fallback sulla lettura EEPROM (`EERD`), azzeramento delle MTA, ring legacy: 32 descrittori RX (`RxDesc` 16 byte: addr, length, checksum, status, errors, special) e 16 descrittori TX (`TxDesc` 16 byte: addr, length, cso, cmd, status, css, special) allocati in frame PMM e scritti tramite alias HHDM; un buffer da un frame per ogni descrittore. Programma RDBAL/RDBAH/RDLEN/RDH/RDT, TDBAL/TDBAH/TDLEN/TDH/TDT, RCTL (enable, broadcast accept, buffer 2048, SECRC), TCTL (enable, pad, collision threshold, collision distance), TIPG (`10/8/6`), quindi `CTRL_SLU`.
- **RX**: `poll` controlla il bit DD dei descrittori a partire da `rx_cur`; per ogni frame letto aggiorna i contatori e restituisce il buffer al ring (`RDT`). **TX**: copia il frame nel buffer del descrittore corrente, imposta `EOP|IFCS|RS`, avanza `TDT` e attende il bit DD con limite di iterazioni. Frame troncati oltre la dimensione del buffer vengono scartati e contati in `dropped`.
- **Test host** (`gemini-e1000`): costanti, dimensione descrittori, helper MAC/EEPROM, valori di controllo.

### Stack di protocolli (`crates/gemini-net`, `no_std`, senza allocazioni)

| Modulo | Responsabilita' |
|---|---|
| `checksum` | somma a 16 bit in complemento a uno (RFC 1071), usata da IPv4, ICMP, UDP e TCP |
| `eth` | frame Ethernet II, parsing e costruzione header (MAC, tipo `0x0800` IPv4, `0x0806` ARP) |
| `arp` | richiesta e risposta ARP per IPv4, cache da 8 voci con sostituzione round-robin |
| `ipv4` | header IPv4 da 20 byte, versione/IHL, lunghezza totale, TTL (0 rifiutato), protocollo, checksum; i frammenti (MF o offset non zero) vengono scartati; costruzione con IP sorgente/destinazione e checksum |
| `icmp` | echo request e echo reply (tipo 8/0), checksum, identificativo, sequenza e dati |
| `udp` | header da 8 byte, checksum con pseudo-header IPv4, parsing e costruzione |
| `tcp` | header da 20 byte (porta, seq, ack, offset, flag SYN/ACK/FIN/RST/PSH, finestra 4096, checksum con pseudo-header), parsing e costruzione; lo stato della connessione e' nel kernel |
| `dhcp` | costruzione DISCOVER/REQUEST (UDP 68→67, broadcast) e parsing OFFER/ACK con opzioni 53 (tipo), 54 (server id), 1 (maschera), 3 (gateway), 6 (DNS), 51 (lease) |
| `dns` | query A con RD, parsing risposta (header, domanda, risposta, compressione nomi con puntatori, salto CNAME, sezione A, RCODE) |
| `firewall` | tabella da 8 regole (azione allow/block, protocollo TCP/UDP, porta destinazione), prima regola corrispondente, default allow, contatori `allowed`/`blocked` |

### Integrazione nel kernel (`kernel/src/net/mod.rs`)

- **Stato**: `SyncUnsafeCell<Option<NetState>>` con configurazione IPv4 (indirizzo, maschera, gateway, DNS, lease, modo `dhcp`/`static`), MAC, contatori RX/TX/drop, contatori protocolli, cache ARP, stato del servizio TCP 8080 (listen, connessione, buffer), stato del client TCP (`fetch`), firewall e contatori HTTP. Tutto gira in single-core con interrupt disabilitati attorno agli accessi critici; i buffer di frame sono locali o statici, senza heap.
- **`init()`**: scansione PCI, bring-up e1000, MAC e link; chiamata prima di smascherare IRQ0/IRQ1. **`poll()`**: svuota il ring RX, smista i frame (ARP, IPv4/ICMP echo reply verso il ping in attesa, UDP verso DHCP o DNS in attesa, TCP verso il servizio 8080 o il client `fetch`), gestisce il servizio HTTP e ritrasmette se necessario. Viene chiamato nel main loop e dentro i cicli di attesa dei comandi di rete.
- **DHCP client**: al boot e con `dhcp` invia DISCOVER broadcast, aspetta OFFER, invia REQUEST, aspetta ACK; salva IP, maschera, gateway, DNS, server id e lease (`10.0.2.15/24`, gateway `10.0.2.2`, DNS `10.0.2.3`, lease 86400 s in QEMU). `netconfig IP MASK GATEWAY DNS` imposta la configurazione statica (lease 0 s).
- **ARP**: prima di inviare a un IP della subnet chiede il MAC con ARP; il gateway si usa per indirizzi fuori subnet. La cache ha 8 voci e si aggiorna con le risposte e con i frame in ingresso.
- **`ping HOST [COUNT]`**: risolve l'host (IP o nome via DNS), invia echo request (id `0x4745`, 24 byte di dati) e aspetta le echo reply, stampando `ttl` e tempo in tick (sotto 10 ms: `time<10 ms`).
- **`dns NAME`**: invia la query A al server DNS configurato e stampa `DNS <nome> -> <ip> (A, TTL <n> s, via <server>)`.
- **Servizio HTTP/1.0 su TCP 8080**: listen passivo (SYN → SYN-ACK → ACK → richiesta fino a `\r\n\r\n` → risposta `200 OK` con `Content-Length` e corpo reale: versione, MAC, IPv4, gateway, DNS, contatori RX/TX, richieste servite → FIN). Il firewall viene consultato sul SYN in ingresso; una regola `block` scarta il pacchetto e incrementa `blocked`. Un solo client alla volta.
- **`fetch HOST PORT PATH`**: client TCP attivo (ARP, SYN, SYN-ACK, ACK, `GET <path> HTTP/1.0` con `Host`, lettura della risposta fino a FIN o fine dati, stampa della riga di stato, del `Content-Length`, del corpo decodificato in testo e del numero di segmenti).
- **Comandi**: `net` (riepilogo NIC, IPv4, traffico, ARP, protocolli, servizio, firewall), `netconfig`, `dhcp`, `ping`, `dns`, `fetch`, `fw [block|allow|remove] tcp|udp PORT`. L'output va alla console e al seriale con `[terminal]`; il servizio logga `[net] HTTP service: ...` su COM1.

### Limiti della rete 0.5

- Solo IPv4, niente IPv6 e niente frammentazione IP (i frammenti sono scartati).
- Nessun TLS/HTTPS, nessuna autenticazione: il servizio 8080 e il client `fetch` sono in chiaro.
- UDP solo per DHCP e DNS; un solo client e un solo server TCP alla volta, senza ritrasmissione completa, controllo di congestione, finestra dinamica o opzioni TCP.
- DNS solo record A e un server; `fetch` solo HTTP/1.0 senza chunked, redirect o proxy.
- DHCP senza rinnovo automatico e senza riconfigurazione al cambio link; il lease viene solo registrato.
- Firewall solo in ingresso sulla porta TCP 8080, senza stato, senza filtro in uscita e senza regole per indirizzo.
- I comandi di rete bloccano il terminale con polling fino a timeout se la rete non risponde.

## Input, terminale e console

- **Tastiera** (`drivers/keyboard-ps2`): inizializza il controller i8042 (IRQ1 smascherato, traduzione scancode set 2 → set 1, scanning abilitato, LED spenti), riceve i byte su IRQ1, decodifica scancode set 1 in `KeyEvent` (lettere, cifre, simboli, Shift, Caps Lock, Enter, Backspace, Delete, Left, Right, Up, Down, Home, End, tastierino esteso). Layout US.
- **Coda eventi** (`kernel/src/input.rs`): ring buffer statico da 64 eventi riempito dall'IRQ1 e svuotato dal main loop; overflow registrato e ignorato.
- **Editor di riga e cronologia** (`crates/gemini-shell`): `LineEditor` tiene la riga (massimo 69 caratteri ASCII stampabili), la posizione del cursore e la cronologia (16 voci, in memoria). Supporta inserimento in mezzo alla riga, Backspace, Delete, frecce sinistra/destra, Home, End; Up/Down scorrono la cronologia e Down dopo l'ultima voce ripristina la bozza. La cronologia salta righe vuote e duplicati consecutivi, scarta la voce più vecchia quando è piena e registra il comando prima di eseguirlo. `parse_command` separa nome e argomenti (testo restante senza spazi ai bordi).
- **Console** (`kernel/src/console_fb.rs` + `TextGrid` in `drivers/framebuffer/src/text.rs`): griglia 78x45, font 8x8 scala 2, 1280x800. Prompt `gemini> `, riga di input modificabile senza a capo (`update_input` cancella 69 celle dopo il prompt, riscrive il testo e posiziona il cursore), output dei comandi, scrolling; header, footer, cursore lime e righe di boot `[ OK ]`/`[INFO]`/`[WARN]`. Ogni Invio scrive sul seriale `[gemini] Console input: "..."`.
- **Terminale** (`kernel/src/terminal.rs`): esegue solo comandi built-in del kernel. Comandi di sistema: `help`, `mem` (frame PMM liberi/totali e heap), `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`. Comandi filesystem: `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH`. Comandi di rete: `net`, `netconfig IP MASK GATEWAY DNS`, `dhcp`, `ping HOST [COUNT]`, `dns NAME`, `fetch HOST PORT PATH`, `fw [block|allow|remove] tcp|udp PORT`. Un comando sconosciuto stampa un messaggio con il nome e il suggerimento `help`. Ogni riga di output va alla console e al seriale con il prefisso `[terminal]`. `clear` azzera la griglia, stampa il banner e un nuovo prompt. Nessun programma esterno.
- **Desktop 0.7 «Liquid Glass»** (`kernel/src/desktop.rs`, `kernel/src/desktop/`, `kernel/src/ui.rs`, `kernel/src/design.rs`, `kernel/src/rtc.rs`): compositore nativo `no_std` sul framebuffer 1280x800. All'avvio `wallpaper::init` genera il wallpaper aurora in fixed-point intero, lo sfoca a 320x200 con box blur separabile a due passate (raggio 5 in coordinate di quarto) e ricampiona entrambi in cache native `WALL`/`BLUR` (stime: ~8 MB BSS). `glass::panel` compone il vetro per pixel mescolando il backdrop sfocato con tinta (opacità 50–90%), sheen superiore e bordo speculare; `glass::floater` aggiunge l'ombra morbida (SDF intera con radice intera); `wm.rs` gestisce fino a 5 finestre con z-order, focus, transizioni animate (apertura, chiusura, minimizzazione, massimizzazione, ripristino) e move/resize da tastiera. `Shell::render` disegna su un back buffer RAM statico da 4 MiB (`with_backing`) e presenta il frame finito con `present_from` (copia per righe), quindi lo schermo non mostra mai frame a metà. Tutte le primitive per-pixel del framebuffer usano aritmetica intera/fixed-point (round rect con copertura 4x4 in 1/8 px, SDF 1/16 px, isqrt intera) perché sotto QEMU TCG il floating point è emulato in software. Statistiche reali misurate con RDTSC calibrato su due tick PIT consecutivi (`DESKTOP_WALLPAPER`, `DESKTOP_FRAME`, `DESKTOP_PROFILE`, `DESKTOP_STATS`); modalità «effetti ridotti» senza blur, ombre né animazioni; impostazioni solo in RAM. **Mouse**: `drivers/mouse-ps2` inizializza la porta ausiliaria i8042 (IRQ12, clock ausiliario, `0xF6`/`0xF4`); `kernel/src/input.rs` smista i byte dallo status bit 5 (AUX) tra tastiera e mouse e l'IRQ12 (vettore 44, IRQ2 slave smascherato) consegna movimento e pulsanti al desktop; `state::handle_mouse` sposta il cursore (clamp al framebuffer), gestisce click (focus, controlli delle finestre, dock, barra superiore, overlay, righe Settings, tab Monitor, righe Files, tile Dashboard) e trascinamento (barra del titolo per spostare, grip in basso a destra per ridimensionare); `panels::draw_cursor` disegna la freccia 12x18 dopo overlay e hint.

## Moduli

| Componente | Ruolo | Test host |
|---|---|---|
| `drivers/serial-16550` (`gemini-serial`) | UART 16550 COM1 | 3 |
| `drivers/framebuffer` (`gemini-framebuffer`) | framebuffer 32 bpp, primitive intere AA, ombre, glass, doppio buffering, `TextGrid` | 23 |
| `drivers/keyboard-ps2` (`gemini-keyboard`) | i8042 + decoder scancode set 1 | 7 |
| `drivers/mouse-ps2` (`gemini-mouse`) | porta ausiliaria i8042/IRQ12 + decoder pacchetti a 3 byte | 6 |
| `drivers/pit-8253` (`gemini-pit`) | calcolo divisore PIT | 3 |
| `drivers/ata-pio` (`gemini-ata`) | ATA PIO LBA28 primary master e parsing `IDENTIFY` | 6 |
| `drivers/e1000` (`gemini-e1000`) | registri, descrittori e helper e1000 82540EM | 6 |
| `crates/gemini-memory` | memory map, PMM bitmap, indici page table | 16 |
| `crates/gemini-alloc` | allocatore free-list | 8 |
| `crates/gemini-shell` | line editor, cronologia, parser comandi | 15 |
| `crates/gemini-fs` (`gemini-fs`) | GemFS v1: superblocco, inode, bitmap, directory, permessi | 17 |
| `crates/gemini-net` (`gemini-net`) | stack eth, arp, ipv4, icmp, udp, tcp, dhcp, dns, firewall | 14 |
| `kernel` | boot, paging, heap, interrupt, timer, input, RTC, disco, fs, PCI, e1000, stack di rete, servizi, terminale, console, desktop 0.7 | — (testato in QEMU) |

## Scelte e limiti attuali

- **Una CPU sola**: niente SMP. Il main loop usa `sti; hlt` e consuma la coda di input; lo scheduler 0.6-A1 è single-core e commuta sui frame IRQ0 con quantum di 20 ms.
- **Ring 0 + Ring 3 (0.6-A1)**: il kernel e il terminale restano in Ring 0; due processi di test girano in Ring 3 con PML4 proprio, U/S, NX e syscall `int 0x80` validata. Non esistono ancora IPC, capability, socket per processi né servizio AI.
- **Heap fisso**: 256 KiB, senza crescita. La memoria dei frame liberi oltre i 4 GiB non è indirizzabile dal PMM bitmap attuale.
- **Tastiera PS/2 soltanto**: nessun driver USB HID, nessun layout diverso da US.
- **Terminale limitato**: comandi built-in del kernel, nomi sensibili alle maiuscole, nessun quoting/pipe/redirezione, cronologia non persistente, riga di 69 caratteri senza a capo. Le righe di output del terminale sono limitate a 160 caratteri (troncate).
- **Disco singolo e minimale**: solo ATA PIO primary master, LBA28, polling, un settore per comando; nessun DMA, IRQ14, LBA48, ATAPI, slave o secondo canale. Gli accessi bloccano gli interrupt durante il PIO.
- **GemFS v1 minimale**: nessun journal, cache, fsck, cifratura, link simbolici o hard link, mount multipli, utenti diversi da root, ACL. I permessi coprono solo i bit del proprietario. I file sono al massimo 4096 byte, 64 inode, 128 voci per directory, path fino a 4 componenti, 2 MiB massimi di filesystem. Dopo una scrittura ogni operazione fa `flush` del disco; un'interruzione a metà scrittura può lasciare il filesystem incoerente e richiedere `format force`.
- **Framebuffer 1280x800 in QEMU**: la console si adatta in righe/colonne alla geometria; altri formati sono gestiti dal driver ma non provati in QEMU.
- **Panico non recuperabile**: il sistema si ferma.
- **Rete in Ring 0 e limitata**: lo stack gira dentro il kernel, single-core, con polling; niente TLS, IPv6, frammentazione, rinnovo DHCP, firewall con stato o in uscita; un solo servizio HTTP in chiaro e un solo client TCP alla volta. Dettagli in [SECURITY.md](SECURITY.md).
- **Desktop 0.7 in anteprima**: compositore a finestre gestito da tastiera (nessun mouse), impostazioni desktop solo in memoria, wallpaper e cache blur dimensionati a 1280x800 (fallback a gradiente per altre risoluzioni), font ASCII 8x8. **Nessuna AI reale**: l'app Assistant mostra solo fatti del servizio Ring 3 e una checklist; non esistono codice o schermate finte per i provider.

## Progetto per i prossimi milestone

Le voci seguenti sono **pianificate, non implementate**:

- **0.6 Assistente AI**: servizio userspace separato dal kernel, provider Ollama e Google Gemini, selettore provider, streaming, cronologia. Progettazione in [AI_SERVICE_DESIGN.md](AI_SERVICE_DESIGN.md). Il 0.6-A1 ha introdotto scheduler/processi/syscall/ELF loader (verificati in QEMU); mancano IPC, socket API per processi, TCP robusto, HTTP/1.1 streaming, JSON, TLS 1.3 con verifica certificati, CSPRNG, RTC e CA root store.
- **0.7 Desktop** — **anteprima implementata** (vedi [ROADMAP.md](ROADMAP.md) e `kernel/src/desktop/`): restano da verificare VirtualBox, hardware reale, UEFI stabile, mouse e persistenza delle impostazioni; l'AI reale resta in 0.6-B.
- **0.8 ARMv6**: porting su Raspberry Pi 1 (ARM1176JZF-S), immagine microSD; vedi [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md).
- **0.9 Installer**: immagini per ISO, disco virtuale e microSD con checksum.
- **1.0**: solo dopo tutti i test previsti.
