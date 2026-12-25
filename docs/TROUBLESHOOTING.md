# Troubleshooting

Problemi comuni durante build, test e boot di GEMINI-OS 0.3.0.

## Build

### `error: missing required command 'xorriso'` (o `make`, `cc`, `curl`)

Installare gli strumenti: `sudo apt-get install -y build-essential curl xorriso qemu-system-x86 ovmf` (vedi [BUILD.md](BUILD.md)). `cc` e `make` servono per compilare il tool host di Limine.

### Rustup scarica la toolchain o fallisce

`rust-toolchain.toml` richiede Rust 1.101.0, i componenti `rustfmt`/`clippy` e il target `x86_64-unknown-none`. Rustup li installa al primo `cargo`. In caso di errore di rete:

```bash
rustup toolchain install 1.101.0 --profile minimal --component rustfmt,clippy --target x86_64-unknown-none
```

### `sha256sum: WARNING: 1 computed checksum did NOT match` durante la build

L'archivio Limine in `build/limine/limine-binary.tar.xz` è corrotto o incompleto. Rimuoverlo e ripetere:

```bash
rm -rf build/limine
./scripts/build-iso.sh
```

Lo script verifica lo SHA256 bloccato di Limine 12.12.0 e non accetta altri archivi.

### `cargo build` fallisce con `linker script not found`

Lo script `kernel/build.rs` cerca `arch/x86_64/linker.ld` a partire dalla directory del crate. Eseguire i comandi dalla root del repository; verificare che `arch/x86_64/linker.ld` esista.

### Errore di compilazione in `arch/x86_64/isr.S`

`global_asm!` di Rust usa la sintassi **Intel** per impostazione predefinita: gli stub in `isr.S` devono restare in sintassi Intel (niente `%` davanti ai registri, niente suffissi `q`). Un errore simile a `invalid operand` o `unknown token` indica sintassi AT&T mescolata.

### Il kernel risulta `DYN (Shared object file)` invece di `EXEC`

Controllare `.cargo/config.toml`: deve contenere `rustflags = ["-C", "code-model=kernel", "-C", "relocation-model=static"]` per `x86_64-unknown-none`. Un ELF PIE non è quello verificato per la 0.3.0.

### `cargo test --workspace` fallisce per `gemini-kernel`

Il kernel è un binario bare-metal e non ha test harness su host. Usare i comandi della CI:

```bash
cargo test --workspace --exclude gemini-kernel --locked
cargo build --locked --release -p gemini-kernel --target x86_64-unknown-none
```

### Dopo l'aggiunta di un crate: `cannot update the lock file ... because --locked was passed`

Un nuovo membro del workspace (per esempio `crates/gemini-shell`) richiede l'aggiornamento di `Cargo.lock`. Eseguire una volta senza `--locked` (senza rete se il crate non ha dipendenze esterne):

```bash
cargo test --workspace --exclude gemini-kernel --offline
```

## Terminale

### Un comando risponde `Unknown command: '...'`

I nomi dei comandi sono in minuscolo e sensibili alle maiuscole: `HELP` non è `help`. Eseguire `help` per l'elenco: `help`, `mem`, `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`. Il terminale esegue solo questi comandi built-in: non ci sono programmi esterni, pipe, redirezione o quoting.

### Le frecce o Home/End non sembrano funzionare

Le frecce, Home, End e Delete arrivano come scancode estesi PS/2 (`E0 ...`). Il decoder li gestisce; la riga deve essere più corta del limite di 69 caratteri e non va a capo. In QEMU spedire i tasti con `sendkey left`, `sendkey home`, `sendkey end`, `sendkey up`, `sendkey down`, `sendkey delete`. Con una tastiera USB o un layout diverso da US il comportamento non è supportato.

### La cronologia non sopravvive al riavvio

È voluto: la cronologia è solo in memoria (16 voci) e viene azzerata a ogni avvio. Le righe vuote e i duplicati consecutivi non vengono salvati; il comando `history` elenca le voci dalla più vecchia e registra anche se stesso.

### `clear` non cancella il log seriale

`clear` azzera solo la griglia della console e stampa il banner con un nuovo prompt. Il log seriale resta completo: è la prova usata dai test.

### La riga si ferma a 69 caratteri

