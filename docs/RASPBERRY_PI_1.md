# Raspberry Pi 1 (ARMv6): analisi e progetto

> **Stato: NON IMPLEMENTATO / NON SUPPORTATO in 0.5.0.** Non esiste codice ARMv6, non esiste un target ARM nel workspace e **non è stata prodotta alcuna immagine microSD**. Questo documento raccoglie i fatti hardware/firmware e il piano per il milestone 0.8. Nessuna compatibilità con Raspberry Pi 1 è dichiarata finché il kernel ARMv6 non sarà compilato e testato su hardware reale o emulazione adeguata.

## Hardware di riferimento

- **Raspberry Pi 1 Model B e Model B+** (e Model A/A+): SoC **Broadcom BCM2835**, CPU single-core **ARM1176JZF-S** a 700 MHz (fino a 1 GHz con overclock), RAM 512 MB (256 MB su Model A e prime Model B).
- Il core ARM1176JZF-S implementa l'architettura **ARMv6ZK** (ARMv6K con TrustZone; scritta anche **ARMv6KZ**), a 32 bit, con **VFPv2** (floating point), MMU, cache separate, **senza NEON**.
- Il firmware di boot gira sul **VideoCore IV GPU**, non sulla CPU ARM: all'accensione la CPU ARM è ferma e il GPU esegue la ROM interna, poi `bootcode.bin`, poi `start.elf`.

Fonti: documentazione Raspberry Pi (sezione Processors, BCM2835), specifica peripherals BCM2835, repository firmware `raspberrypi/firmware`, OSDev Wiki "Raspberry Pi Bare Bones".

## Catena di boot del firmware (Pi 1)

Partizione di boot FAT (FAT32 consigliata), contenuto minimo per un kernel bare-metal:

| File | Ruolo |
|---|---|
| `bootcode.bin` | Caricato dalla ROM del SoC; inizializza la SDRAM e carica `start.elf` |
| `start.elf` | Firmware GPU; legge `config.txt`, imposta i clock/clocks e il framebuffer, carica il kernel |
| `fixup.dat` | Dati di configurazione della memoria richiesti da `start.elf` |
| `config.txt` | Opzioni firmware: file kernel, UART, memoria GPU, clock |
| `kernel.img` | **Kernel ARMv6** (per Pi 1 il nome predefinito è `kernel.img`; `kernel7.img`/`kernel7l.img`/`kernel8.img` sono per Pi 2/3/4/5 e non vanno usati) |
| `cmdline.txt` | Argomenti passati al kernel (per un kernel bare-metal è facoltativo) |

Flusso: ROM → `bootcode.bin` → `start.elf` → lettura di `config.txt` → `kernel.img` copiato in memoria fisica a **`0x8000`** → avvio del core ARM su `0x8000` (MMU spenta, interrupt disabilitati). I file firmware vanno presi dal repository ufficiale `raspberrypi/firmware` (branch `master`, directory `boot/`), non reinventati. `config.txt` può impostare `kernel=kernel.img`, `enable_uart=1`, `gpu_mem=...`; la console seriale usa il PL011 UART0 (MMIO a `0x20201000`).

Per un kernel Rust bare-metal il firmware carica un'immagine binaria piatta: da un ELF si ottiene `kernel.img` con `objcopy -O binary` (con entry a `0x8000`), oppure si usa un formato ELF solo per QEMU e si converte per la SD.

## Regole architetturali ARMv6 (vincolanti per 0.8)

1. **Solo ARMv6ZK/ARM1176JZF-S, 32 bit ARM (A32).** Target dedicato (target JSON custom, es. `armv6zk-unknown-none-eabihf`), compilato con feature compatibili col core: `+v6`, `+vfp2` (niente VFPv3/VFPv4, niente NEON, niente Thumb-2, niente ARMv7, niente AArch64).
2. **Nessuna istruzione ARMv7/AArch64.** Non usare `movw`/`movt`, `sdiv`/`udiv`, NEON, istruzioni Thumb-2, `ldrd`/`strd` solo se supportate da ARMv6K (verificare), e nessun codice a 64 bit. Ogni artefatto ARM deve essere controllato con `readelf -A` / `objdump` (es. `arm-none-eabi-objdump -d`) e con una lista di controllo delle istruzioni vietate.
3. **ABI:** EABI 32-bit (AAPCS), little-endian. Per un kernel con VFPv2 si può scegliere hard-float (`eabihf`) con salvataggio dei registri VFP nei context switch; in alternativa soft-float per il primo bring-up. La scelta va documentata e usata in modo coerente; niente librerie ARMv7.
4. **Firmware e kernel separati:** il bootloader è il firmware GPU ufficiale (blob binari non modificati, con provenienza e versione documentate). La 0.8 può anche valutare un secondo percorso QEMU per test di UART, ma il bersaglio è la SD su hardware reale.
5. **AI solo remota:** su Pi 1 non si presume inferenza locale; l'assistente AI (se e quando disponibile) usa la rete con lo stesso servizio remoto, oppure resta disabilitato.

## Piano per il milestone 0.8

1. Ambiente: cross-toolchain ARM (`arm-none-eabi-gcc`/binutils o LLVM `lld`), target Rust custom + `build-std` notturno o `rustup target add armv6-unknown-linux-gnueabihf` come base da verificare (in 0.5.0 **non** è stato aggiunto nulla di tutto ciò).
2. `arch/armv6/`: entry assembly, link a `0x8000`, sezioni, stack, tabella eccezioni ARMv6, UART PL011, System Timer, mailbox VideoCore per framebuffer 32 bpp, driver EMMC per SD.
3. Kernel riusabile: crate `gemini-memory`, `gemini-framebuffer`, `gemini-fs` (tramite il trait `BlockDevice`) e `gemini-net` sono già `no_std` e indipendenti dall'architettura; il driver disco `gemini-ata` usa port I/O x86 e andrà sostituito con un driver EMMC/SD ARMv6; il driver di rete e1000 usa PCI/MMIO x86 e andrà sostituito con il driver della NIC del Pi (USB LAN via DWC OTG o rete solo via USB, da valutare in 0.8); i driver seriale (port I/O x86) e boot UI vanno separati per architettura.
4. Immagine: `gemini-os-<ver>-armv6-pi1.img` con partizione FAT32 contenente firmware ufficiale + `config.txt` + `kernel.img`, checksum SHA256 e manifest; nessun binario x86_64 nell'immagine ARM (verifica automatica con `readelf`/`file`).
5. Test: build riproducibile in CI; test di emulazione con QEMU ARM per i target effettivamente supportati (attenzione: le macchine QEMU `raspi0`/`raspi1ap` non emulano il firmware GPU/VideoCore completo, quindi il boot via `bootcode.bin`/`start.elf` non è riproducibile fedelmente in QEMU); test su Raspberry Pi 1 reale (Model B/B+) con log UART e screenshot. Solo dopo la prova reale la matrice potrà dichiarare "Raspberry Pi 1 supportato".
6. Documentare chiaramente cosa è verificato su hardware e cosa solo in emulazione.

## Cosa non fare

- Non produrre immagini ARM con il kernel x86_64 o con binari x86_64.
- Non usare flag generici `-march=armv7-a` o toolchain AArch64 "tanto per compilare".
- Non dichiarare il Pi 1 supportato senza un test reale (o emulazione adeguata) del kernel ARMv6 e dell'immagine SD.
- Non includere blob firmware non tracciati/verificati senza documentarne versione e origine.
