# Troubleshooting

Problemi comuni durante build, test e boot di GEMINI-OS 0.1.0.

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

### Il kernel risulta `DYN (Shared object file)` invece di `EXEC`

Controllare `.cargo/config.toml`: deve contenere `rustflags = ["-C", "code-model=kernel", "-C", "relocation-model=static"]` per `x86_64-unknown-none`. Un ELF PIE non è quello verificato per la 0.1.0.

### `cargo test --workspace` fallisce per `gemini-kernel`

Il kernel è un binario bare-metal e non ha test harness su host. Usare i comandi della CI:

```bash
cargo test --workspace --exclude gemini-kernel --locked
cargo build --locked --release -p gemini-kernel --target x86_64-unknown-none
```

## QEMU

### QEMU termina subito con `failed to find romfile "efi-e1000.rom"`

Un'installazione QEMU locale senza i ROM iPXE (o un wrapper che punta a una directory dati incompleta). Aggiungere `-nic none` (il test automatico lo fa già) o installare il pacchetto completo `qemu-system-x86`.

### Il test fallisce con `TIMEOUT: no BOOT_OK marker`

- Controllare il log stampato dal test (`build/logs/qemu-boot.log` o `build/logs/qemu-boot-uefi.log`): se è vuoto, il kernel non è stato caricato o è andato in crash prima di inizializzare COM1.
- Ricostruire la ISO dopo ogni modifica al codice (`./scripts/build-iso.sh`): il test usa la ISO in `build/`, non il codice sorgente.
- Assicurarsi che la ISO non sia stata modificata e che il checksum corrisponda.
- Senza KVM QEMU usa TCG: su macchine lente aumentare `QEMU_TIMEOUT=120 ./tests/boot_qemu.sh`.
- La riga `qemu-system-x86_64: terminating on signal 15` è normale: il test termina QEMU dopo aver visto il marker.

### Nessun output seriale, ma la schermata di Limine appare

Verificare che la configurazione richieda il kernel giusto (`boot():/boot/gemini-kernel`) e che il file sia presente nella ISO. Controllare la base revision: con un Limine troppo vecchio il kernel stampa `GEMINI-OS:BOOT_FAIL reason=unsupported_limine_base_revision`. Usare la versione bloccata 12.12.0 scaricata dallo script.

### Avvio corretto su seriale ma `WARN: Framebuffer: unusable (...)`

Il framebuffer fornito non è 32 bpp RGB o ha geometria non valida. Usare `-vga std` e la risoluzione `1280x800x32` di `boot/limine.conf`. Il driver 0.1.0 accetta solo 32 bpp, modello RGB, canali da 8 bit. Con `-display none` il framebuffer esiste comunque; il problema è il dispositivo video scelto.

### Schermo nero con QEMU e `-vga` diverso da `std`

Alcuni dispositivi video non offrono il framebuffer lineare atteso da Limine. Usare `-vga std`.

### Il test UEFI fallisce con `OVMF firmware not found`

Installare `ovmf` (`sudo apt-get install -y ovmf`) oppure indicare i file:

```bash
OVMF_CODE=/percorso/OVMF_CODE_4M.fd OVMF_VARS=/percorso/OVMF_VARS_4M.fd ./tests/boot_qemu.sh uefi
```

Il log UEFI contiene codici ANSI scritti dal firmware su COM1: il test li rimuove solo per la visualizzazione, i controlli usano il file grezzo. Il marker del firmware atteso è `Firmware: EFI64`.

### `./scripts/run-qemu.sh` dice `No graphical display detected`

Non c'è `DISPLAY`/`WAYLAND_DISPLAY`: lo script usa `-display none` e mostra tutto su seriale. Per la finestra grafica serve un server X/Wayland.

### Catturare lo screenshot

Vedere [BUILD.md](BUILD.md#catturare-lo-schermo). Con `-display none` il monitor QEMU funziona comunque e `screendump` salva il contenuto della console VGA (PPM).

## VirtualBox e hardware

VirtualBox non è stato verificato in 0.1.0: vedere [VIRTUALBOX.md](VIRTUALBOX.md). Se la VM non si avvia, provare sia BIOS sia EFI, verificare il checksum della ISO e controllare che l'unità ottica sia connessa. Nessun problema di VirtualBox è stato diagnosticato con prove reali.

## Test

### `cargo fmt --check` fallisce

Eseguire `cargo fmt --all` e ricontrollare.

### Un test host fallisce

I test sono in `drivers/framebuffer`, `drivers/serial-16550` e `crates/gemini-memory`. Eseguire `cargo test --workspace --exclude gemini-kernel --locked` e leggere l'asserzione fallita. Non disabilitare i test: correggere il codice.

## Come chiedere aiuto

Aprire una issue su <https://github.com/OpenPlayer-Team/gemini-os> allegando: versione (`0.1.0`), comando eseguito, output completo, `build/*.manifest.txt` e log seriale. Non allegare mai API key o segreti.
