# Architettura

Questo documento descrive l'architettura **implementata** in GEMINI-OS 0.4.0. Le sezioni finali descrivono solo i milestone futuri e sono marcate come progetto.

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
  framebuffer/          gemini-framebuffer: framebuffer 32 bpp + TextGrid (no_std, 17 test host)
  keyboard-ps2/         gemini-keyboard: i8042 + decoder scancode set 1 (no_std, 7 test host)
  pit-8253/             gemini-pit: PIT 8253/8254 (no_std, 3 test host)
  ata-pio/              gemini-ata: driver ATA PIO LBA28 primary master (no_std, 6 test host)
crates/
  gemini-memory/        memory map Limine, PMM bitmap, indici page table (no_std, 16 test host)
  gemini-alloc/         allocatore free-list (no_std, 8 test host)
  gemini-shell/         line editor, cronologia, parser comandi (no_std, 15 test host)
  gemini-fs/            GemFS v1: superblocco, inode, bitmap, directory, permessi (no_std, 17 test host)
arch/x86_64/            linker.ld, isr.S
kernel/src/
  main.rs               entry point, sequenza di boot e loop del terminale
  bootlog.rs            log di boot copiato in una lista statica (32 righe)
  console_fb.rs         console/terminale 78x45 nel framebuffer con riga modificabile
  terminal.rs           comandi built-in del terminale (sistema e filesystem)
  disk.rs               stato del disco ATA, init, KernelDisk come BlockDevice
  fs.rs                 istanza globale GemFS e fs::with
  bootui.rs             schermata di panico
  pmm.rs                PMM bitmap statica da 4 GiB
  paging.rs             page table proprie per heap e MMIO APIC
  heap.rs               #[global_allocator] con sezioni critiche
  memory.rs             setup memoria: PMM, heap, self-test
  timer.rs              tick PIT su IRQ0 e self-test
  input.rs              coda eventi tastiera
  sync.rs               sync primitive minime
  arch/x86_64/          port.rs, gdt.rs, idt.rs, pic.rs, apic.rs
boot/limine.conf        configurazione Limine
scripts/                build-iso.sh, make-disk.sh, run-qemu.sh
tests/boot_qemu.sh      test QEMU BIOS/UEFI a due avvii (tastiera, terminale, filesystem, persistenza)
docs/                   documentazione e screenshot reali
```

## Flusso di avvio 0.4.0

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
            ├─ sonda ATA PIO del primary master (IDENTIFY) → stato disco statico
            ├─ sti; self-test #BP (int3) e 10 tick PIT
            ├─ log Terminal: line editor ready; marker GEMINI-OS:BOOT_OK mode=terminal
            └─ main loop: sti; hlt → eventi tastiera → LineEditor → comandi → console/seriale
```

La sonda del disco avviene prima di smascherare IRQ0/IRQ1, quindi con interrupt disabilitati. Se il disco manca il boot prosegue con una riga `[INFO]` e i comandi filesystem rispondono con `I/O error`.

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

## Input, terminale e console

- **Tastiera** (`drivers/keyboard-ps2`): inizializza il controller i8042 (IRQ1 smascherato, traduzione scancode set 2 → set 1, scanning abilitato, LED spenti), riceve i byte su IRQ1, decodifica scancode set 1 in `KeyEvent` (lettere, cifre, simboli, Shift, Caps Lock, Enter, Backspace, Delete, Left, Right, Up, Down, Home, End, tastierino esteso). Layout US.
- **Coda eventi** (`kernel/src/input.rs`): ring buffer statico da 64 eventi riempito dall'IRQ1 e svuotato dal main loop; overflow registrato e ignorato.
- **Editor di riga e cronologia** (`crates/gemini-shell`): `LineEditor` tiene la riga (massimo 69 caratteri ASCII stampabili), la posizione del cursore e la cronologia (16 voci, in memoria). Supporta inserimento in mezzo alla riga, Backspace, Delete, frecce sinistra/destra, Home, End; Up/Down scorrono la cronologia e Down dopo l'ultima voce ripristina la bozza. La cronologia salta righe vuote e duplicati consecutivi, scarta la voce più vecchia quando è piena e registra il comando prima di eseguirlo. `parse_command` separa nome e argomenti (testo restante senza spazi ai bordi).
- **Console** (`kernel/src/console_fb.rs` + `TextGrid` in `drivers/framebuffer/src/text.rs`): griglia 78x45, font 8x8 scala 2, 1280x800. Prompt `gemini> `, riga di input modificabile senza a capo (`update_input` cancella 69 celle dopo il prompt, riscrive il testo e posiziona il cursore), output dei comandi, scrolling; header, footer, cursore lime e righe di boot `[ OK ]`/`[INFO]`/`[WARN]`. Ogni Invio scrive sul seriale `[gemini] Console input: "..."`.
- **Terminale** (`kernel/src/terminal.rs`): esegue solo comandi built-in del kernel. Comandi di sistema: `help`, `mem` (frame PMM liberi/totali e heap), `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`. Comandi filesystem: `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH`. Un comando sconosciuto stampa un messaggio con il nome e il suggerimento `help`. Ogni riga di output va alla console e al seriale con il prefisso `[terminal]`. `clear` azzera la griglia, stampa il banner e un nuovo prompt. Nessun programma esterno, nessuna rete.

