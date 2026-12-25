# Report di test — GEMINI-OS 0.2.0

Data dell'esecuzione: **2026-12-25** (UTC). Questo report riporta solo test realmente eseguiti in questo ambiente. Tutto ciò che non è stato eseguito è elencato in "Non eseguito".

## Ambiente

| Voce | Valore |
|---|---|
| Host | Ubuntu 24.04.5 LTS, x86_64, 2 vCPU, 4 GiB RAM, container senza root/sudo |
| Rust | `rustc 1.101.0 (4fe83d837 2026-12-22)`, `cargo 1.101.0`, target `x86_64-unknown-none` |
| Limine | 12.12.0 (archivio `limine-binary.tar.xz`, SHA256 `112c67884dcd7c9d3c2305fa039776915ac1bd7d3eb971cb3e744ebb9218ad30`) |
| xorriso | 1.5.6 |
| QEMU | 8.2.2 (pacchetto Ubuntu 1:8.2.2+ds-0ubuntu1), avviato senza `-enable-kvm` |
| OVMF | 2024.02-2 (solo per il test UEFI) |
| Python | 3.12.3 (usato solo per una diagnosi manuale; gli script e i test non lo richiedono) |

Nota sull'ambiente: il container non aveva root né QEMU/xorriso preinstallati. QEMU, xorriso, le librerie e OVMF sono stati estratti da pacchetti Ubuntu in una directory utente e resi disponibili tramite wrapper nel `PATH` (`QEMU=...`); gli script del repository non contengono percorsi specifici dell'ambiente. La CI GitHub installa gli stessi strumenti con `apt-get` su `ubuntu-24.04`.

## Risultati

| # | Verifica | Comando | Esito |
|---|---|---|---|
| 1 | Formattazione | `cargo fmt --all -- --check` | **PASS** (exit 0) |
| 2 | Clippy crate host | `cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings` | **PASS** (exit 0) |
| 3 | Clippy kernel (target bare-metal) | `cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings` | **PASS** (exit 0) |
| 4 | Test host | `cargo test --workspace --exclude gemini-kernel --locked` | **PASS** — 52 test superati, 0 falliti |
| 5 | Build kernel + ISO | `./scripts/build-iso.sh` | **PASS** |
| 6 | Boot QEMU BIOS | `GEMINI_SCREENSHOT=build/screen-0.2.ppm ./tests/boot_qemu.sh` | **PASS** — 31 controlli + tastiera + scrolling |
| 7 | Boot QEMU UEFI | `OVMF_CODE=... OVMF_VARS=... ./tests/boot_qemu.sh uefi` | **PASS** — 31 controlli + tastiera + scrolling |
| 8 | Schermata della console | `screendump` QEMU → `docs/images/console-0.2.0.png` | **PASS** — 1280x800, 27.429 byte |
| 9 | Boot interattivo headless | `timeout 8 ./scripts/run-qemu.sh` | **PASS** — avvio completo e marker `BOOT_OK`; uscita 124 per timeout (atteso) |
| 10 | Sintassi script | `bash -n scripts/*.sh tests/*.sh` | **PASS** (exit 0) |

### Dettaglio test host (52 test)

- `gemini-alloc`: 8 test (init e allineamento, alloc/free con scrittura, allineamenti 1..512, split e riuso, coalescing in entrambi gli ordini, richieste fuori dimensione e recupero, free invalidi/doppi, sequenza stress deterministica di 2000 operazioni).
- `gemini-framebuffer`: 16 test (7 del driver: configurazioni, packing RGB/BGR, clipping, bounds, glifi, non ASCII; 9 del `TextGrid`: stili, wrap a fine colonna, newline con scroll, `scroll_up`, backspace senza cancellare il prompt, tab, caratteri non stampabili, `clear`, griglia 0x0).
- `gemini-keyboard`: 6 test (lettere/cifre/simboli, Shift, Caps Lock, tasti estesi, codici ignorati, byte di configurazione controller).
- `gemini-memory`: 16 test (6 memory map, 7 PMM bitmap: range, riuso, doppio free, reserve, capacità, range ostili, helper; 3 indici page table e indirizzi canonici).
- `gemini-pit`: 3 test (divisori standard, frequenze fuori range, frequenza reale).
- `gemini-serial`: 3 test (divisori di baud, baud non validi, CRLF).

