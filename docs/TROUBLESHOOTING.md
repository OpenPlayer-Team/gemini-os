# Troubleshooting

Problemi comuni durante build, test e boot di GEMINI-OS 0.4.0.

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

Controllare `.cargo/config.toml`: deve contenere `rustflags = ["-C", "code-model=kernel", "-C", "relocation-model=static"]` per `x86_64-unknown-none`. Un ELF PIE non è quello verificato per la 0.4.0.

### `cargo test --workspace` fallisce per `gemini-kernel`

Il kernel è un binario bare-metal e non ha test harness su host. Usare i comandi della CI:

```bash
cargo test --workspace --exclude gemini-kernel --locked
cargo build --locked --release -p gemini-kernel --target x86_64-unknown-none
```

### Dopo l'aggiunta di un crate: `cannot update the lock file ... because --locked was passed`

Un nuovo membro del workspace (per esempio `crates/gemini-fs` o `drivers/ata-pio`) richiede l'aggiornamento di `Cargo.lock`. Eseguire una volta senza `--locked` (senza rete se i crate non hanno dipendenze esterne):

```bash
cargo test --workspace --exclude gemini-kernel --offline
```

## Terminale

### Un comando risponde `Unknown command: '...'`

I nomi dei comandi sono in minuscolo e sensibili alle maiuscole: `HELP` non è `help`. Eseguire `help` per l'elenco: `help`, `mem`, `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`, `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH`. Il terminale esegue solo questi comandi built-in: non ci sono programmi esterni, pipe, redirezione o quoting.

### Le frecce o Home/End non sembrano funzionare

Le frecce, Home, End e Delete arrivano come scancode estesi PS/2 (`E0 ...`). Il decoder li gestisce; la riga deve essere più corta del limite di 69 caratteri e non va a capo. In QEMU spedire i tasti con `sendkey left`, `sendkey home`, `sendkey end`, `sendkey up`, `sendkey down`, `sendkey delete`. Con una tastiera USB o un layout diverso da US il comportamento non è supportato.

### La cronologia non sopravvive al riavvio

È voluto: la cronologia è solo in memoria (16 voci) e viene azzerata a ogni avvio. Le righe vuote e i duplicati consecutivi non vengono salvati; il comando `history` elenca le voci dalla più vecchia e registra anche se stesso.

### `clear` non cancella il log seriale

`clear` azzera solo la griglia della console e stampa il banner con un nuovo prompt. Il log seriale resta completo: è la prova usata dai test.

### La riga si ferma a 69 caratteri

È il limite dell'editor (`gemini_shell::LINE_MAX`): 8 celle di prompt più 69 caratteri fanno 77 colonne su 78, quindi la riga non va mai a capo e il cursore resta sulla stessa riga. I caratteri oltre il limite vengono ignorati.

## Disco e filesystem

### `No ATA disk detected on the primary master` o `I/O error`

Il kernel non ha trovato un disco ATA sul primary master. Con `run-qemu.sh` e `tests/boot_qemu.sh` il disco raw è allegato con `-drive file=<img>,format=raw,if=none,id=gd -device ide-hd,drive=gd,bus=ide.0,unit=0`: verificare che l'argomento ci sia e che il file esista. Nel boot log la riga attesa è `Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)`. Se compare `[INFO] Disk: no ATA drive on primary master; filesystem commands unavailable`, i comandi filesystem rispondono `I/O error`. Il driver supporta solo il primary master del bus IDE primario: non usare `-device ide-hd` su bus secondari o slave.

### `GemFS: not formatted (use 'format')` o `ls: /: filesystem not formatted`

Il disco è vuoto o non contiene un superblocco GemFS valido. Eseguire `format` nel terminale (distruttivo: azzera la tabella inode e la bitmap). Con `run-qemu.sh` un'immagine mancante viene creata vuota da 1 MiB: al primo avvio serve sempre `format`. Se il messaggio compare su un disco che conteneva dati, il superblocco è stato danneggiato o cancellato: `format` ricrea il filesystem e perde il contenuto.

