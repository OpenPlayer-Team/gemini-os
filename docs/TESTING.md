# Report di test — GEMINI-OS 0.1.0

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

Nota sull'ambiente: il container non aveva root né QEMU/xorriso preinstallati. Per eseguire i test, QEMU, xorriso, le librerie e OVMF sono stati estratti da pacchetti Ubuntu in una directory utente e resi disponibili tramite wrapper nel `PATH` (`QEMU=...`); gli script del repository non contengono percorsi specifici dell'ambiente. La CI GitHub installa gli stessi strumenti con `apt-get` su `ubuntu-24.04`.

## Risultati

| # | Verifica | Comando | Esito |
|---|---|---|---|
| 1 | Formattazione | `cargo fmt --all -- --check` | **PASS** (exit 0) |
| 2 | Clippy crate host | `cargo clippy --workspace --exclude gemini-kernel --all-targets -- -D warnings` | **PASS** (exit 0) |
| 3 | Clippy kernel (target bare-metal) | `cargo clippy -p gemini-kernel --target x86_64-unknown-none -- -D warnings` | **PASS** (exit 0) |
| 4 | Test host | `cargo test --workspace --exclude gemini-kernel` | **PASS** — 16 test superati, 0 falliti |
| 5 | Build kernel + ISO | `./scripts/build-iso.sh` | **PASS** |
| 6 | Boot QEMU BIOS | `./tests/boot_qemu.sh` | **PASS** — 17/17 controlli |
| 7 | Boot QEMU UEFI | `OVMF_CODE=... OVMF_VARS=... ./tests/boot_qemu.sh uefi` | **PASS** — 17/17 controlli |
| 8 | Schermata di boot | `screendump` da monitor QEMU + conversione PNG | **PASS** — `docs/images/boot-0.1.0.png`, 1280x800 |
| 9 | Boot interattivo headless | `timeout 8 ./scripts/run-qemu.sh` | **PASS** — avvio e log seriale completo; uscita 124 per timeout (vedi sotto) |
| 10 | Sintassi script | `bash -n scripts/*.sh tests/*.sh` | **PASS** |

### Dettaglio test host (16 test)

- `gemini-framebuffer`: 7 test (configurazione valida, configurazioni rifiutate, packing canali RGB/BGR, clipping rettangoli, pixel fuori bounds, glifi ASCII e cursore, caratteri non ASCII).
- `gemini-memory`: 6 test (mappa vuota, conteggio solo regioni usable, accumulatore, regione a lunghezza zero, saturazione su valori ostili, helper di regione).
- `gemini-serial`: 3 test (divisori di baud standard, baud non validi, espansione newline in CRLF).

### Artefatti della build verificata

```text
artifact: gemini-os-0.1.0-x86_64.iso
version: 0.1.0
target: x86_64 (Limine protocol, base revision 6)
bootloader: Limine 12.12.0
iso_filesystem: ISO 9660 + Rock Ridge + Joliet + El Torito (BIOS/UEFI) + HFS+
size_bytes: 4890624
sha256: 45aa727b1850a9ad80fa815d92aabfbcb828fb711cb1e7e4342c696864d75a98
built_utc: 2026-12-25T13:40:42Z
```

Kernel ELF (`target/x86_64-unknown-none/release/gemini-kernel`): 100.816 byte, SHA256 `1ef5c7673e4bd4ebc08857ca6a4eaedc4aa5588593a47729a6dc9bdb7eb661c2`, ELF64 `ET_EXEC`, macchina AMD x86-64, entry `0xffffffff80001e82`, 4 segmenti `PT_LOAD` (`.limine_requests` RW, `.text` RX, `.rodata` R, `.data/.bss` RW).

La ISO non è riproducibile bit per bit: ogni build genera nuovi timestamp e quindi un nuovo SHA256. I valori sopra sono quelli della build su cui sono stati eseguiti i test 6-9 (stesso kernel e stessa configurazione; ogni rebuild cambia solo i timestamp della ISO).

### Log seriale — QEMU BIOS (`build/logs/qemu-boot.log`)

```text
[gemini] Serial COM1: 16550 UART, 115200 8N1, loopback passed
[gemini] Limine handoff: Limine 12.12.0, protocol base revision 6
[gemini] Kernel cmdline: gemini.mode=console
[gemini] Firmware: x86 BIOS
[gemini] Framebuffer: 1280x800, pitch 5120, 32 bpp RGB
[gemini] HHDM: direct map offset 0xffff800000000000
[gemini] Memory map: 17 regions, 254 MiB usable in 3 ranges
[gemini] Kernel: GEMINI-OS 0.1.0 x86_64, panic handler active
[gemini] Interrupts: masked; IDT, timer and scheduler in milestone 0.2
GEMINI-OS:BOOT_OK version=0.1.0 arch=x86_64 mode=console
```

