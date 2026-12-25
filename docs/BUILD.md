# Build, esecuzione e verifica

Questa guida copre la build locale di GEMINI-OS 0.5.0 su Linux x86_64, l'esecuzione in QEMU con disco, rete e1000 e la verifica degli artefatti.

## 1. Prerequisiti

- Linux x86_64 (testato su Ubuntu 24.04.5).
- `rustup` con la toolchain bloccata da `rust-toolchain.toml`: Rust **1.101.0**, target `x86_64-unknown-none`, componenti `rustfmt` e `clippy`. Rustup li installa automaticamente al primo comando `cargo` nella directory del progetto.
- Strumenti di sistema: `make`, un compilatore C (`cc`, serve per compilare il tool host di Limine), `curl`, `tar`, `sha256sum`, `xorriso` (>= 1.5), `qemu-system-x86_64` (>= 8), `truncate` (coreutils), `bash` con `/dev/tcp` (per l'invio tasti del test), `grep`.
- Per i test QEMU: `python3` (server HTTP locale per il test di `fetch`) e `curl` (prova del servizio HTTP 8080 del guest).
- Per il test UEFI facoltativo: firmware OVMF (`ovmf` su Ubuntu/Debian).

Installazione su Ubuntu/Debian:

```bash
sudo apt-get update
sudo apt-get install -y build-essential curl python3 xorriso qemu-system-x86 ovmf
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
5. scrive `build/gemini-os-0.5.0-x86_64.iso`, il file `.sha256` e il manifest con versione, target, bootloader, dimensione, SHA256 e data UTC.

Output della build verificata (i valori cambiano a ogni build perché la ISO contiene timestamp):

```text
==> Build complete
    artifact : build/gemini-os-0.5.0-x86_64.iso
    version  : 0.5.0
    size     : 5017600 bytes
    sha256   : 4999f5e10697bda8190d3c1ce4d29daabfa03f5550ae754038479ecb98bbeb83
    checksum : build/gemini-os-0.5.0-x86_64.iso.sha256
    manifest : build/gemini-os-0.5.0-x86_64.manifest.txt
```

La ISO non contiene il disco dati: il disco è un'immagine raw separata, allegata a QEMU come primary master.

### Immagine disco vuota

```bash
./scripts/make-disk.sh            # crea build/gemini-disk-0.5.0.img (1 MiB) se non esiste o lo aggiorna
./scripts/make-disk.sh --force    # ricrea da zero (azzera il filesystem)
```

Lo script crea un'immagine raw di 1.048.576 byte (2048 settori da 512 byte), il file `.sha256` e il manifest `build/gemini-disk-0.5.0.manifest.txt`. L'immagine è vuota (nessun filesystem): al primo avvio nel terminale si esegue `format`. SHA256 dell'immagine vuota: `30e14955ebf1352266dc2ff8067e68104607e750abb9d3b36582b8af909fcb58`. `GEMINI_DISK=/percorso/file.img` sceglie un altro percorso; `run-qemu.sh` crea automaticamente un'immagine vuota se il file manca.

### Verifica dell'artefatto

```bash
cd build
sha256sum -c gemini-os-0.5.0-x86_64.iso.sha256
cat gemini-os-0.5.0-x86_64.manifest.txt
cat gemini-disk-0.5.0.manifest.txt
file gemini-os-0.5.0-x86_64.iso          # ISO 9660 CD-ROM filesystem data (DOS/MBR boot sector)
readelf -h ../target/x86_64-unknown-none/release/gemini-kernel
# ELF64, EXEC, x86-64, entry 0xffffffff800076b0 (229368 byte)
```

Il kernel deve essere un ELF64 `ET_EXEC` x86-64 con entry point in higher half (`0xffffffff8000…`). Un ELF `DYN`/PIE non è quello atteso: il file `.cargo/config.toml` impone `relocation-model=static` e `code-model=kernel`.

### Comandi Cargo utili

```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings
cargo clippy -p gemini-kernel --target x86_64-unknown-none --locked -- -D warnings
cargo test --workspace --exclude gemini-kernel --locked     # 119 test host (7 gemini-ipc in più)
(cd services/user-selftest && RUSTFLAGS="-C code-model=small -C relocation-model=static" CARGO_TARGET_DIR="$PWD/../../build/user-target" cargo build --locked --release --offline --target x86_64-unknown-none)   # ELF Ring 3 (19.640 byte)
cargo build --locked --release -p gemini-kernel --target x86_64-unknown-none
```

I 119 test host sono così divisi: `gemini-alloc` 8, `gemini-ata` 6, `gemini-e1000` 6, `gemini-framebuffer` 17, `gemini-fs` 17, `gemini-ipc` 7, `gemini-keyboard` 7, `gemini-memory` 16, `gemini-net` 14, `gemini-pit` 3, `gemini-serial` 3, `gemini-shell` 15. `gemini-kernel` è un binario bare-metal: `cargo test` non lo esegue su host; la sua verifica è il boot QEMU.

## 3. Esecuzione in QEMU

### Avvio interattivo

```bash
./scripts/run-qemu.sh
```

Lo script usa `qemu-system-x86_64 -m 512M -cdrom <ISO> -boot d -drive file=<DISK>,format=raw,if=none,id=gd -device ide-hd,drive=gd,bus=ide.0,unit=0 -vga std -netdev user,id=n0,hostfwd=tcp:127.0.0.1:<porta>-:8080 -device e1000,netdev=n0,romfile= -serial stdio`. Il disco predefinito è `build/gemini-disk-0.5.0.img` (creato vuoto se manca). La porta host dell'inoltro è 18080 e si cambia con `GEMINI_HOSTFWD_PORT=...`. La rete utente QEMU dà al guest `10.0.2.15/24` via DHCP (gateway `10.0.2.2`, DNS `10.0.2.3`) e inoltra `127.0.0.1:<porta host>` al servizio HTTP del guest sulla porta 8080: dal host `curl http://127.0.0.1:18080/`. `romfile=` vuoto evita la ricerca del ROM iPXE `efi-e1000.rom`, assente in alcune installazioni QEMU. Con un display grafico (`DISPLAY` o `WAYLAND_DISPLAY`) si apre la finestra con il terminale 1280x800; senza display aggiunge `-display none` e mostra solo il log seriale. Argomenti extra vengono passati a QEMU.

Il kernel avvia un terminale con prompt `gemini> `: la riga è modificabile (frecce sinistra/destra, Home, End, Backspace, Delete; Up/Down per la cronologia) e alla pressione di Invio esegue un comando built-in. Comandi di sistema: `help`, `mem`, `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`. Comandi filesystem: `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH`. Comandi di rete: `net`, `netconfig IP MASK GATEWAY DNS`, `dhcp`, `ping HOST [COUNT]`, `dns NAME`, `fetch HOST PORT PATH`, `fw [block|allow|remove] tcp|udp PORT`. Ogni output va alla console e al seriale con il prefisso `[terminal]`. La riga di input è limitata a 69 caratteri e non va a capo; le righe di output sono limitate a 160 caratteri.

Esempio di prima sessione su disco vuoto:

```text
gemini> format
GemFS: formatted, v1, 2048 blocks (1024 KiB), 2030 data blocks, 64 inodes
gemini> mkdir docs
Created directory docs
gemini> write docs/note.txt hello
Wrote 5 bytes to docs/note.txt
gemini> chmod 400 docs/note.txt
Changed mode of docs/note.txt to 400
gemini> cat docs/note.txt
hello
gemini> ls docs
ls docs: 1 entries
  -r--------     5 note.txt
```

I file restano nel disco tra un avvio e l'altro. `chmod` accetta un modo ottale a tre cifre (per esempio `600`); i permessi applicati sono solo i bit del proprietario (lettura `400`, scrittura `200`, esecuzione `100`).

Esempio di sessione di rete (rete utente QEMU, NIC e1000):

```text
gemini> net
Network  : Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up
IPv4     : 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3 (dhcp, lease 86400 s)
...
gemini> ping 10.0.2.2 3
PING 10.0.2.2: 24 data bytes
24 bytes from 10.0.2.2: icmp_seq=1 ttl=255 time<10 ms
...
3 sent, 3 received, 0% loss
gemini> dns example.com
DNS example.com -> 172.66.147.243 (A, TTL 207 s, via 10.0.2.3)
gemini> netconfig 10.0.2.16 255.255.255.0 10.0.2.2 10.0.2.3
IPv4: 10.0.2.16/24 gateway 10.0.2.2 dns 10.0.2.3 (static, lease 0 s)
gemini> dhcp
DHCP: 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s
gemini> fw block tcp 8080
gemini> fw
Firewall: default allow, 1 rules, allowed 0, blocked 0
gemini> fw allow tcp 8080
```

IP e TTL di `dns example.com` dipendono dal resolver del host. Senza NIC il boot mostra `[INFO] Net: no e1000 NIC found`; senza server DHCP il boot mostra `[WARN] Net: DHCP failed ...` e si può usare `netconfig`.

Per provare `fetch` verso un server locale del host (visibile nel guest come `10.0.2.2`):

```bash
mkdir -p build/http-root && printf 'GEMINI-OS fetch test payload 0.5.0' > build/http-root/index.html
python3 -m http.server 8000 --bind 127.0.0.1 --directory build/http-root
# nel terminale del guest:
# fetch 10.0.2.2 8000 /index.html
```

Comando manuale equivalente (BIOS, finestra + seriale su file):

```bash
qemu-system-x86_64 -m 256M -cdrom build/gemini-os-0.5.0-x86_64.iso \
  -boot d -vga std \
  -netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 -device e1000,netdev=n0,romfile= \
  -serial file:build/logs/qemu-boot.log \
  -drive file=build/gemini-disk-0.5.0.img,format=raw,if=none,id=gd \
  -device ide-hd,drive=gd,bus=ide.0,unit=0
```

Avvio UEFI manuale (`-machine pc` + OVMF):

```bash
cp /usr/share/OVMF/OVMF_VARS_4M.fd build/ovmf-vars.fd
qemu-system-x86_64 -machine pc -m 512M -cdrom build/gemini-os-0.5.0-x86_64.iso \
  -boot d -vga std -display none \
  -netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 -device e1000,netdev=n0,romfile= \
  -drive if=pflash,format=raw,unit=0,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
  -drive if=pflash,format=raw,unit=1,file=build/ovmf-vars.fd \
  -drive file=build/gemini-disk-0.5.0.img,format=raw,if=none,id=gd \
  -device ide-hd,drive=gd,bus=ide.0,unit=0 \
  -serial file:build/logs/qemu-boot-uefi.log
```

Per inviare tasti senza finestra si può usare il monitor QEMU (vedi sotto): `sendkey h`, `sendkey ret`, `sendkey left`, `sendkey home` e così via. Per lettere, cifre, spazio, punto e barra il test usa rispettivamente `sendkey a`, `sendkey 4`, `sendkey spc`, `sendkey dot`, `sendkey slash`.

### Catturare lo schermo

Con il monitor QEMU:

```bash
(sleep 6; echo "screendump build/screen.ppm"; sleep 1; echo "quit") | \
  qemu-system-x86_64 -m 256M -cdrom build/gemini-os-0.5.0-x86_64.iso \
  -boot d -display none -vga std -monitor stdio -serial none \
  -netdev user,id=n0,hostfwd=tcp:127.0.0.1:18080-:8080 -device e1000,netdev=n0,romfile= \
  -drive file=build/gemini-test-short.img,format=raw,if=none,id=gd \
  -device ide-hd,drive=gd,bus=ide.0,unit=0
ffmpeg -y -i build/screen.ppm docs/images/terminal-0.5.0.png
```

Lo screenshot in `docs/images/terminal-0.5.0.png` è stato ottenuto dal test automatico con `GEMINI_SCREENSHOT=build/screen-0.5.ppm ./tests/boot_qemu.sh` (BIOS + Limine). Le schermate `docs/images/terminal-0.3.0.png`, `docs/images/console-0.2.0.png` e `docs/images/boot-0.1.0.png` restano come riferimento storico.

## 4. Test automatico di boot, terminale, filesystem e rete

```bash
./tests/boot_qemu.sh          # BIOS (SeaBIOS), -machine pc
./tests/boot_qemu.sh uefi     # UEFI (OVMF), -machine pc
```

Il test crea da zero un disco raw di 1 MiB (`build/gemini-test-disk-bios.img` o `build/gemini-test-disk-uefi.img`; `GEMINI_DISK` per cambiare percorso), prepara `build/http-root/index.html` (`GEMINI-OS fetch test payload 0.5.0`), avvia un server HTTP locale `python3 -m http.server` su `127.0.0.1:<HTTP_PORT>` (porta libera in `20000..60000`, forzabile con `GEMINI_HTTP_PORT`) e avvia QEMU headless con `-serial file:`, il monitor telnet su `127.0.0.1` con porta casuale (`-monitor telnet:127.0.0.1:<porta>,server=on,wait=off`) e la rete utente `-netdev user,id=n0,hostfwd=tcp:127.0.0.1:<HOSTFWD_PORT>-:8080 -device e1000,netdev=n0,romfile=` (`HOSTFWD_PORT` libera in `20000..60000`, forzabile con `GEMINI_HOSTFWD_PORT`). Il server HTTP e QEMU vengono fermati alla fine (`cleanup_all`/`stop_http`).

**Boot A** (log `build/logs/qemu-boot.log` o `qemu-boot-uefi.log`, timeout default 60 s per `BOOT_OK`):

1. `g e m i n i x`, `backspace`, `ret` → `Console input: "gemini"` e messaggio di comando sconosciuto;
2. `h l p`, `left`, `left`, `e`, `ret` → lista di `help` (freccia sinistra e inserimento in mezzo);
3. `e l p`, `home`, `h`, `end`, `ret` → di nuovo `help` (Home, End);
4. `mem`, `echo alpha beta`, `ticks`, `uptime`, `version` + Invio → output reali;
5. `up`, `ret` → seconda riga di `version`; poi `up`, `up`, `down`, `down`, `history`, `ret` → `History: 8 entries` e `4  echo alpha beta`;
6. `clear` + Invio; poi `help`, `mem`, `uptime` sulla schermata pulita;
7. filesystem sul disco vuoto: `disk`, `ls` (non formattato), `format`, `format` (rifiutato), `disk`, `mkdir docs`, `mkdir empty`, `write docs/note.txt hello gemini os`, `chmod 400 docs/note.txt`, `write docs/note.txt blocked` (permesso negato), `cat docs/note.txt`, `ls docs`, `rmdir docs` (non vuota), `rmdir empty`, `rm missing.txt`, `cat docs` (è una directory), `write locked.txt secret data`, `chmod 000 locked.txt`, `cat locked.txt` (permesso negato), `write tmp.txt temporary`, `rm tmp.txt`, `chmod 600 locked.txt`, `cat locked.txt`, `ls /`, `disk`;
8. rete: `net`, `ping 10.0.2.2 3`, `dns example.com`, `fetch 10.0.2.2 <HTTP_PORT> /index.html` (corpo `GEMINI-OS fetch test payload 0.5.0`); `curl` del host verso `http://127.0.0.1:<HOSTFWD_PORT>/` (corpo con versione, MAC, IP, gateway, DNS, `http_requests=1`); `fw block tcp 8080` + `curl` del host (deve fallire) + `fw allow tcp 8080` + `curl` del host (deve riuscire); `fw`; `netconfig 10.0.2.16 255.255.255.0 10.0.2.2 10.0.2.3` + `curl` (IP `10.0.2.16/24`); `dhcp` + `curl` (IP `10.0.2.15/24`);
9. `clear`; poi `disk`, `ls /`, `ls docs`, `cat docs/note.txt`, `net`, `ping 10.0.2.2 1`; qui viene eseguito `screendump` se `GEMINI_SCREENSHOT` è impostato;
10. 30 `ret` (30 righe vuote oltre le 45 righe della griglia) e poi `ticks` + Invio → seconda riga `Ticks:` (scrolling e terminale reattivo).

Poi il test termina QEMU, avvia un **nuovo processo QEMU con lo stesso disco** (nessun `format`) e scrive il log B (`build/logs/qemu-boot-reboot.log` o `qemu-boot-uefi-reboot.log`).

**Boot B:**

1. attende `GEMINI-OS:BOOT_OK`;
2. `disk` (contatori 2026/2030 blocchi e 60/64 inode), `ls /`, `ls docs`, `cat docs/note.txt`, `cat locked.txt`;
3. `write docs/note.txt changed` → permesso negato; `rmdir docs` → directory non vuota;
4. `write reboot.txt persisted after reboot`, `cat reboot.txt`, `disk` (contatori 2025/2030 blocchi e 59/64 inode);
5. rete: `net` (nuova NIC e nuovo DHCP, contatori azzerati) e `ping 10.0.2.2 1` (1 risposta ricevuta).

Alla fine il test verifica i due log con **144 controlli**: marker `BOOT_OK` in entrambi i log, handoff Limine con base revision 6, cmdline `gemini.mode=terminal`, firmware atteso, loopback COM1, framebuffer 32 bpp, HHDM, memory map, GDT/TSS (`CS=0x8`, `TR=0x18`), IDT, rimappatura PIC, pass-through APIC LINT0, PMM, paging heap, heap con self-test `Vec`/`Box` (5050, 0 byte trattenuti), PIT 100 Hz (divisore 11932), tastiera PS/2 attiva con ACK, riga `Disk: ATA PIO primary master, QEMU HARDDISK, 2048 sectors (1024 KiB)`, `#BP` con `iretq`, self-test 10 tick, riga `User: selftest ELF 8944 bytes (/boot/user-selftest.elf), pid 1 and 2 ready`, riga `[user] user-selftest: hello from ring 3`, `User: pid 1 exited with code 42`, `User: pid 2 killed by CPU exception vector=14 error=0x5`, assenza di `user-selftest: FAIL isolation read returned`, riga `Supervisor: ipc selftest pid 3 started, caps console+ipc+net, handle 1`, `IPC: sent 4 bytes "ping" to blocked pid 3`, `[user] ipc-selftest: received ping`, `IPC: pid 3 replied "pong" (4 bytes)`, `[user] ipc-selftest: wait timeout ok`, `[user] net-selftest: HTTP/1.0 200 OK from 10.0.2.2:39001`, `User: pid 3 exited with code 44`, assenza di `ipc-selftest: bad ping`, `net-selftest: socket failed`, `connect failed`, `recv failed`, `bad response`, riga `Terminal: line editor ready`, kernel 0.5.0, comandi di sistema e filesystem con output reali, permessi, riga `Net: Intel e1000 82540EM, MAC 52:54:00:12:34:56, link up`, riga `Net: DHCP 10.0.2.15/24 gateway 10.0.2.2 dns 10.0.2.3, lease 86400 s`, `net`, `ping` (3 risposte), `dns example.com` (forma della risposta A), `fetch` (`HTTP/1.0 200 OK` e corpo), servizio 8080 raggiunto con `curl` del host (corpo con versione, MAC, IP, gateway, DNS), firewall `fw block`/`fw allow` (curl fallisce poi riesce), `fw`, `netconfig` (IP statico) e `dhcp` (ripristino), persistenza nel log B, `net` e `ping` nel boot B, assenza di `GEMINI-OS:PANIC`, `GEMINI-OS:BOOT_FAIL`, `WARN:`, `loopback FAILED`; flag `boot_a_ok`, `boot_b_ok`, `keyboard_ok`, `edit_ok`, `nav_ok`, `commands_ok`, `history_ok`, `clear_ok`, `fs_ok`, `perm_ok`, `net_ok`, `firewall_ok`, `dhcp_static_ok`, `service_ok`, `blocked_ok`, `allowed_ok`, `restored_ok`, `scroll_ok`, `persist_ok`, `net_b_ok`. Exit code 0 solo se tutti i controlli passano. Messaggio finale atteso:

```text
RESULT: QEMU boot test PASSED [bios] (0.5.0, x86_64, 144 checks + keyboard + terminal + filesystem + networking + persistence + ring-3 userspace + ipc + sockets)
```

Variabili utili: `QEMU`, `GEMINI_ISO`, `GEMINI_DISK`, `QEMU_LOG`, `QEMU_TIMEOUT`, `QEMU_KEY_TIMEOUT`, `QEMU_MONITOR_PORT`, `OVMF_CODE`, `OVMF_VARS`, `GEMINI_SCREENSHOT`, `GEMINI_HOSTFWD_PORT`, `GEMINI_HTTP_PORT`.

## 5. Pulizia

```bash
rm -rf build target
```

`build/` e `target/` sono in `.gitignore` e non vanno committati. `Cargo.lock` è invece versionato.

## 6. CI

`.github/workflows/ci.yml` esegue su push, pull request e manualmente: `cargo fmt --check`, clippy host e kernel con `-D warnings`, test host, build kernel + ISO, test QEMU BIOS e UEFI (due avvii con tastiera, terminale, filesystem, rete e persistenza, con `python3` e `curl` disponibili su `ubuntu-24.04`), e pubblica ISO, checksum, manifest, screenshot e log seriali di entrambi gli avvii come artefatti (`gemini-os-0.5.0-x86_64-iso`) solo se tutti i passi precedenti sono riusciti. La CI non è stata osservata su GitHub durante la preparazione della 0.5.0; gli stessi comandi sono stati eseguiti localmente (vedi [TESTING.md](TESTING.md)).
