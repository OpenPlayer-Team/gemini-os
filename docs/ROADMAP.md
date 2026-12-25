# Roadmap

La roadmap seguente è quella richiesta per GEMINI-OS. Un milestone è "completato" solo quando i suoi test previsti sono eseguiti e documentati in [TESTING.md](TESTING.md) e [COMPATIBILITY.md](COMPATIBILITY.md). La 1.0 arriva solo dopo tutti i milestone e i test.

| Milestone | Obiettivo | Stato |
|---|---|---|
| **0.1** | Kernel x86_64 con boot verificato in QEMU e VirtualBox | **Completato in QEMU (BIOS e UEFI)**; VirtualBox **non verificato**; hardware reale non verificato |
| **0.2** | Memoria (allocatore, PMM/paging), GDT/IDT, interrupt, timer, seriale, framebuffer, tastiera | Pianificato — non implementato |
| **0.3** | Terminale e input (terminale interattivo, driver tastiera, modalità terminale) | Pianificato — non implementato |
| **0.4** | Filesystem e storage (driver disco, filesystem, permessi, test) | Pianificato — non implementato |
| **0.5** | Networking e servizi (stack TCP/IP, configurazione, servizi, firewall) | Pianificato — non implementato |
| **0.6** | Assistente AI: servizio userspace separato, Ollama e Gemini, provider selector, streaming, cronologia, segreti protetti | Pianificato — solo progetto in [AI.md](AI.md) |
| **0.7** | Desktop grafico moderno: tema scuro, lime/viola, finestre, taskbar, terminale, file manager, impostazioni, monitor di sistema, AI Assistant; UI leggera per hardware limitato | Pianificato — non implementato |
| **0.8** | Porting ARMv6 Raspberry Pi 1 Model B/B+: kernel ARM1176JZF-S/ARMv6ZK, immagine microSD `.img`, test | Pianificato — solo analisi in [RASPBERRY_PI_1.md](RASPBERRY_PI_1.md) |
| **0.9** | Installer e immagini distribuite (ISO, disco virtuale, microSD) con checksum | Pianificato — non implementato |
| **1.0** | Release stabile solo dopo tutti i test previsti | Non raggiunto |

## Dettaglio 0.1.0 (fatto)

- Kernel Rust bare-metal `no_std` x86_64 con Limine 12.12.0, protocollo base revision 6.
- Seriale COM1 16550 con self-test loopback, framebuffer 32 bpp RGB con boot report reale, riepilogo memory map/HHDM, panic handler.
- ISO ibrida BIOS/UEFI generata dallo script con checksum SHA256 e manifest.
- Test automatico QEMU con timeout e log seriale: BIOS e UEFI superati.
- CI, documentazione e modulo AI/Raspberry Pi solo come progetto (nessuna implementazione finta).

## Prossima attività (0.2)

1. GDT/TSS proprie e IDT con gestori di eccezioni e IRQ (PIC 8259 o APIC), test di fault controllato.
2. Timer PIT e tick, base per scheduler e timeout.
3. Physical memory manager dalla memory map Limine, page table higher-half proprie, heap kernel con allocatore testato.
4. Tastiera PS/2 attiva su IRQ e console testuale nel framebuffer con scrolling.
5. Test host aggiuntivi e test QEMU che verificano tick, allocatore e input; aggiornare report e matrice.

## Criteri di uscita per ogni milestone

- Codice reale, niente stub o schermate finte.
- Test automatici riproducibili in CI e report aggiornato con output osservato.
- Nessuna dichiarazione di supporto hardware senza prova su hardware o emulazione adeguata.
- Nessun segreto nel repository, nella ISO o nei log.