### `GemFS: already formatted; use 'format force' to erase it`

`format` rifiuta di sovrascrivere un disco già formattato. È una protezione contro cancellazioni accidentali. Per azzerare davvero il filesystem usare `format force` (irreversibile). `format` accetta solo l'argomento `force`: qualsiasi altro testo risponde `Usage: format [force]`.

### `permission denied`

I permessi sono in ottale (`chmod MODE PATH`, per esempio `chmod 600 file`). Vengono applicati solo i bit del proprietario (uid 0): `400` lettura, `200` scrittura, `100` esecuzione/attraversamento. Note:

- un file `400` o `000` non si può sovrascrivere (`write`), ma si può sempre cambiare modo con `chmod` (non ci sono altri utenti);
- un file `000` non si può leggere con `cat`;
- una directory senza bit di esecuzione (`100`) non si può attraversare: `ls dir` e `cat dir/file` falliscono anche se il file ha permessi propri; una directory senza `400` non si può elencare; per creare o rimuovere voci serve `WRITE|EXEC` (`300`) sulla directory;
- lo `stat` implicito di `chmod` e `ls` sui parent richiede il bit di attraversamento dei parent;
- per ripristinare: `chmod 755 dir` oppure `chmod 600 file`.

### `file too large (max 4096 bytes)`

GemFS v1 ha 8 puntatori diretti per inode: un file può contenere al massimo 4096 byte. Non ci sono blocchi indiretti. Per file più grandi serve un filesystem nuovo o una modifica al formato (non in 0.4).

### `no space left on device`

Il filesystem è pieno. Limiti di GemFS v1: 64 inode (63 oltre alla root), 128 voci per directory, 8 blocchi per file, al massimo 4096 blocchi totali (2 MiB) e, sull'immagine da 1 MiB, 2030 blocchi dati (alcuni usati dalle directory). `disk` mostra blocchi e inode liberi. Rimuovere file o directory (`rm`, `rmdir`) oppure usare un disco più grande (fino a 2 MiB utili: oltre, il filesystem usa comunque al massimo 4096 blocchi) e riformattare con `format force`.

### `invalid name or path`, `name too long`, `path too deep`

- Nomi validi: da 1 a 29 caratteri tra `A-Z`, `a-z`, `0-9`, `.`, `_`, `-`. Spazi, `//`, caratteri speciali e nomi vuoti danno `invalid name or path`.
- I path usano `/` e sono relativi alla root (`/` o vuoto); massimo 4 componenti (`a/b/c/d`), il quinto dà `path too deep`.
- `.` e `..` sono nomi ordinari, non hanno significato speciale: non esiste una directory padre oltre la root.
- Un path con `/` finale è accettato e indica l'ultimo nome (per esempio `write a/ testo` scrive il file `a`).

### `is a directory`, `not a directory`, `directory not empty`, `already exists`, `not found`

- `cat` e `rm` su una directory danno `is a directory`; usare `ls` o `rmdir`.
- Un componente intermedio che è un file dà `not a directory`.
- `rmdir` funziona solo su directory vuote: `rmdir: docs: directory not empty`.
- `mkdir` su un nome esistente dà `already exists` (non è un errore di `write`, che invece sovrascrive i file esistenti se i permessi lo consentono).
- `ls`, `cat`, `rm`, `rmdir`, `chmod` su un nome assente danno `not found`.

### I numeri di `disk` e la dimensione delle directory sembrano strani