### Artefatti della build verificata

```text
artifact: gemini-os-0.2.0-x86_64.iso
version: 0.2.0
target: x86_64 (Limine protocol, base revision 6)
bootloader: Limine 12.12.0
iso_filesystem: ISO 9660 + Rock Ridge + Joliet + El Torito (BIOS/UEFI) + HFS+
size_bytes: 4921344
sha256: b2c309cd4d901e807646d5c83e2a49e9dbe5172cce1d19ae5bea8292bfd8b0ac
built_utc: 2026-12-25T14:48:20Z
```

Kernel ELF (`target/x86_64-unknown-none/release/gemini-kernel`): 131.408 byte, SHA256 `5df484463caac14c39a4d6393e1a02fecd0bf1a1cf154e627c9e9350adc74e5c`, ELF64 `ET_EXEC`, macchina AMD x86-64, entry `0xffffffff80002fda`, 4 segmenti `PT_LOAD`.

La ISO non è riproducibile bit per bit: ogni build genera nuovi timestamp e quindi un nuovo SHA256. I valori sopra sono quelli della build su cui sono stati eseguiti i test 6-9.

### Log seriale — QEMU BIOS (`build/logs/qemu-boot.log`, estratto)

```text
[gemini] Serial COM1: 16550 UART, 115200 8N1, loopback passed
[gemini] Limine handoff: Limine 12.12.0, protocol base revision 6
[gemini] Kernel cmdline: gemini.mode=console
[gemini] Firmware: x86 BIOS
[gemini] Framebuffer: 1280x800, pitch 5120, 32 bpp RGB
[gemini] HHDM: direct map offset 0xffff800000000000
[gemini] Memory map: 17 regions, 254 MiB usable in 3 ranges
[gemini] CPU: GDT loaded (CS=0x8), TSS active (TR=0x18)
[gemini] CPU: IDT loaded (256 vectors, limit 4095)
[gemini] PIC: 8259 remapped to vectors 32-47
[gemini] PMM: bitmap, 65012 of 65361 frames free (253 MiB)
[gemini] Paging: 64 pages mapped at 0xffffff0000000000 (own PT)
[gemini] Heap: 256 KiB free-list, Vec/Box self-test OK (sum 5050, leaked 0 B)
[gemini] APIC: LINT0 ExtINT unmasked (0x00008700) for PIC pass-through
[gemini] Timer: PIT channel 0 at 100 Hz armed (divisor 11932)
[gemini] Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok
[gemini] Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel
[gemini] Timer: tick self-test passed (10 IRQ0 ticks)
[gemini] Kernel: GEMINI-OS 0.2.0 x86_64, interrupts active
GEMINI-OS:BOOT_OK version=0.2.0 arch=x86_64 mode=console
[gemini] Console input: "gemini"
```

Dopo `Console input: "gemini"` il test invia 30 Invio: il log contiene 30 righe `[gemini] Console input: ""` (omesse qui; 32 righe `Console input` in totale) e infine `[gemini] Console input: "ok"`. Le 30 righe vuote portano la console oltre le 45 righe della griglia e verificano lo scrolling reale; `ok` conferma che la console risponde ancora dopo lo scroll.

### Log seriale — QEMU UEFI (`build/logs/qemu-boot-uefi.log`, estratto)

