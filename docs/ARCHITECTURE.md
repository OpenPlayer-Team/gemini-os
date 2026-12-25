# Architettura

Questo documento descrive l'architettura **implementata** in GEMINI-OS 0.2.0. Le sezioni finali descrivono solo i milestone futuri e sono marcate come progetto.

## Principi

- **Kernel bare-metal in Rust**: niente Linux sotto, niente boot finto, niente schermate finte. Il codice che gira in QEMU è lo stesso del repository.
- **`no_std`, senza dipendenze runtime**: il kernel usa solo `core` e `alloc` (con un allocatore proprio); i crate di driver e memoria sono `no_std` e testabili su host.
- **Logica testabile separata dall'hardware**: driver e crate contengono logica pura coperta da test host; il codice kernel contiene solo l'accesso all'hardware.
- **Solo x86_64 implementato**: il supporto ARMv6/Raspberry Pi 1 è previsto per il milestone 0.8 e non esiste ancora.
- **Nessuna funzionalità dichiarata senza prova**: lo stato reale è in [COMPATIBILITY.md](COMPATIBILITY.md) e [TESTING.md](TESTING.md).

## Struttura del repository

```text
drivers/
  serial-16550/         gemini-serial: driver UART 16550 (no_std, 3 test host)
  framebuffer/          gemini-framebuffer: framebuffer 32 bpp + TextGrid (no_std, 16 test host)
  keyboard-ps2/         gemini-keyboard: i8042 + decoder scancode set 1 (no_std, 6 test host)
  pit-8253/             gemini-pit: PIT 8253/8254 (no_std, 3 test host)
crates/
  gemini-memory/        memory map Limine, PMM bitmap, indici page table (no_std, 16 test host)
  gemini-alloc/         allocatore free-list (no_std, 8 test host)
arch/x86_64/            linker.ld, isr.S
kernel/src/
  main.rs               entry point e sequenza di boot
  bootlog.rs            log di boot copiato in una lista statica (32 righe)
  console_fb.rs         console testuale 78x45 nel framebuffer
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
scripts/                build-iso.sh, run-qemu.sh
tests/boot_qemu.sh      test QEMU BIOS/UEFI con tastiera e scrolling
docs/                   documentazione e screenshot reali
```

## Flusso di avvio 0.2.0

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
            ├─ sti; self-test #BP (int3) e 10 tick PIT
            ├─ marker GEMINI-OS:BOOT_OK
            └─ main loop: sti; hlt → eventi tastiera → console → log seriale
```

## Memoria

- **HHDM**: offset `0xffff800000000000` fornito da Limine; usato per accedere alle strutture fisiche (page table, memoria map). L'HHDM non copre il MMIO dell'APIC.
- **PMM** (`kernel/src/pmm.rs`, logica in `crates/gemini-memory/src/pmm.rs`): bitmap statica di 128 KiB (32768 frame da 4 KiB = 128 MiB indirizzi → 4 GiB con 1 bit per frame), inizializzata a "occupato". Le regioni `USABLE` della memory map vengono rilasciate; le prime 1 MiB restano riservate. Allocazione con hint, `free_frame` con controllo, statistiche `free_frames`/`total_frames`.
- **Paging proprio**: `paging.rs` alloca PML4/PDPT/PD/PT dal PMM e le scrive via HHDM. L'heap occupa 64 pagine (256 KiB) a `HEAP_VIRT_BASE = 0xffffff0000000000` (slot PML4 510) con una PT dedicata. La pagina MMIO dell'APIC è mappata a `APIC_VIRT_BASE = HEAP_VIRT_BASE + 0x1000_0000` con PWT+PCD (uncached). Dopo la mappatura viene eseguita una verifica di scrittura/lettura tramite alias fisico HHDM. Le pagine heap sono RW senza NX.
- **Heap** (`crates/gemini-alloc`): free-list con header di 64 byte, split, coalescing, allineamenti arbitrari e validazione; `#[global_allocator]` in `kernel/src/heap.rs` esegue le operazioni con interrupt disabilitati (single CPU). Self-test reale nel boot: `Vec` + `Box`, somma 5050, 0 byte trattenuti. Dimensione fissa 256 KiB: esaurimento o doppio free portano a panic.

## CPU, interrupt e timer

