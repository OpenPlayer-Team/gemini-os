# Sicurezza

GEMINI-OS 0.4.0 è un **prototipo sperimentale**. Non è progettato, verificato o supportato per l'uso in produzione, su sistemi esposti a Internet o con dati importanti.

## Modello di minaccia e limiti attuali (0.4.0)

Cosa esiste oggi:

- Kernel bare-metal monolitico in Ring 0, single-core, con GDT/TSS proprie, IDT installata (256 vettori), interrupt attivi (`IF=1`) e timer PIT a 100 Hz. Tutto il codice gira in Ring 0: nessun userspace, nessuna separazione dei privilegi, nessuna syscall, nessun controllo di accesso tra processi.
- **Eccezioni fatali**: la maggior parte delle eccezioni 0..31 e gli errori non gestiti portano a panico (`GEMINI-OS:PANIC`, schermata di panico, halt). `int3` (`#BP`) è usato solo per un self-test controllato. Il panico non è recuperabile. NMI e double fault hanno stack IST dedicati (IST1/IST2) ma non sono stati provocati in test.
- **PIC/APIC**: la PIC 8259 è rimappata (vettori 32..47) con maschere software; l'APIC è usata solo per abilitare il pass-through LINT0 ExtINT e la sua pagina MMIO è mappata uncached (PWT+PCD) con page table proprie. APIC timer, IOAPIC e IPI non sono implementati.
- **Memoria**: PMM a bitmap (fino a 4 GiB, prime 1 MiB riservate) e paging proprio solo per 64 pagine heap (256 KiB) e per la pagina MMIO APIC. Il resto delle mappature è quello creato da Limine. Il kernel non applica W^X: le pagine heap sono mappate RW senza NX (eseguibili); i permessi dei segmenti derivano dai flag `PT_LOAD` del linker script (richieste RW, testo RX, rodata R, dati RW).
- **Heap**: allocatore free-list da 256 KiB con `#[global_allocator]`; le operazioni critiche disabilitano gli interrupt (single CPU). Un doppio free, un free invalido o l'esaurimento dell'heap portano a panico; l'allocatore non è un confine di sicurezza contro codice ostile.
- **Input e terminale**: tastiera PS/2 su IRQ1. I byte arrivano nel decoder scancode set 1, gli eventi in una coda fissa di 64 elementi; l'editor di riga (`gemini-shell`) accetta solo ASCII stampabile e spazi, massimo 69 caratteri, e gestisce cursore, Backspace, Delete, frecce, Home, End. La cronologia in memoria tiene 16 voci e non è persistente. Un overflow della coda o della cronologia viene gestito senza scritture fuori dai limiti.
- **Comandi del terminale**: solo comandi built-in del kernel. Comandi di sistema: `help`, `mem`, `ticks`, `uptime`, `version`, `history`, `echo TEXT`, `clear`. Comandi filesystem: `disk`, `format [force]`, `ls [DIR]`, `cat FILE`, `write FILE TEXT`, `mkdir DIR`, `rm FILE`, `rmdir DIR`, `chmod MODE PATH`. Non avviano programmi esterni e non usano la rete. Un comando sconosciuto produce un messaggio e non fa nulla. Non esiste un interprete di comandi esterni, né quoting, pipe o redirezione. L'output è ASCII stampabile e viene replicato su COM1 con il prefisso `[terminal]`; la riga inviata è replicata come `[gemini] Console input: "..."` senza caratteri di controllo, perché l'input è filtrato a stampabile + spazio.
- **Framebuffer e console**: tutte le scritture di pixel e di celle sono bounds-checked; il driver limita le dimensioni massime e valida formato/geometria. La riga modificabile non va a capo (8 celle di prompt + 69 = 77 su 78 colonne) e `clear` azzera solo la griglia della console. La schermata di panico è best-effort e non alloca né acquisisce lock.
- **Storage e filesystem (nuovo in 0.4)**:
  - Il driver ATA PIO (`gemini-ata`) parla solo con il **primary master** del bus IDE primario (`0x1F0`-`0x1F7`), in polling, con IRQ14 disabilitato, LBA28 e un settore da 512 byte per comando. Non esiste DMA: il codice non chiede al dispositivo accessi diretti alla memoria. Gli accessi al disco nel kernel disabilitano gli interrupt (single CPU) e hanno limiti di polling con timeout; un disco assente o rotto produce errori (`NoDevice`, `Timeout`, `DeviceFault`, `Unsupported`) tradotti in `FsError::IoError`.
  - Il filesystem GemFS v1 (`gemini-fs`) è codice Rust sicuro senza allocazioni, con limiti fissi (massimo 4096 blocchi, 64 inode, 8 blocchi per inode, 128 voci per directory, nomi da 29 caratteri, path fino a 4 componenti). Ogni lettura o scrittura di blocco verifica che l'indice sia dentro il dispositivo (`read_block`/`write_block` del `BlockDevice`); i metadati letti dal disco sono validati: magic e geometria del superblocco, campo `used` e `kind` degli inode, puntatori di blocco dentro l'area dati, indici inode validi, lunghezza delle voci directory. Un superblocco o un inode incoerenti producono `FsError::Corrupt` o `NotFormatted`, non accessi fuori dai limiti. Il rollback libera i blocchi allocati se una scrittura fallisce.
  - **Permessi solo del proprietario**: GemFS ha 9 bit di permesso in stile Unix e `chmod` li imposta, ma l'unico utente del sistema è root (uid 0) e il kernel controlla solo i bit del proprietario (`0400` lettura, `0200` scrittura, `0100` esecuzione/attraversamento). Non esistono utenti, gruppi, proprietà, ACL o un servizio di login: chiunque abbia accesso al terminale è root e può cambiare qualsiasi permesso con `chmod`. I permessi sono una protezione contro errori d'uso e una base per il futuro, non un confine contro un utente ostile.
  - **Nomi e path**: i nomi accettano solo `A-Z a-z 0-9 . _ -` fino a 29 caratteri; i path sono sempre relativi alla root, senza componenti vuote, con massimo 4 livelli. `.` e `..` sono nomi ordinari, non hanno significato speciale; non esistono link simbolici, hard link o mount point, quindi un path non può uscire dalla root. Le operazioni su root (`rm`, `rmdir`) sono rifiutate.
  - **`format`**: `format` su un disco già formattato viene rifiutato senza l'argomento `force`. `format force` azzera la tabella inode e la bitmap (distruttivo per il filesystem, non tocca altri settori del disco). L'immagine disco è un file dell'host: la sua integrità dipende dall'host, non da GEMINI-OS.
  - **Nessuna durabilità forte**: GemFS non ha journal, cache, fsck o ridondanza. Dopo ogni modifica il driver esegue `FLUSH CACHE`, ma uno spegnimento o un crash a metà operazione può lasciare il filesystem incoerente; in quel caso i controlli di coerenza bloccano le operazioni corrotte e l'unico recupero è `format force` (perdita dei dati). Non c'è cifratura del disco: i file sono in chiaro nel disco.
