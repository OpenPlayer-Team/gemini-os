# Build, esecuzione e verifica

Questa guida copre la build locale di GEMINI-OS 0.1.0 su Linux x86_64, l'esecuzione in QEMU e la verifica degli artefatti.

## 1. Prerequisiti

- Linux x86_64 (testato su Ubuntu 24.04.5).
- `rustup` con la toolchain bloccata da `rust-toolchain.toml`: Rust **1.101.0**, target `x86_64-unknown-none`, componenti `rustfmt` e `clippy`. Rustup li installa automaticamente al primo comando `cargo` nella directory del progetto.
- Strumenti di sistema: `make`, un compilatore C (`cc`, serve per compilare il tool host di Limine), `curl`, `tar`, `sha256sum`, `xorriso` (>= 1.5), `qemu-system-x86_64` (>= 8).
- Per il test UEFI facoltativo: firmware OVMF (`ovmf` su Ubuntu/Debian).

Installazione su Ubuntu/Debian:

```bash
sudo apt-get update
sudo apt-get install -y build-essential curl xorriso qemu-system-x86 ovmf
# se rustup non è presente:
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Non servono root né permessi speciali per la build. Il kernel non richiede nightly né `build-std`: usa il target stabile `x86_64-unknown-none`.

## 2. Build locale

```bash
./scripts/build-iso.sh
```

Lo script:

1. scarica Limine **12.12.0** (`limine-binary.tar.xz`) in `build/limine/` e ne verifica lo SHA256 bloccato (`112c6788…ad30`); se necessario estrae l'archivio e compila il tool host `limine` con `make`;
2. compila il kernel con `cargo build --locked --release -p gemini-kernel --target x86_64-unknown-none`;
3. prepara `build/iso_root` con kernel, `boot/limine.conf`, file Limine (`limine-bios.sys`, `limine-bios-cd.bin`, `limine-uefi-cd.bin`, `BOOTX64.EFI`, `BOOTIA32.EFI`);
4. crea la ISO ibrida con `xorriso -as mkisofs` (Rock Ridge, Joliet, HFS+, El Torito BIOS/UEFI, protective MBR) e installa lo stage BIOS con `limine bios-install`;
5. scrive `build/gemini-os-0.1.0-x86_64.iso`, il file `.sha256` e il manifest con versione, target, bootloader, dimensione, SHA256 e data UTC.

Output atteso (i valori cambiano a ogni build perché la ISO contiene timestamp):

```text
==> Build complete
    artifact : build/gemini-os-0.1.0-x86_64.iso
    version  : 0.1.0
    size     : 4890624 bytes
    sha256   : 45aa727b1850a9ad80fa815d92aabfbcb828fb711cb1e7e4342c696864d75a98
    checksum : build/gemini-os-0.1.0-x86_64.iso.sha256
    manifest : build/gemini-os-0.1.0-x86_64.manifest.txt
```

### Verifica dell'artefatto

```bash
cd build
sha256sum -c gemini-os-0.1.0-x86_64.iso.sha256
cat gemini-os-0.1.0-x86_64.manifest.txt
file gemini-os-0.1.0-x86_64.iso          # ISO 9660 CD-ROM filesystem data (DOS/MBR boot sector)
readelf -h ../target/x86_64-unknown-none/release/gemini-kernel   # ELF64, EXEC, x86-64, entry 0xffffffff80001e82
```

Il kernel deve essere un ELF64 `ET_EXEC` x86-64 con entry point in higher half (`0xffffffff8000…`). Un ELF `DYN`/PIE non è quello atteso: il file `.cargo/config.toml` impone `relocation-model=static` e `code-model=kernel`.

### Comandi Cargo utili

```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings
cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings
cargo test --workspace --exclude gemini-kernel --locked     # 16 test host
cargo build --locked --release -p gemini-kernel --target x86_64-unknown-none
```

`gemini-kernel` è un binario bare-metal: `cargo test` non lo esegue su host; la sua verifica è il boot QEMU.

## 3. Esecuzione in QEMU

### Avvio interattivo

```bash
./scripts/run-qemu.sh
```

Lo script usa `qemu-system-x86_64 -m 512M -cdrom <ISO> -boot d -vga std -nic none -serial stdio`. Con un display grafico (`DISPLAY` o `WAYLAND_DISPLAY`) si apre la finestra con il framebuffer 1280x800; senza display aggiunge `-display none` e mostra solo il log seriale. Argomenti extra vengono passati a QEMU.

Comando manuale equivalente (BIOS, finestra + seriale su file):

```bash
qemu-system-x86_64 -m 256M -cdrom build/gemini-os-0.1.0-x86_64.iso \
  -boot d -vga std -serial file:build/logs/qemu-boot.log
```

Avvio UEFI manuale (Q35 + OVMF):

```bash
cp /usr/share/OVMF/OVMF_VARS_4M.fd build/ovmf-vars.fd
qemu-system-x86_64 -machine q35 -m 512M -cdrom build/gemini-os-0.1.0-x86_64.iso \
  -boot d -vga std -nic none -display none \
  -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,unit=1,file=build/ovmf-vars.fd \
  -serial file:build/logs/qemu-boot-uefi.log
```

Per uscire da QEMU in modalità grafica chiudere la finestra (o `Ctrl+Alt+Q` nel monitor). Il kernel, dopo `BOOT_OK`, resta fermo in `cli; hlt`.

### Catturare lo schermo

Con il monitor QEMU:

```bash
(sleep 6; echo "screendump build/screen.ppm"; sleep 1; echo "quit") | \
  qemu-system-x86_64 -m 256M -cdrom build/gemini-os-0.1.0-x86_64.iso \
  -boot d -display none -vga std -nic none -monitor stdio -serial none
ffmpeg -y -i build/screen.ppm docs/images/boot-0.1.0.png
```

Lo screenshot in `docs/images/boot-0.1.0.png` è stato ottenuto così (BIOS + Limine).

## 4. Test automatico di boot

```bash
./tests/boot_qemu.sh          # BIOS (SeaBIOS)
./tests/boot_qemu.sh uefi     # UEFI (OVMF su Q35)
```

Il test avvia QEMU headless con `-serial file:build/logs/qemu-boot.log` (o `qemu-boot-uefi.log`), attende il marker `GEMINI-OS:BOOT_OK` con un timeout (default 60 s), termina QEMU e verifica il log: handoff Limine con base revision 6, firmware atteso, cmdline, loopback COM1, framebuffer 32 bpp, HHDM, memory map, kernel, interrupt mascherati; verifica inoltre l'assenza di `GEMINI-OS:PANIC`, `GEMINI-OS:BOOT_FAIL`, `WARN:` e `loopback FAILED`. Exit code 0 solo se tutti i controlli passano.

Variabili utili: `QEMU`, `GEMINI_ISO`, `QEMU_LOG`, `QEMU_TIMEOUT`, `OVMF_CODE`, `OVMF_VARS`.

## 5. Pulizia

```bash
rm -rf build target
```

`build/` e `target/` sono in `.gitignore` e non vanno committati. `Cargo.lock` è invece versionato.

## 6. CI

`.github/workflows/ci.yml` esegue su push, pull request e manualmente: `cargo fmt --check`, clippy host e kernel con `-D warnings`, test host, build kernel + ISO, test QEMU BIOS e UEFI, e pubblica ISO, checksum, manifest e log seriali come artefatti solo se tutti i passi precedenti sono riusciti. La CI non è stata ancora eseguita su GitHub al momento della preparazione della 0.1.0 (vedi [TESTING.md](TESTING.md)).