Controlli del test BIOS (tutti PASS): presenza di `GEMINI-OS:BOOT_OK version=0.1.0 arch=x86_64 mode=console`, `Limine handoff: Limine`, `protocol base revision 6`, `Kernel cmdline: gemini.mode=console`, `Firmware: x86 BIOS`, `Serial COM1: 16550 UART, 115200 8N1, loopback passed`, `Framebuffer: `, `32 bpp RGB`, `HHDM: direct map offset 0x`, `Memory map: `, `MiB usable`, `Kernel: GEMINI-OS 0.1.0 x86_64, panic handler active`, `Interrupts: masked`; assenza di `GEMINI-OS:PANIC`, `GEMINI-OS:BOOT_FAIL`, `WARN:`, `loopback FAILED`.

### Log seriale — QEMU UEFI (`build/logs/qemu-boot-uefi.log`, codici ANSI OVMF rimossi)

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
[gemini] Kernel: GEMINI-OS 0.1.0 x86_64, panic handler active
[gemini] Interrupts: masked; IDT, timer and scheduler in milestone 0.2
GEMINI-OS:BOOT_OK version=0.1.0 arch=x86_64 mode=console
```

Controlli del test UEFI: gli stessi del BIOS con `Firmware: EFI64`; 17/17 PASS.

### Schermata di boot

`screendump` QEMU (BIOS, 1280x800, `-vga std`) → `build/screen.ppm` → `docs/images/boot-0.1.0.png` (19.432 byte). La schermata è stata ispezionata visivamente: titolo `GEMINI-OS v0.1.0`, pannello `BOOT REPORT` con 9 righe reali (chip `OK`/`INFO`), stato `BOOT SEQUENCE COMPLETE`, sezione `NEXT: MILESTONE 0.2` e footer con nota di perimetro. Non è un desktop e non contiene dati inventati.

### `run-qemu.sh` (headless)

Eseguito con `timeout 8 ./scripts/run-qemu.sh` in assenza di display. La prima esecuzione è fallita con `qemu-system-x86_64: failed to find romfile "efi-e1000.rom"` (ROM iPXE assente nell'ambiente locale): `scripts/run-qemu.sh` è stato corretto aggiungendo `-nic none`, coerente con una 0.1 senza networking. La seconda esecuzione ha prodotto il boot report completo e il marker `BOOT_OK` (uscita 124 = timeout richiesto, perché il kernel resta in halt dopo il boot):

```text
[gemini] Framebuffer: 1280x800, pitch 5120, 32 bpp RGB
[gemini] Memory map: 17 regions, 510 MiB usable in 3 ranges
GEMINI-OS:BOOT_OK version=0.1.0 arch=x86_64 mode=console
```

La modalità con finestra grafica non è stata provata (nessun display nell'ambiente).

## Problemi incontrati e risolti durante lo sviluppo

1. **Kernel ELF PIE → nessun boot.** La prima build produceva un ELF `DYN` con `.dynamic`/`.rela.dyn`; il boot in QEMU non arrivava al kernel (log seriale vuoto). Aggiunto `relocation-model=static` in `.cargo/config.toml` insieme a `code-model=kernel`; l'ELF è ora `ET_EXEC` e il boot riesce in BIOS e UEFI.
2. **Bios UEFI mancante nel test locale.** L'ambiente non aveva OVMF nel percorso di sistema; il pacchetto `ovmf` è stato estratto localmente per il test e il test UEFI accetta `OVMF_CODE`/`OVMF_VARS`. In CI il pacchetto `ovmf` viene installato con `apt-get`.
3. **QEMU locale senza ROM iPXE.** Un avvio senza `-nic none` falliva con `failed to find romfile "efi-e1000.rom"`; il test automatico usava già `-nic none`, `scripts/run-qemu.sh` è stato corretto allo stesso modo. Documentato in [TROUBLESHOOTING.md](TROUBLESHOOTING.md).

## Non eseguito (nessuna dichiarazione di riuscita)

- **VirtualBox**: non installato nell'ambiente; nessun avvio della ISO in VirtualBox (BIOS o UEFI).
- **Hardware x86_64 reale**: nessuna prova su PC fisico.
- **Raspberry Pi 1 / ARMv6**: non implementato; nessun kernel ARMv6, nessuna immagine microSD, nessun test su hardware o emulazione ARM.
- **Panic handler**: il percorso di panico è compilato nel kernel ma non è stato forzato in un test di boot; non esiste ancora un test automatico che provochi un panico.
- **GitHub Actions**: il workflow `.github/workflows/ci.yml` è stato aggiunto ma non è stato eseguito su GitHub durante questa sessione (nessun run registrato). I comandi equivalenti sono stati eseguiti localmente come riportato sopra.
- **Test con chiavi API reali o provider AI**: non applicabile in 0.1.0 (nessun codice AI).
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
```

I log completi e il manifest sono prodotti in `build/` (non versionato). Al momento del commit, i log della build verificata e il manifest sono stati inclusi come allegati della pull request / artefatti CI.
