# VirtualBox

> **Stato di verifica: NON VERIFICATO.** Nell'ambiente di build della 0.3.0 VirtualBox non era disponibile. La ISO è costruita con gli stessi flag della configurazione ibrida BIOS/UEFI di Limine e la partizione EFI è presente (validata indirettamente dal boot UEFI in QEMU con OVMF), ma **nessun avvio in VirtualBox è stato eseguito**. Le istruzioni seguenti sono una procedura da verificare, non una compatibilità dichiarata.

## Procedura (da verificare)

1. Creare una VM: tipo "Other" / "Unknown", versione "Other/Unknown (64-bit)", RAM >= 512 MB, 1 CPU.
2. Disco fisso: non necessario per l'avvio da ISO; creare un disco VDI da 64 MB (o più) solo se serve in futuro. In 0.3.0 il kernel non usa dischi.
3. Sistema > Scheda madre:
   - BIOS legacy: funzione di default; in alternativa abilitare **Enable EFI** per il percorso UEFI di Limine (`BOOTX64.EFI`).
   - Ordine di avvio: Optical prima di Hard Disk.
4. Archiviazione: controller IDE/SATA con unità ottica che punta a `build/gemini-os-0.3.0-x86_64.iso`.
5. Memoria video: >= 16 MB (per 1280x800x32 servono ~4 MB; 16 MB è prudenziale).
6. Avviare la VM. Atteso: terminale scuro con header `GEMINI-OS v0.3.0`, etichetta `TERMINAL | x86_64`, righe di boot `[ OK ]`/`[INFO]` (firmware, framebuffer, GDT/TSS, IDT, PIC, PMM, paging, heap, APIC, timer, tastiera, self-test interrupt e timer, `Terminal: line editor ready`), banner `GEMINI-OS terminal - type 'help' for commands` e prompt `gemini> ` con cursore lime; footer `Milestone 0.3 | terminal | line editor | history | PIT 100 Hz | PS/2 IRQ1`. Digitando `help` e Invio, compaiono la lista dei comandi e le istruzioni di editing; `mem`, `ticks`, `uptime`, `version`, `history`, `echo testo`, `clear` mostrano i risultati reali. Frecce, Home/End e Backspace modificano la riga; Up/Down scorrono la cronologia. In VirtualBox il comportamento di APIC/tastiera PS/2 non è stato osservato: eventuali valori diversi (per esempio `APIC: ... 0x00000700`) non sono un errore.
7. Se la VM non parte o compare la schermata di panico: controllare che il controller ottico sia collegato, che la ISO non sia corrotta (`sha256sum -c`), e provare sia BIOS sia EFI. In VirtualBox il log seriale del kernel non è visibile di default; per diagnosi usare QEMU (`tests/boot_qemu.sh`) o configurare la porta seriale della VM su file tramite `VBoxManage modifyvm <vm> --uart1 0x3F8 4 --uartmode1 file <file>`. Il log seriale atteso in QEMU BIOS è in [TESTING.md](TESTING.md).

## Esito atteso vs verificato

| Boot | Atteso dalla struttura ISO | Verificato in QEMU | Verificato in VirtualBox |
|---|---|---|---|
| BIOS legacy | Sì (El Torito + `limine bios-install`) | Sì (45 controlli + tastiera + terminale) | **No** |
| UEFI | Sì (`limine-uefi-cd.bin` + `EFI/BOOT/BOOTX64.EFI`) | Sì (OVMF/Q35, 45 controlli + tastiera + terminale) | **No** |

Quando VirtualBox sarà disponibile, eseguire il boot della ISO in entrambe le modalità, salvare log/screenshot in `docs/` e aggiornare [COMPATIBILITY.md](COMPATIBILITY.md) e [TESTING.md](TESTING.md). Solo dopo quella prova la voce potrà essere dichiarata verificata.