- La creazione di una directory vuota non occupa blocchi dati, ma la prima voce aggiunta a una directory alloca un blocco da 512 byte (16 voci). La root occupa un blocco appena si crea il primo file o directory.
- I blocchi di una directory non vengono accorciati quando si cancellano voci: restano liberi come tombstone e vengono riusati per prime. `rmdir` libera i blocchi della directory rimossa.
- `ls` mostra come dimensione di una directory il segnaposto più alto delle voci (32 byte per voce, per esempio `32` per una directory con una voce), non il numero di file.
- Per questo su un disco da 1 MiB: dopo `format` liberi 2030 blocchi e 63 inode; dopo `docs` (vuota), `docs/note.txt`, `locked.txt` e la rimozione di un file temporaneo sono liberi 2026 blocchi e 60 inode.

### I file non ci sono dopo il riavvio

- `run-qemu.sh` usa `build/gemini-disk-0.4.0.img` e lo conserva tra un avvio e l'altro: i file restano se si riavvia lo stesso file. `scripts/make-disk.sh --force` (o la cancellazione dell'immagine) lo azzera.
- Il test automatico `tests/boot_qemu.sh` ricrea ogni volta un disco di test separato (`build/gemini-test-disk-bios.img` / `-uefi.img`) e usa lo stesso file tra il boot A e il boot B della singola esecuzione.
- Se i comandi restano in memoria ma `cat` dopo il riavvio non trova i file, controllare nel log la riga `Disk: ATA PIO primary master, ...` nel secondo avvio e che il secondo QEMU usi esattamente lo stesso percorso del disco.

### `cat` mostra `binary data (N bytes)` o tronca una riga

`cat` decodifica il file come UTF-8 e stampa riga per riga (togliendo un eventuale `\r` prima di `\n`). Un file con byte non UTF-8 viene segnalato come binario con la sua dimensione, senza stamparne il contenuto. Ogni riga di output del terminale è limitata a 160 caratteri (`MAX_OUTPUT`): le righe più lunghe vengono troncate nella console e nel log.

## QEMU

### QEMU termina subito con `failed to find romfile "efi-e1000.rom"`

Un'installazione QEMU locale senza i ROM iPXE (o un wrapper che punta a una directory dati incompleta). Aggiungere `-nic none` (il test automatico e `run-qemu.sh` lo fanno già) o installare il pacchetto completo `qemu-system-x86`.

### Il test fallisce con `TIMEOUT: no BOOT_OK marker`

- Controllare il log del test (`build/logs/qemu-boot.log` o `qemu-boot-uefi.log`): se è vuoto, il kernel non è stato caricato o QEMU non usa il CD-ROM (nel test gli argomenti base includono `-cdrom <ISO> -boot d`).
- Ricostruire la ISO dopo ogni modifica al codice (`./scripts/build-iso.sh`): il test usa la ISO in `build/`, non il codice sorgente.
- Assicurarsi che la ISO non sia stata modificata e che il checksum corrisponda.
- Senza KVM QEMU usa TCG: su macchine lente aumentare `QEMU_TIMEOUT=120 ./tests/boot_qemu.sh`.
- La riga `qemu-system-x86_64: terminating on signal 15` è normale: il test termina QEMU dopo aver finito i controlli.

### Il boot si ferma a `PIC: 8259 remapped to vectors 32-47`

Dopo la rimappatura degli interrupt il kernel inizializza PMM, heap, APIC, PIT, tastiera e disco. Se il log si ferma qui, leggere le ultime righe: un `GEMINI-OS:PANIC` indica un'eccezione (per esempio un page fault durante la mappatura dell'APIC). Il framebuffer mostra la schermata di panico con vettore, codice errore, RIP e RFLAGS; copiare quei valori in una issue.

### `WARN: APIC: PIC pass-through failed (...)` o IRQ pendenti

Il driver APIC deve smascherare LINT0 in modalità ExtINT (bit di maschera = bit 16 di LVT0) e mappare la pagina MMIO `0xFEE00000` a `0xffffff0010000000` con PWT+PCD. Il messaggio di successo atteso è:

```text
[gemini] APIC: LINT0 ExtINT unmasked (0x00008700) for PIC pass-through
```