- **Nessuna rete o servizio**: la superficie d'attacco di rete è nulla in questa versione.
- **Fiducia nel bootloader e nel firmware**: Limine 12.12.0 e il firmware (SeaBIOS/OVMF) sono parte della base fidata. Non c'è Secure Boot configurato, misurazione del boot, firma della ISO, KASLR o hardening del compilatore.
- **Validazione dei dati del bootloader**: base revision supportata, presenza delle risposte, geometria/colore del framebuffer (32 bpp RGB, canali 8 bit non sovrapposti, pitch coerente), limite superiore alle entry della memory map (4096), scansione limitata delle stringhe del bootloader, sanity check sulle dimensioni della memoria e allineamento dei frame nel PMM. I dati di bootloader e firmware non sono però autenticati.
- **Superficie `unsafe`**: confinata a port I/O (UART, PIC, PIT, i8042, APIC, ATA), istruzioni di sistema (GDT/IDT, MSR, `hlt`, `sti`), scrittura pixel e page table volatile, stub assembly degli interrupt, lettura delle strutture del protocollo Limine e stato globale single-core; ogni blocco ha un commento di sicurezza. Il resto del codice è Rust sicuro.

Cosa **non** esiste ancora e quindi non va assunto:

- Separazione kernel/userspace, protezione della memoria tra processi, NX/W^X, utenti multipli e permessi completi, firewall, cifratura dei segreti o del disco, aggiornamenti firmati, auditing.
- Journaling, fsck, cache, coerenza dopo crash, backup: un disco GemFS corrotto si recupera solo riformattandolo.
- Difese contro attacchi fisici o DMA, hardening del compilatore, stack canary, KASLR, mitigazioni speculative.
- Supporto SMP: il codice assume una sola CPU.

