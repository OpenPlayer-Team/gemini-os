# Build, esecuzione e verifica

Questa guida copre la build locale di GEMINI-OS 0.3.0 su Linux x86_64, l'esecuzione in QEMU e la verifica degli artefatti.

## 1. Prerequisiti

- Linux x86_64 (testato su Ubuntu 24.04.5).
- `rustup` con la toolchain bloccata da `rust-toolchain.toml`: Rust **1.101.0**, target `x86_64-unknown-none`, componenti `rustfmt` e `clippy`. Rustup li installa automaticamente al primo comando `cargo` nella directory del progetto.
- Strumenti di sistema: `make`, un compilatore C (`cc`, serve per compilare il tool host di Limine), `curl`, `tar`, `sha256sum`, `xorriso` (>= 1.5), `qemu-system-x86_64` (>= 8), `bash` con `/dev/tcp` (per l'invio tasti del test), `grep`.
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
5. scrive `build/gemini-os-0.3.0-x86_64.iso`, il file `.sha256` e il manifest con versione, target, bootloader, dimensione, SHA256 e data UTC.

Output della build verificata (i valori cambiano a ogni build perché la ISO contiene timestamp):

```text
==> Build complete
    artifact : build/gemini-os-0.3.0-x86_64.iso
    version  : 0.3.0
    size     : 4939776 bytes
    sha256   : 8afa919b489bbb705f17b09be53381c149f041b935cb3339d16a182c2ab823cf
    checksum : build/gemini-os-0.3.0-x86_64.iso.sha256
    manifest : build/gemini-os-0.3.0-x86_64.manifest.txt
```

### Verifica dell'artefatto

```bash
cd build
sha256sum -c gemini-os-0.3.0-x86_64.iso.sha256
cat gemini-os-0.3.0-x86_64.manifest.txt
file gemini-os-0.3.0-x86_64.iso          # ISO 9660 CD-ROM filesystem data (DOS/MBR boot sector)
readelf -h ../target/x86_64-unknown-none/release/gemini-kernel
# ELF64, EXEC, x86-64, entry 0xffffffff80003097
```

Il kernel deve essere un ELF64 `ET_EXEC` x86-64 con entry point in higher half (`0xffffffff8000…`). Un ELF `DYN`/PIE non è quello atteso: il file `.cargo/config.toml` impone `relocation-model=static` e `code-model=kernel`.

### Comandi Cargo utili

```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings
cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings
cargo test --workspace --exclude gemini-kernel --locked     # 69 test host
cargo build --locked --release -p gemini-kernel --target x86_64-unknown-none
```

I 69 test host sono così divisi: `gemini-alloc` 8, `gemini-framebuffer` 17, `gemini-memory` 16, `gemini-shell` 15, `gemini-keyboard` 7, `gemini-pit` 3, `gemini-serial` 3. `gemini-kernel` è un binario bare-metal: `cargo test` non lo esegue su host; la sua verifica è il boot QEMU.

## 3. Esecuzione in QEMU

### Avvio interattivo

```bash
./scripts/run-qemu.sh
```

Lo script usa `qemu-system-x86_64 -m 512M -cdrom <ISO> -boot d -vga std -nic none -serial stdio`. Con un display grafico (`DISPLAY` o `WAYLAND_DISPLAY`) si apre la finestra con il terminale 1280x800; senza display aggiunge `-display none` e mostra solo il log seriale. Argomenti extra vengono passati a QEMU.

Il kernel avvia un terminale: il prompt `gemini> ` accetta una riga modificabile (frecce sinistra/destra, Home, End, Backspace, Delete; Up/Down per la cronologia) e alla pressione di Invio esegue un comando built-in. Comandi disponibili: `help`, `mem`, `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`. Ogni output va alla console e al seriale con il prefisso `[terminal]`. La riga di input è limitata a 69 caratteri e non va a capo. Per uscire chiudere la finestra.

Comando manuale equivalente (BIOS, finestra + seriale su file):

```bash
qemu-system-x86_64 -m 256M -cdrom build/gemini-os-0.3.0-x86_64.iso \
  -boot d -vga std -nic none -serial file:build/logs/qemu-boot.log
```

Avvio UEFI manuale (Q35 + OVMF):

```bash
cp /usr/share/OVMF/OVMF_VARS_4M.fd build/ovmf-vars.fd
qemu-system-x86_64 -machine q35 -m 512M -cdrom build/gemini-os-0.3.0-x86_64.iso \
  -boot d -vga std -nic none -display none \
  -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,unit=1,file=build/ovmf-vars.fd \
  -serial file:build/logs/qemu-boot-uefi.log
```

Per inviare tasti senza finestra si può usare il monitor QEMU (vedi sotto): `sendkey h`, `sendkey ret`, `sendkey left`, `sendkey home` e così via.

### Catturare lo schermo

Con il monitor QEMU:

```bash
(sleep 6; echo "screendump build/screen.ppm"; sleep 1; echo "quit") | \
  qemu-system-x86_64 -m 256M -cdrom build/gemini-os-0.3.0-x86_64.iso \
  -boot d -display none -vga std -nic none -monitor stdio -serial none
ffmpeg -y -i build/screen.ppm docs/images/terminal-0.3.0.png
```

Lo screenshot in `docs/images/terminal-0.3.0.png` è stato ottenuto dal test automatico con `GEMINI_SCREENSHOT=build/screen-0.3.ppm ./tests/boot_qemu.sh` (BIOS + Limine). Le schermate `docs/images/console-0.2.0.png` e `docs/images/boot-0.1.0.png` restano come riferimento storico.

## 4. Test automatico di boot e terminale

```bash
./tests/boot_qemu.sh          # BIOS (SeaBIOS)
./tests/boot_qemu.sh uefi     # UEFI (OVMF su Q35)
```

Il test avvia QEMU headless con `-serial file:build/logs/qemu-boot.log` (o `qemu-boot-uefi.log`) e il monitor telnet su `127.0.0.1` con porta casuale (`-monitor telnet:127.0.0.1:<porta>,server=on,wait=off`). Attende `GEMINI-OS:BOOT_OK` (timeout default 60 s), poi invia via monitor (usando `/dev/tcp` di bash):

1. `g e m i n i x`, `backspace`, `ret` → attende `Console input: "gemini"` e il messaggio di comando sconosciuto;
2. `h l p`, `left`, `left`, `e`, `ret` → attende la lista di `help` (freccia sinistra e inserimento in mezzo);
3. `e l p`, `home`, `h`, `end`, `ret` → attende di nuovo la lista di `help` (Home, End);
4. `mem`, `echo alpha beta`, `ticks`, `uptime`, `version` + Invio → attende gli output reali (`Physical memory:`, `alpha beta`, `Ticks:`, `Uptime:`, `GEMINI-OS 0.3.0 (x86_64`);
5. `up`, `ret` → attende la seconda riga di `version`; poi `up`, `up`, `down`, `down`, `history`, `ret` → attende `History: 8 entries` e `4  echo alpha beta`;
6. `clear` + Invio → `Screen cleared.`; poi `help`, `mem`, `uptime` sulla schermata pulita; qui viene eseguito `screendump` se `GEMINI_SCREENSHOT` è impostato;
7. 30 `ret` (30 righe vuote oltre le 45 righe della griglia) e poi `ticks` + Invio → attende la seconda riga `Ticks:` (scrolling e terminale reattivo).

Poi termina QEMU e verifica il log con 45 controlli: marker `BOOT_OK ... mode=terminal`, handoff Limine con base revision 6, cmdline `gemini.mode=terminal`, firmware atteso, loopback COM1, framebuffer 32 bpp, HHDM, memory map, GDT/TSS (`CS=0x8`, `TR=0x18`), IDT, rimappatura PIC, pass-through APIC LINT0, PMM, paging heap, heap con self-test `Vec`/`Box` (5050, 0 byte trattenuti), PIT 100 Hz (divisore 11932), tastiera PS/2 attiva con ACK, `#BP` con `iretq`, self-test 10 tick, riga `Terminal: line editor ready (max 69 chars, history 16 entries)`, kernel 0.3.0, input e output dei comandi reali (`help`, `mem`, `echo`, `ticks`, `uptime`, `version`, `history`, `clear`), voce di cronologia, assenza di `GEMINI-OS:PANIC`, `GEMINI-OS:BOOT_FAIL`, `WARN:`, `loopback FAILED`; flag `keyboard_ok`, `edit_ok`, `nav_ok`, `commands_ok`, `history_ok`, `clear_ok`, `scroll_ok`. Exit code 0 solo se tutti i controlli passano. Messaggio finale atteso:

```text
RESULT: QEMU boot test PASSED [bios] (0.3.0, x86_64, 45 checks + keyboard + terminal)
```

Variabili utili: `QEMU`, `GEMINI_ISO`, `QEMU_LOG`, `QEMU_TIMEOUT`, `QEMU_KEY_TIMEOUT`, `QEMU_MONITOR_PORT`, `OVMF_CODE`, `OVMF_VARS`, `GEMINI_SCREENSHOT`.

## 5. Pulizia

```bash
rm -rf build target
```

`build/` e `target/` sono in `.gitignore` e non vanno committati. `Cargo.lock` è invece versionato.

## 6. CI

`.github/workflows/ci.yml` esegue su push, pull request e manualmente: `cargo fmt --check`, clippy host e kernel con `-D warnings`, test host, build kernel + ISO, test QEMU BIOS e UEFI (con tastiera e terminale), e pubblica ISO, checksum, manifest e log seriali come artefatti solo se tutti i passi precedenti sono riusciti. La CI non è stata osservata su GitHub durante la preparazione della 0.3.0; gli stessi comandi sono stati eseguiti localmente (vedi [TESTING.md](TESTING.md)).