- **GDT/TSS** (`arch/x86_64/gdt.rs`): 5 slot: null, kernel code 64 bit (`0x08`), kernel data (`0x10`) e descrittore TSS a 16 byte che occupa due slot (`0x18`). Il TSS ha due stack IST (IST1 per double fault, IST2 per NMI) da 8 KiB ciascuno. Caricamento con `lgdt`, far return, `ltr`, ricaricamento di `ds/es/ss`; il boot log verifica `cs` e `tr`.
- **IDT** (`arch/x86_64/idt.rs`, stub in `arch/x86_64/isr.S`): 256 vettori con gate `0x8E` (interrupt gate, DPL 0). Stub assembly per eccezioni 0..31 e IRQ 0..15; stub comune per i vettori riservati; uno stub condiviso `isr_common` salva i 15 registri generali, allinea lo stack per la ABI SysV, chiama `isr_dispatch` e ripristina tutto con `iretq`. Nota: gli stub usano la sintassi Intel richiesta da `global_asm!`.
- **Eccezioni**: `#BP` (int3) e le eccezioni da 8 a 14 sono trattate come fatali (panic); le altre eccezioni non gestite portano a panic con vettore, codice errore, RIP, CS, RFLAGS. Il panico scrive `GEMINI-OS:PANIC`, mostra la schermata di panico e ferma la CPU.
- **PIC 8259** (`arch/x86_64/pic.rs`): rimappata sui vettori 32..47, maschere tenute in software (non si rilegge l'IMR), EOI; IRQ0 (timer) e IRQ1 (tastiera) smascherati.
- **Local APIC** (`arch/x86_64/apic.rs`): usata solo per il pass-through. Limine/firmware possono lasciare l'APIC attiva con LINT0 mascherato, bloccando gli interrupt della PIC. Il driver abilita la SVR, smaschera LINT0 in modalità ExtINT (bit di maschera = bit 16 del registro LVT0) e mappa la pagina MMIO dell'APIC con le proprie page table. In QEMU: `0x00008700` in BIOS, `0x00000700` in UEFI. APIC timer, IPI e IOAPIC non sono implementati.
- **Timer** (`kernel/src/timer.rs`, `drivers/pit-8253`): PIT canale 0 in modalità 3, 100 Hz (divisore 11932), contatore `AtomicU64` incrementato su IRQ0; self-test di 10 tick (100 ms nominali) dopo lo `sti`.
- **Self-test interrupt**: `int3` viene eseguito con un gestore speciale che verifica il ritorno tramite `iretq`; il log riporta `Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel`.

## Input e console

- **Tastiera** (`drivers/keyboard-ps2`): inizializza il controller i8042 (IRQ1 smascherato, traduzione scancode set 2 → set 1, scanning abilitato, LED spenti), riceve i byte su IRQ1, decodifica scancode set 1 in `KeyEvent { code, pressed }` (lettere, cifre, simboli, Shift, Caps Lock, Enter, Backspace, tastierino esteso). Layout US.
- **Coda eventi** (`kernel/src/input.rs`): ring buffer statico da 64 eventi riempito dall'IRQ1 e svuotato dal main loop; overflow registrato e ignorato.
- **Console** (`kernel/src/console_fb.rs` + `TextGrid` in `drivers/framebuffer/src/text.rs`): griglia 78x45, font 8x8 scala 2, 1280x800. Prompt `gemini> `, echo dei caratteri, Backspace, Invio, a capo automatico, scrolling; linea di input limitata a 96 byte; output seriale `[gemini] Console input: "..."`. Header, footer, cursore lime e righe di boot `[ OK ]`/`[INFO]`/`[WARN]`. La console non esegue ancora comandi.

## Moduli

| Componente | Ruolo | Test host |
|---|---|---|
| `crates/gemini-serial` | UART 16550 COM1 | 3 |
| `crates/gemini-framebuffer` | framebuffer 32 bpp + `TextGrid` | 16 |
| `crates/gemini-keyboard` | i8042 + decoder scancode set 1 | 6 |
| `crates/gemini-pit` | calcolo divisore PIT | 3 |
| `crates/gemini-memory` | memory map, PMM bitmap, indici page table | 16 |
| `crates/gemini-alloc` | allocatore free-list | 8 |
| `kernel` | boot, paging, heap, interrupt, timer, input, console | — (testato in QEMU) |

## Scelte e limiti attuali

- **Una CPU sola**: niente SMP, niente scheduler. Il main loop usa `sti; hlt` e consuma la coda di input.
- **Tutto in Ring 0**: non esistono processi, syscall o isolamento tra kernel e applicazioni. Il servizio AI sarà un servizio userspace separato solo dal milestone 0.6.
- **Heap fisso**: 256 KiB, senza crescita. La memoria dei frame liberi oltre i 4 GiB non è indirizzabile dal PMM bitmap attuale.
- **Tastiera PS/2 soltanto**: nessun driver USB HID, nessun layout diverso da US.
- **Framebuffer 1280x800 in QEMU**: la console si adatta in righe/colonne alla geometria; altri formati sono gestiti dal driver ma non provati in QEMU.
- **Panico non recuperabile**: il sistema si ferma.
- **Nessuna rete, filesystem, AI, desktop**: non esistono codice o schermate finte.

## Progetto per i prossimi milestone

Le voci seguenti sono **pianificate, non implementate**:

- **0.3 Terminale e input**: terminale interattivo con comandi built-in reali, line editing (frecce, Home/End), cronologia, modo terminale; test host del parser e test QEMU con comandi.
- **0.4 Filesystem e storage**: driver disco (ATA/AHCI o virtio-blk), filesystem con permessi, test di persistenza.
- **0.5 Networking e servizi**: stack TCP/IP, configurazione di rete, servizi e firewall.
- **0.6 Assistente AI**: servizio userspace separato dal kernel, provider Ollama e Google Gemini, selettore provider, streaming, cronologia; vedi [AI.md](AI.md).
- **0.7 Desktop**: interfaccia grafica moderna scura lime/viola con finestre, taskbar, terminale, file manager, impostazioni, monitor di sistema e AI Assistant; variante leggera per hardware limitato.
- **0.8 ARMv6**: porting su Raspberry Pi 1 (ARM1176JZF-S), immagine microSD; vedi [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md).
- **0.9 Installer**: immagini per ISO, disco virtuale e microSD con checksum.
- **1.0**: solo dopo tutti i test previsti.