In UEFI il valore può essere `0x00000700`. Se compare `WARN`, la PIC può avere IRQ pendenti ma non consegnati alla CPU (`info pic` nel monitor QEMU mostra `irr` diverso da zero con `isr=00`). Controllare che il boot non sia stato modificato e allegare le righe `APIC`/`PIC` del log.

### `WARN: Timer: tick self-test FAILED` o `WARN: Timer: setup failed`

Il PIT canale 0 deve essere programmato a 100 Hz (divisore 11932). Se il self-test fallisce, IRQ0 non arriva alla CPU: verificare APIC/PIC (sopra) e usare QEMU con `-machine pc` (BIOS e UEFI in 0.4). Non aumentare il numero di tick nel test senza verificare il timer.

### `WARN: Keyboard: PS/2 enable did not get an ACK` o nessun `Console input`

Il test invia i tasti tramite il monitor QEMU (`sendkey`), che emette scancode PS/2. Se il log non mostra `Keyboard: PS/2 enabled on IRQ1, scancode set 1, ACK ok`, il controller i8042 non ha risposto come atteso. Se invece quella riga c'è ma manca `Console input: "gemini"`:

- il test usa il monitor telnet su `127.0.0.1` con porta casuale e `/dev/tcp` di bash: verificare che bash sia disponibile e che la porta non sia bloccata;
- forzare una porta con `QEMU_MONITOR_PORT=4555 ./tests/boot_qemu.sh` e controllare che sia libera;
- aumentare `QEMU_KEY_TIMEOUT=20 ./tests/boot_qemu.sh` su macchine lente (default 20 s per ogni attesa);
- il layout atteso è US: `sendkey` invia scancode set 1 tradotti dal controller, quindi il layout non influisce sul test;
- i tasti usati per il filesystem includono cifre (`sendkey 4`, `sendkey 0`) e simboli (`sendkey slash`, `sendkey dot`, `sendkey spc`): verificare che i comandi arrivino completi nel log (`Console input: "..."`).

### Il test fallisce su una fase del terminale o del filesystem

Il messaggio finale elenca i flag: `boot_a_ok`, `boot_b_ok`, `keyboard_ok`, `edit_ok` (freccia sinistra + inserimento → `help`), `nav_ok` (Home/End → `help`), `commands_ok` (output di `mem`, `echo`, `ticks`, `uptime`, `version`), `history_ok` (Up/Invio e `history`), `clear_ok` (`clear` e comandi successivi), `fs_ok` (comandi filesystem sul disco del boot A), `perm_ok` (permessi: rifiuto di scrittura, `ls` con modo, `cat` dopo `chmod`), `scroll_ok` (`ticks` dopo 30 righe vuote), `persist_ok` (comandi del boot B sul disco riavviato). Un flag a 0 indica che l'output atteso non è comparso entro `QEMU_KEY_TIMEOUT`. Cercare nel log stampato la fase mancante (`Console input: "..."` e righe `[terminal]`); di solito basta aumentare `QEMU_KEY_TIMEOUT` su QEMU lento. Non ridurre le attese del test senza motivo: la sequenza dipende dai tempi di ridisegno in TCG. Se il file disco di test esiste già, il test lo ricrea comunque da zero; se si usa `GEMINI_DISK`, verificare di non puntare a un file importante (viene sovrascritto).

### `WARN: Heap: not available (...)` o panico durante il boot

Il setup memoria richiede una memory map Limine valida e almeno un blocco di 64 frame fisici per l'heap. I messaggi possibili:

- `too few memory regions` / `no usable memory`: memory map vuota o degenere;
- `not enough contiguous frames` / `PMM allocation failed`: non ci sono 64 frame fisici per l'heap;
- `heap mapping failed`: il PMM non riesce a fornire le page table per il range heap.

Con `-m 256M` (BIOS) e `-m 512M` (UEFI) il boot è verificato. Non usare RAM inferiore a 128 MiB.