```text
BdsDxe: loading Boot0001 "UEFI QEMU DVD-ROM QM00005 " from PciRoot(0x0)/Pci(0x1F,0x2)/Sata(0x2,0xFFFF,0x0)
BdsDxe: starting Boot0001 "UEFI QEMU DVD-ROM QM00005 " from PciRoot(0x0)/Pci(0x1F,0x2)/Sata(0x2,0xFFFF,0x0)
[gemini] Serial COM1: 16550 UART, 115200 8N1, loopback passed
[gemini] Limine handoff: Limine 12.12.0, protocol base revision 6
[gemini] Kernel cmdline: gemini.mode=console
[gemini] Firmware: EFI64
[gemini] Framebuffer: 1280x800, pitch 5120, 32 bpp RGB
[gemini] HHDM: direct map offset 0xffff800000000000
[gemini] Memory map: 34 regions, 465 MiB usable in 9 ranges
[gemini] CPU: GDT loaded (CS=0x8), TSS active (TR=0x18)
[gemini] CPU: IDT loaded (256 vectors, limit 4095)
[gemini] PIC: 8259 remapped to vectors 32-47
[gemini] PMM: bitmap, 119084 of 130679 frames free (465 MiB)
[gemini] Paging: 64 pages mapped at 0xffffff0000000000 (own PT)
[gemini] Heap: 256 KiB free-list, Vec/Box self-test OK (sum 5050, leaked 0 B)
[gemini] APIC: LINT0 ExtINT unmasked (0x00000700) for PIC pass-through
[gemini] Timer: PIT channel 0 at 100 Hz armed (divisor 11932)
[gemini] Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok
[gemini] Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel
[gemini] Timer: tick self-test passed (10 IRQ0 ticks)
[gemini] Kernel: GEMINI-OS 0.2.0 x86_64, interrupts active
GEMINI-OS:BOOT_OK version=0.2.0 arch=x86_64 mode=console
[gemini] Console input: "gemini"
```

Anche in UEFI il test invia 30 Invio e poi `ok` (32 righe `Console input` in totale); esito 31 controlli + tastiera + scrolling.

### Controlli automatici (uguali per BIOS e UEFI, 31 voci)

Presenza di: `GEMINI-OS:BOOT_OK version=0.2.0 arch=x86_64 mode=console`, handoff Limine con base revision 6, cmdline, firmware atteso, loopback COM1, framebuffer 32 bpp RGB, HHDM, memory map con MiB utilizzabili, `CPU: GDT loaded (CS=0x8), TSS active (TR=0x18)`, `CPU: IDT loaded (256 vectors, limit 4095)`, rimappatura PIC, `APIC: LINT0 ExtINT unmasked (0x` e `for PIC pass-through`, PMM con frame liberi, paging 64 pagine a `0xffffff0000000000`, heap 256 KiB con self-test 5050/0 B, PIT 100 Hz (divisore 11932), tastiera PS/2 attiva con ACK, `Interrupts: IF=1, #BP (int3) self-test passed, iretq resumed kernel`, `Timer: tick self-test passed (10 IRQ0 ticks)`, kernel 0.2.0 con interrupt attivi, `Console input: "gemini"`, `Console input: "ok"`; assenza di `GEMINI-OS:PANIC`, `GEMINI-OS:BOOT_FAIL`, `WARN:`, `loopback FAILED`. Inoltre il test verifica che la tastiera e lo scrolling siano stati osservati entro il timeout (`keyboard_ok=1`, `scroll_ok=1`).

### Tastiera e scrolling nel test QEMU

Il test avvia QEMU con `-monitor telnet:127.0.0.1:<porta>,server=on,wait=off` (porta casuale; `QEMU_MONITOR_PORT` per forzarla) e invia comandi `sendkey` tramite `/dev/tcp` di bash, senza dipendenze extra:

1. attende `GEMINI-OS:BOOT_OK`;
2. invia `g e m i n i x`, `backspace`, `ret` → il kernel deve stampare `Console input: "gemini"` (verifica IRQ1, decoder scancode set 1, echo, Backspace e Invio);
3. se `GEMINI_SCREENSHOT` è impostato, esegue `screendump`;
4. invia 30 `ret` (30 righe vuote oltre le 45 righe della console) e poi `o k ret` → deve comparire `Console input: "ok"` (verifica scrolling e reattività dopo lo scroll).

### Schermata della console

`screendump` QEMU (BIOS, 1280x800, `-vga std`) → `build/screen-0.2.ppm` → `docs/images/console-0.2.0.png` (27.429 byte). Ispezionata visivamente: header `GEMINI-OS v0.2.0` con logo e etichetta `KERNEL CONSOLE | x86_64`, pannello con 18 righe di boot (`[ OK ]`/`[INFO]`), prompt `gemini> `, testo digitato `gemini`, secondo prompt con cursore lime, footer `Milestone 0.2 | GDT/IDT | PIC 8259 | PIT 100 Hz | PS/2 IRQ1 | PMM + heap`. Non è un desktop e non contiene dati inventati.