## Segreti

- In 0.4.0 non esistono segreti: nessuna API key, nessun token, nessuna credenziale nel repository, nella ISO, nell'immagine disco, nei log o nei test.
- Regola per il futuro (servizio AI, 0.6): nessuna API key hardcoded nei sorgenti, nella ISO, nei log, nei commit o nella documentazione; chiavi solo tramite variabili d'ambiente lette dal servizio o archivio protetto dell'utente (cifrato, permessi `0600`); redazione nei log; nessun segreto fittizio in CI; la CI usa solo server mock.
- Non inserire mai chiavi in issue, log, screenshot o messaggi. Se una chiave viene esposta, revocarla e rigenerarla.

## Assistente AI: regole non negoziabili

- Il servizio AI è separato dal kernel e gira in userspace (0.6).
- Nessun dato viene inviato a un provider senza consenso esplicito; nessun fallback silenzioso a provider remoti.
- Nessuna esecuzione automatica di comandi suggeriti dall'AI: solo testo; ogni eventuale esecuzione futura richiede conferma esplicita dell'utente, comando per comando.
- TLS con verifica obbligatoria; la chiave Gemini viaggia nell'header `x-goog-api-key`, non nella URL.
- Su Raspberry Pi 1: niente inferenza locale presunta; solo AI remota via rete.
- Dettagli e configurazione prevista: [AI.md](AI.md).

## Piano di sicurezza per i milestone successivi

1. **Fatto in 0.2**: GDT/TSS proprie, IDT con gestori di fault, stack IST per double fault/NMI, PMM e page table proprie.
2. **Fatto in 0.3**: terminale con soli comandi built-in del kernel, input filtrato a ASCII stampabile, limiti fissi per riga e cronologia.
3. **Fatto in 0.4**: ATA PIO con limiti di polling, GemFS con validazione di superblocco/inode/puntatori/voci, limiti fissi di dimensione e nomi, permessi del proprietario, `format` esplicito con rifiuto senza `force`, `FLUSH CACHE` dopo le modifiche; nessun utente, journal o cifratura.
4. **Prossimo**: W^X reale (NX sulle pagine heap e sui dati, NX globale via `EFER.NXE`), guard page per lo stack del kernel, validazione aggiuntiva di heap e page table; per il filesystem: journaling o copy-on-write, fsck, permessi completi con utenti, cifratura, mount con opzioni.
5. **Userspace e privilegi**: processi in Ring 3, syscall con validazione rigorosa di puntatori e lunghezze, capability-based IPC, supervisore di servizi.
6. **Segreti**: servizio dedicato con archivio cifrato (passphrase utente), accesso mediato e audit; mai visibili al kernel in chiaro né agli altri processi.
7. **Networking**: stack con validazione dei pacchetti, firewall implementabile (regole per porta/protocollo/indirizzo), nessun servizio esposto di default.
8. **AI**: consenso registrato, conferma esplicita per comandi, redazione dei segreti, timeout e limiti di risposta, nessun eseguibile suggerito lanciato in automatico.
9. **Boot**: verifica hash di configurazione e kernel (Limine supporta hash blake2b nei path), documento di minacce aggiornato, test di sicurezza in CI.

## Segnalazioni

Il progetto è sperimentale e non ha ancora un canale di sicurezza dedicato. Aprire una issue pubblica **senza** includere segreti, dati personali o dettagli sfruttabili; per problemi sensibili attendere un canale privato che verrà definito prima della 1.0.