### `WARN: Framebuffer: unusable (...)` o `WARN: Framebuffer: no framebuffer provided`

Il framebuffer fornito non è 32 bpp RGB o ha geometria non valida. Usare `-vga std` e la risoluzione `1280x800x32` di `boot/limine.conf`. Il driver 0.4.0 accetta solo 32 bpp, modello RGB, canali da 8 bit; con un framebuffer non valido il kernel continua in modalità solo seriale (nessun terminale grafico, ma i comandi funzionano solo se arriva input).

### Schermo nero con QEMU e `-vga` diverso da `std`

Alcuni dispositivi video non offrono il framebuffer lineare atteso da Limine. Usare `-vga std`.

### Il test UEFI fallisce con `OVMF firmware not found`

Installare `ovmf` (`sudo apt-get install -y ovmf`) oppure indicare i file:

```bash
OVMF_CODE=/percorso/OVMF_CODE_4M.fd OVMF_VARS=/percorso/OVMF_VARS_4M.fd ./tests/boot_qemu.sh uefi
```

Il test UEFI 0.4 usa `-machine pc` con OVMF in pflash. Il log UEFI contiene codici ANSI scritti dal firmware su COM1: il test li rimuove solo per la visualizzazione, i controlli usano il file grezzo. Il marker del firmware atteso è `Firmware: EFI64`.

### `./scripts/run-qemu.sh` dice `No graphical display detected`

Non c'è `DISPLAY`/`WAYLAND_DISPLAY`: lo script usa `-display none` e mostra tutto su seriale. Per la finestra grafica serve un server X/Wayland. La console accetta tasti solo con una finestra o tramite monitor QEMU (`sendkey`). Lo script allega automaticamente `build/gemini-disk-0.4.0.img` (lo crea vuoto se manca): senza `format` i comandi filesystem rispondono `filesystem not formatted`. Per ripartire da un disco pulito: `./scripts/make-disk.sh --force`.

### Catturare lo screenshot

Vedere [BUILD.md](BUILD.md#catturare-lo-schermo). Con `-display none` il monitor QEMU funziona comunque e `screendump` salva il contenuto della console VGA (PPM). Il test automatico lo fa con `GEMINI_SCREENSHOT=build/screen-0.4.ppm ./tests/boot_qemu.sh`. Lo screenshot `docs/images/terminal-0.4.0.png` è stato ottenuto così e convertito con `ffmpeg`.

## VirtualBox e hardware

VirtualBox non è stato verificato in 0.4.0: vedere [VIRTUALBOX.md](VIRTUALBOX.md). Se la VM non si avvia, provare sia BIOS sia EFI, verificare il checksum della ISO e controllare che l'unità ottica sia connessa. Per provare il filesystem in VirtualBox serve anche un disco virtuale collegato come primary master IDE; la configurazione non è stata provata. Nessun problema di VirtualBox è stato diagnosticato con prove reali.

## Test

### `cargo fmt --check` fallisce

Eseguire `cargo fmt --all` e ricontrollare.

### Un test host fallisce

I 92 test host sono in `crates/gemini-alloc` (8), `drivers/ata-pio` (6), `drivers/framebuffer` (17), `crates/gemini-fs` (17), `drivers/keyboard-ps2` (7), `crates/gemini-memory` (16), `drivers/pit-8253` (3), `drivers/serial-16550` (3) e `crates/gemini-shell` (15). Eseguire `cargo test --workspace --exclude gemini-kernel --locked` e leggere l'asserzione fallita. Non disabilitare i test: correggere il codice.

## Come chiedere aiuto

Aprire una issue su <https://github.com/OpenPlayer-Team/gemini-os> allegando: versione (`0.4.0`), comando eseguito, output completo, `build/*.manifest.txt` e i log seriali di entrambi gli avvii (`qemu-boot.log`, `qemu-boot-reboot.log`). Non allegare mai API key o segreti.