È il limite dell'editor (`gemini_shell::LINE_MAX`): 8 celle di prompt più 69 caratteri fanno 77 colonne su 78, quindi la riga non va mai a capo e il cursore resta sulla stessa riga. I caratteri oltre il limite vengono ignorati.

## QEMU

### QEMU termina subito con `failed to find romfile "efi-e1000.rom"`

Un'installazione QEMU locale senza i ROM iPXE (o un wrapper che punta a una directory dati incompleta). Aggiungere `-nic none` (il test automatico e `run-qemu.sh` lo fanno già) o installare il pacchetto completo `qemu-system-x86`.

### Il test fallisce con `TIMEOUT: no BOOT_OK marker`

- Controllare il log stampato dal test (`build/logs/qemu-boot.log` o `build/logs/qemu-boot-uefi.log`): se è vuoto, il kernel non è stato caricato o è andato in crash prima di inizializzare COM1.
- Ricostruire la ISO dopo ogni modifica al codice (`./scripts/build-iso.sh`): il test usa la ISO in `build/`, non il codice sorgente.
- Assicurarsi che la ISO non sia stata modificata e che il checksum corrisponda.
- Senza KVM QEMU usa TCG: su macchine lente aumentare `QEMU_TIMEOUT=120 ./tests/boot_qemu.sh`.
- La riga `qemu-system-x86_64: terminating on signal 15` è normale: il test termina QEMU dopo aver finito i controlli.

### Il boot si ferma a `PIC: 8259 remapped to vectors 32-47`

Dopo la rimappatura degli interrupt il kernel inizializza PMM, heap, APIC e poi il PIT. Se il log si ferma qui, leggere le ultime righe: un `GEMINI-OS:PANIC` indica un'eccezione (per esempio un page fault durante la mappatura dell'APIC). Il framebuffer mostra la schermata di panico con vettore, codice errore, RIP e RFLAGS; copiare quei valori in una issue.

### `WARN: APIC: PIC pass-through failed (...)` o IRQ pendenti

Il driver APIC deve smascherare LINT0 in modalità ExtINT (bit di maschera = bit 16 di LVT0) e mappare la pagina MMIO `0xFEE00000` a `0xffffff0010000000` con PWT+PCD. Il messaggio di successo atteso è:

```text
[gemini] APIC: LINT0 ExtINT unmasked (0x00008700) for PIC pass-through
```

In UEFI il valore può essere `0x00000700`. Se compare `WARN`, la PIC può avere IRQ pendenti ma non consegnati alla CPU (`info pic` nel monitor QEMU mostra `irr` diverso da zero con `isr=00`). Controllare che il boot non sia stato modificato e allegare le righe `APIC`/`PIC` del log.

### `WARN: Timer: tick self-test FAILED` o `WARN: Timer: setup failed`

Il PIT canale 0 deve essere programmato a 100 Hz (divisore 11932). Se il self-test fallisce, IRQ0 non arriva alla CPU: verificare APIC/PIC (sopra) e usare QEMU con `-machine pc` (BIOS) o `-machine q35` (UEFI). Non aumentare il numero di tick nel test senza verificare il timer.

### `WARN: Keyboard: PS/2 enable did not get an ACK` o nessun `Console input`

Il test invia i tasti tramite il monitor QEMU (`sendkey`), che emette scancode PS/2. Se il log non mostra `Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok`, il controller i8042 non ha risposto come atteso. Se invece quella riga c'è ma manca `Console input: "gemini"`:

- il test usa il monitor telnet su `127.0.0.1` con porta casuale e `/dev/tcp` di bash: verificare che bash sia disponibile e che la porta non sia bloccata;
- forzare una porta con `QEMU_MONITOR_PORT=4555 ./tests/boot_qemu.sh` e controllare che sia libera;
- aumentare `QEMU_KEY_TIMEOUT=20 ./tests/boot_qemu.sh` su macchine lente (default 20 s per ogni attesa);
- il layout atteso è US: `sendkey` invia scancode set 1 tradotti dal controller, quindi il layout non influisce sul test.

### Il test fallisce su una fase del terminale