## Moduli

| Componente | Ruolo | Test host |
|---|---|---|
| `drivers/serial-16550` (`gemini-serial`) | UART 16550 COM1 | 3 |
| `drivers/framebuffer` (`gemini-framebuffer`) | framebuffer 32 bpp + `TextGrid` | 17 |
| `drivers/keyboard-ps2` (`gemini-keyboard`) | i8042 + decoder scancode set 1 | 7 |
| `drivers/pit-8253` (`gemini-pit`) | calcolo divisore PIT | 3 |
| `drivers/ata-pio` (`gemini-ata`) | ATA PIO LBA28 primary master e parsing `IDENTIFY` | 6 |
| `crates/gemini-memory` | memory map, PMM bitmap, indici page table | 16 |
| `crates/gemini-alloc` | allocatore free-list | 8 |
| `crates/gemini-shell` | line editor, cronologia, parser comandi | 15 |
| `crates/gemini-fs` (`gemini-fs`) | GemFS v1: superblocco, inode, bitmap, directory, permessi | 17 |
| `kernel` | boot, paging, heap, interrupt, timer, input, disco, fs, terminale, console | — (testato in QEMU) |

## Scelte e limiti attuali

- **Una CPU sola**: niente SMP, niente scheduler. Il main loop usa `sti; hlt` e consuma la coda di input.
- **Tutto in Ring 0**: non esistono processi, syscall o isolamento tra kernel e applicazioni. Il servizio AI sarà un servizio userspace separato solo dal milestone 0.6.
- **Heap fisso**: 256 KiB, senza crescita. La memoria dei frame liberi oltre i 4 GiB non è indirizzabile dal PMM bitmap attuale.
- **Tastiera PS/2 soltanto**: nessun driver USB HID, nessun layout diverso da US.
- **Terminale limitato**: comandi built-in del kernel, nomi sensibili alle maiuscole, nessun quoting/pipe/redirezione, cronologia non persistente, riga di 69 caratteri senza a capo. Le righe di output del terminale sono limitate a 160 caratteri (troncate).
- **Disco singolo e minimale**: solo ATA PIO primary master, LBA28, polling, un settore per comando; nessun DMA, IRQ14, LBA48, ATAPI, slave o secondo canale. Gli accessi bloccano gli interrupt durante il PIO.
- **GemFS v1 minimale**: nessun journal, cache, fsck, cifratura, link simbolici o hard link, mount multipli, utenti diversi da root, ACL. I permessi coprono solo i bit del proprietario. I file sono al massimo 4096 byte, 64 inode, 128 voci per directory, path fino a 4 componenti, 2 MiB massimi di filesystem. Dopo una scrittura ogni operazione fa `flush` del disco; un'interruzione a metà scrittura può lasciare il filesystem incoerente e richiedere `format force`.
- **Framebuffer 1280x800 in QEMU**: la console si adatta in righe/colonne alla geometria; altri formati sono gestiti dal driver ma non provati in QEMU.
- **Panico non recuperabile**: il sistema si ferma.
- **Nessuna rete, AI, desktop**: non esistono codice o schermate finte.

## Progetto per i prossimi milestone

Le voci seguenti sono **pianificate, non implementate**:

- **0.5 Networking e servizi**: stack TCP/IP, configurazione di rete, servizi e firewall.
- **0.6 Assistente AI**: servizio userspace separato dal kernel, provider Ollama e Google Gemini, selettore provider, streaming, cronologia; vedi [AI.md](AI.md).
- **0.7 Desktop**: interfaccia grafica moderna scura lime/viola con finestre, taskbar, terminale, file manager, impostazioni, monitor di sistema e AI Assistant; variante leggera per hardware limitato.
- **0.8 ARMv6**: porting su Raspberry Pi 1 (ARM1176JZF-S), immagine microSD; vedi [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md).
- **0.9 Installer**: immagini per ISO, disco virtuale e microSD con checksum.
- **1.0**: solo dopo tutti i test previsti.