### `run-qemu.sh` (headless)

Eseguito con `timeout 8 ./scripts/run-qemu.sh` in assenza di display: log completo fino a `GEMINI-OS:BOOT_OK version=0.2.0 arch=x86_64 mode=console`, uscita 124 (timeout richiesto, il kernel resta nel loop interattivo). La modalità con finestra grafica non è stata provata (nessun display nell'ambiente).

## Problemi incontrati e risolti durante lo sviluppo

1. **Timer senza tick nonostante IF=1.** La prima versione di `pic::unmask` leggeva il registro maschera con `inb(0x21)`: sulle 8259 quella lettura restituisce l'IRR, non l'IMR, quindi il secondo `unmask` sovrascriveva il primo mascherando di nuovo IRQ0. Risolto mantenendo le maschere in software (`MASTER_MASK`/`SLAVE_MASK`).
2. **IRQ pendenti ma non consegnati alla CPU.** Con `info pic` del monitor QEMU si è visto `irr=03 imr=fc isr=00` con `RFLAGS.IF=1`: la Local APIC era attiva con LINT0 mascherato (`info lapic`: `LVT0 ... masked ExtINT`). Aggiunto il pass-through LINT0 ExtINT in `arch/x86_64/apic.rs`. Il primo tentativo di accesso all'APIC via HHDM ha causato `#PF` (vettore 14): l'HHDM di Limine non copre la pagina MMIO `0xFEE00000`. La pagina APIC è ora mappata con le page table proprie (PWT+PCD) e il bit di maschera corretto è il bit 16 di LVT0.
3. **Assembly di interrupt non compilato.** `isr.S` era in sintassi AT&T; `global_asm!` di Rust usa sintassi Intel per impostazione predefinita. File riscritto in sintassi Intel.
4. **Test tastiera Caps Lock.** Il decoder commuta Caps Lock solo sul make code; il test iniziale inviava solo il release code. Test corretto per premere di nuovo Caps Lock (make + release).

## Non eseguito (nessuna dichiarazione di riuscita)

- **VirtualBox**: non installato nell'ambiente; nessun avvio della ISO in VirtualBox (BIOS o UEFI).
- **Hardware x86_64 reale**: nessuna prova su PC fisico.
- **Raspberry Pi 1 / ARMv6**: non implementato; nessun kernel ARMv6, nessuna immagine microSD, nessun test su hardware o emulazione ARM.
- **Panic handler ed eccezioni fatali**: la schermata e il marker `GEMINI-OS:PANIC` sono compilati, ma nessun test automatico provoca un'eccezione fatale o un panico; solo `int3` (`#BP`) è esercitato.
- **NMI e double fault con stack IST**: configurati in GDT/TSS ma non provocati.
- **APIC timer, IPI, IOAPIC, SMP**: non implementati (si usa PIC + PIT).
- **Layout tastiera diverso da US** e **tastiere USB HID**: non supportati.
- **GitHub Actions**: il workflow `.github/workflows/ci.yml` è aggiornato ma non è stato eseguito su GitHub durante questa sessione; gli stessi comandi sono stati eseguiti localmente come sopra.
- **Test con chiavi API reali o provider AI**: non applicabile in 0.2.0 (nessun codice AI).
- **KVM**: QEMU ha girato senza accelerazione KVM; non è stata misurata la velocità del boot.

## Riproduzione

```bash
# prerequisiti: Rust (rustup), qemu-system-x86, xorriso, build-essential, curl, ovmf
cargo fmt --all -- --check
cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings
cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings
cargo test --workspace --exclude gemini-kernel --locked
./scripts/build-iso.sh
./tests/boot_qemu.sh
./tests/boot_qemu.sh uefi
GEMINI_SCREENSHOT=build/screen-0.2.ppm ./tests/boot_qemu.sh   # screenshot opzionale
ffmpeg -y -i build/screen-0.2.ppm docs/images/console-0.2.0.png
```

I log completi e il manifest sono prodotti in `build/` (non versionato). Il test richiede `bash` con `/dev/tcp` (supportato da bash su Ubuntu) e una porta TCP locale libera per il monitor QEMU.