Il messaggio finale elenca i flag: `keyboard_ok`, `edit_ok` (freccia sinistra + inserimento → `help`), `nav_ok` (Home/End → `help`), `commands_ok` (output di `mem`, `echo`, `ticks`, `uptime`, `version`), `history_ok` (Up/Invio e `history`), `clear_ok` (`clear` e comandi successivi), `scroll_ok` (`ticks` dopo 30 righe vuote). Un flag a 0 indica che l'output atteso non è comparso entro `QEMU_KEY_TIMEOUT`. Cercare nel log stampato la fase mancante (`Console input: "..."` e righe `[terminal]`); di solito basta aumentare `QEMU_KEY_TIMEOUT` su QEMU lento. Non ridurre le attese del test senza motivo: la sequenza dipende dai tempi di ridisegno in TCG.

### `WARN: Heap: not available (...)` o panico durante il boot

Il setup memoria richiede una memory map Limine valida e almeno un blocco di 64 frame fisici per l'heap. I messaggi possibili:

- `too few memory regions` / `no usable memory`: memory map vuota o degenere;
- `not enough contiguous frames` / `PMM allocation failed`: non ci sono 64 frame fisici per l'heap;
- `heap mapping failed`: il PMM non riesce a fornire le page table per il range heap.

Con `-m 256M` (BIOS) e `-m 512M` (UEFI) il boot è verificato. Non usare RAM inferiore a 128 MiB.

### `WARN: Framebuffer: unusable (...)` o `WARN: Framebuffer: no framebuffer provided`

Il framebuffer fornito non è 32 bpp RGB o ha geometria non valida. Usare `-vga std` e la risoluzione `1280x800x32` di `boot/limine.conf`. Il driver 0.3.0 accetta solo 32 bpp, modello RGB, canali da 8 bit; con un framebuffer non valido il kernel continua in modalità solo seriale (nessun terminale grafico, ma i comandi funzionano solo se arriva input).

### Schermo nero con QEMU e `-vga` diverso da `std`

Alcuni dispositivi video non offrono il framebuffer lineare atteso da Limine. Usare `-vga std`.

### Il test UEFI fallisce con `OVMF firmware not found`

Installare `ovmf` (`sudo apt-get install -y ovmf`) oppure indicare i file:

```bash
OVMF_CODE=/percorso/OVMF_CODE_4M.fd OVMF_VARS=/percorso/OVMF_VARS_4M.fd ./tests/boot_qemu.sh uefi
```

Il log UEFI contiene codici ANSI scritti dal firmware su COM1: il test li rimuove solo per la visualizzazione, i controlli usano il file grezzo. Il marker del firmware atteso è `Firmware: EFI64`.

### `./scripts/run-qemu.sh` dice `No graphical display detected`

Non c'è `DISPLAY`/`WAYLAND_DISPLAY`: lo script usa `-display none` e mostra tutto su seriale. Per la finestra grafica serve un server X/Wayland. La console accetta tasti solo con una finestra o tramite monitor QEMU (`sendkey`).

### Catturare lo screenshot

Vedere [BUILD.md](BUILD.md#catturare-lo-schermo). Con `-display none` il monitor QEMU funziona comunque e `screendump` salva il contenuto della console VGA (PPM). Il test automatico lo fa con `GEMINI_SCREENSHOT=build/screen-0.3.ppm ./tests/boot_qemu.sh`. Lo screenshot `docs/images/terminal-0.3.0.png` è stato ottenuto così e convertito con `ffmpeg`.

## VirtualBox e hardware

VirtualBox non è stato verificato in 0.3.0: vedere [VIRTUALBOX.md](VIRTUALBOX.md). Se la VM non si avvia, provare sia BIOS sia EFI, verificare il checksum della ISO e controllare che l'unità ottica sia connessa. Nessun problema di VirtualBox è stato diagnosticato con prove reali.

## Test

### `cargo fmt --check` fallisce

Eseguire `cargo fmt --all` e ricontrollare.

### Un test host fallisce

I 69 test host sono in `crates/gemini-alloc` (8), `drivers/framebuffer` (17), `crates/gemini-memory` (16), `crates/gemini-shell` (15), `drivers/keyboard-ps2` (7), `drivers/pit-8253` (3) e `drivers/serial-16550` (3). Eseguire `cargo test --workspace --exclude gemini-kernel --locked` e leggere l'asserzione fallita. Non disabilitare i test: correggere il codice.

## Come chiedere aiuto

Aprire una issue su <https://github.com/OpenPlayer-Team/gemini-os> allegando: versione (`0.3.0`), comando eseguito, output completo, `build/*.manifest.txt` e log seriale. Non allegare mai API key o segreti.
