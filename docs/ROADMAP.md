# Roadmap

La roadmap seguente è quella richiesta per GEMINI-OS. Un milestone è "completato" solo quando i suoi test previsti sono eseguiti e documentati in [TESTING.md](TESTING.md) e [COMPATIBILITY.md](COMPATIBILITY.md). La 1.0 arriva solo dopo tutti i milestone e i test.

| Milestone | Obiettivo | Stato |
|---|---|---|
| **0.1** | Kernel x86_64 con boot verificato in QEMU e VirtualBox | **Completato in QEMU (BIOS e UEFI)**; VirtualBox **non verificato**; hardware reale non verificato |
| **0.2** | Memoria (allocatore, PMM/paging), GDT/IDT, interrupt, timer, seriale, framebuffer, tastiera | **Completato in QEMU (BIOS e UEFI)**; VirtualBox e hardware reale **non verificati** |
| **0.3** | Terminale e input (terminale interattivo, driver tastiera, modalità terminale) | Pianificato — non implementato |
| **0.4** | Filesystem e storage (driver disco, filesystem, permessi, test) | Pianificato — non implementato |
| **0.5** | Networking e servizi (stack TCP/IP, configurazione, servizi, firewall) | Pianificato — non implementato |
| **0.6** | Assistente AI: servizio userspace separato, Ollama e Gemini, provider selector, streaming, cronologia, segreti protetti | Pianificato — solo progetto in [AI.md](AI.md) |
| **0.7** | Desktop grafico moderno: tema scuro, lime/viola, finestre, taskbar, terminale, file manager, impostazioni, monitor di sistema, AI Assistant; UI leggera per hardware limitato | Pianificato — non implementato |
| **0.8** | Porting ARMv6 Raspberry Pi 1 Model B/B+: kernel ARM1176JZF-S/ARMv6ZK, immagine microSD `.img`, test | Pianificato — solo analisi in [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md) |
| **0.9** | Installer e immagini distribuite (ISO, disco virtuale, microSD) con checksum | Pianificato — non implementato |
| **1.0** | Release stabile solo dopo tutti i test previsti | Non raggiunto |

## Dettaglio 0.2.0 (fatto)

- GDT/TSS propri con stack IST per double fault e NMI; IDT con 256 vettori, stub assembly per 32 eccezioni e 16 IRQ, gestore comune, `iretq`; fault controllato `int3` (`#BP`) verificato in QEMU.
- PIC 8259 rimappato (vettori 32..47) con maschere software; pass-through LINT0 ExtINT tramite Local APIC quando l'APIC è attiva; pagina MMIO APIC mappata con page table proprie (uncached).
- PMM a bitmap (fino a 4 GiB, prime 1 MiB riservate) dalla memory map Limine, paging proprio per 64 pagine heap (256 KiB) a `0xffffff0000000000`, heap free-list con `#[global_allocator]` e self-test `Vec`/`Box`.
- PIT canale 0 a 100 Hz, contatore tick su IRQ0, self-test di 10 tick; tastiera PS/2 attiva su IRQ1 (scancode set 1, Shift, Caps Lock, Backspace, Invio) con coda eventi.
- Console testuale framebuffer 78x45 con prompt `gemini> `, echo, Backspace, a capo e scrolling; test QEMU con 31 controlli, input reale via monitor QEMU (tastiera + Backspace + scrolling) su BIOS e UEFI.
- 52 test host; documentazione, CI, screenshot `docs/images/console-0.2.0.png` e CHANGELOG aggiornati.

## Dettaglio 0.1.0 (fatto)

- Kernel Rust bare-metal `no_std` x86_64 con Limine 12.12.0, protocollo base revision 6.
- Seriale COM1 16550 con self-test loopback, framebuffer 32 bpp RGB con boot report reale, riepilogo memory map/HHDM, panic handler.
- ISO ibrida BIOS/UEFI generata dallo script con checksum SHA256 e manifest.
- Test automatico QEMU con timeout e log seriale: BIOS e UEFI superati.
- CI, documentazione e modulo AI/Raspberry Pi solo come progetto (nessuna implementazione finta).

## Prossima attività (0.3)

1. Terminale interattivo sulla console testuale: comandi built-in reali (per esempio `help`, `mem`, `ticks`, `uptime`, `clear`, `halt`/riavvio da definire) con output derivato dallo stato del kernel.
2. Line editing: cursore modificabile nella riga (frecce sinistra/destra, Home/End se decodificati), cancellazione, limite di lunghezza, cronologia comandi in memoria.
3. Separazione chiara tra console di boot e modalità terminale (selezione via cmdline o comando); layout tastiera documentato (US).
4. Test host per il parser/editore di riga e la cronologia; test QEMU che inviano comandi reali e verificano l'output; screenshot aggiornato.
5. Aggiornare report di test, matrice di compatibilità, architettura e CHANGELOG con prove reali.

## Criteri di uscita per ogni milestone

- Codice reale, niente stub o schermate finte.
- Test automatici riproducibili in CI e report aggiornato con output osservato.
- Nessuna dichiarazione di supporto hardware senza prova su hardware o emulazione adeguata.
- Nessun segreto nel repository, nella ISO o nei log.
