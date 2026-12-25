# VirtualBox

> **Stato di verifica: NON VERIFICATO.** Nell'ambiente di build della 0.5.0 VirtualBox non era disponibile. La ISO è costruita con gli stessi flag della configurazione ibrida BIOS/UEFI di Limine e la partizione EFI è presente (validata indirettamente dal boot UEFI in QEMU con OVMF), ma **nessun avvio in VirtualBox è stato eseguito**. Le istruzioni seguenti sono una procedura da verificare, non una compatibilità dichiarata.

## Procedura (da verificare)

1. Creare una VM: tipo "Other" / "Unknown", versione "Other/Unknown (64-bit)", RAM >= 512 MB, 1 CPU.
2. Disco fisso: per il filesystem serve un disco virtuale (VDI, 1 MiB o più). In 0.5 il driver supporta solo il **primary master** del controller IDE primario: collegare il disco lì (per esempio un VDI da 1 MiB o 2 MiB). Senza disco il kernel avvia comunque e mostra `[INFO] Disk: no ATA drive on primary master; filesystem commands unavailable`. Il supporto a dischi più grandi di 2 MiB utili non è testato (GemFS usa al massimo 4096 blocchi); controller SATA/AHCI e dischi su altri canali non sono supportati dal driver ATA PIO.
3. Sistema > Scheda madre:
   - BIOS legacy: funzione di default; in alternativa abilitare **Enable EFI** per il percorso UEFI di Limine (`BOOTX64.EFI`).
   - Ordine di avvio: Optical prima di Hard Disk.
4. Archiviazione: controller **IDE** con unità ottica che punta a `build/gemini-os-0.5.0-x86_64.iso` e disco virtuale come primary master (primary slave e canale secondario non sono usati dal driver).
5. Rete: scheda di rete **Intel PRO/1000** (e1000), modalità NAT o rete interna con DHCP. Il driver kernel supporta solo e1000 82540EM (PCI `8086:100E`): VirtIO-net, PCnet e altre schede non sono supportate; senza e1000 il kernel mostra `[INFO] Net: no e1000 NIC found` e resta senza rete. Il comportamento della e1000 emulata da VirtualBox **non è stato verificato**: se DHCP, ping o il servizio 8080 non funzionano in VirtualBox, configurare con `netconfig` o provare in QEMU.
6. Memoria video: >= 16 MB (per 1280x800x32 servono ~4 MB; 16 MB è prudenziale).
7. Avviare la VM. Atteso: terminale scuro con header `GEMINI-OS v0.5.0`, etichetta `TERMINAL | x86_64`, righe di boot `[ OK ]`/`[INFO]` (firmware, framebuffer, GDT/TSS, IDT, PIC, PMM, paging, heap, APIC, timer, tastiera, NIC, disco, self-test interrupt e timer, `Terminal: line editor ready`, DHCP), banner `GEMINI-OS terminal - type 'help' for commands` e prompt `gemini> ` con cursore lime; footer `Milestone 0.5 | e1000 | TCP/IP stack | HTTP :8080 | GemFS v1 | ATA PIO`. Digitando `help` e Invio, compaiono la lista dei comandi e le istruzioni di editing; `mem`, `ticks`, `uptime`, `version`, `history`, `echo testo`, `clear` mostrano i risultati reali. Frecce, Home/End e Backspace modificano la riga; Up/Down scorrono la cronologia. Se il disco è presente e vuoto, `disk` mostra il disco e `format` crea GemFS v1; poi `mkdir`, `write`, `ls`, `cat`, `chmod`, `rm`, `rmdir` lavorano sul disco virtuale. Se la rete funziona, `net` mostra NIC, MAC, IP DHCP e contatori; `ping 10.0.2.2` risponde al gateway della rete utente QEMU (in VirtualBox NAT il gateway è di solito `10.0.2.2`). In VirtualBox il comportamento di APIC, disco IDE, tastiera PS/2 e NIC e1000 non è stato osservato: eventuali valori diversi (per esempio `APIC: ... 0x00000700`, modello del disco o numero di settori diverso da `QEMU HARDDISK`/2048, MAC diverso) non sono un errore.
8. Se la VM non parte o compare la schermata di panico: controllare che il controller ottico sia collegato, che la ISO non sia corrotta (`sha256sum -c`), che il disco virtuale sia sul primary master IDE e provare sia BIOS sia EFI. In VirtualBox il log seriale del kernel non è visibile di default; per diagnosi usare QEMU (`tests/boot_qemu.sh`) o configurare la porta seriale della VM su file tramite `VBoxManage modifyvm <vm> --uart1 0x3F8 4 --uartmode1 file <file>`. Il log seriale atteso in QEMU BIOS è in [TESTING.md](TESTING.md).

## Esito atteso vs verificato

| Boot | Atteso dalla struttura ISO | Verificato in QEMU | Verificato in VirtualBox |
|---|---|---|---|
| BIOS legacy | Sì (El Torito + `limine bios-install`) | Sì (due avvii, 144 controlli + tastiera + terminale + filesystem + rete + persistenza + ring-3 userspace + ipc + sockets) | **No** |
| UEFI | Sì (`limine-uefi-cd.bin` + `EFI/BOOT/BOOTX64.EFI`) | Sì (OVMF, `-machine pc`, due avvii, 126 controlli + tastiera + terminale + filesystem + rete + persistenza) | **No** |
| Disco ATA/IDE con GemFS | Sì (driver ATA PIO primary master) | Sì (disco raw 1 MiB emulato da QEMU) | **No** |
| NIC e1000 + DHCP + ping + servizio 8080 | Sì (driver e1000, stack IPv4) | Sì (e1000 QEMU con rete utente e `hostfwd`) | **No** |

Quando VirtualBox sarà disponibile, eseguire il boot della ISO in entrambe le modalità con un disco virtuale sul primary master IDE, salvare log/screenshot in `docs/` e aggiornare [COMPATIBILITY.md](COMPATIBILITY.md) e [TESTING.md](TESTING.md). Solo dopo quella prova la voce potrà essere dichiarata verificata.
