# Sicurezza

GEMINI-OS 0.1.0 è un **prototipo sperimentale**. Non è progettato, verificato o supportato per l'uso in produzione, su sistemi esposti a Internet o con dati importanti.

## Modello di minaccia e limiti attuali (0.1.0)

Cosa esiste oggi:

- Kernel bare-metal monolitico in Ring 0, single-core, con interrupt disabilitati e nessuna IDT installata. Qualsiasi eccezione o fault non gestito porta a triplo fault/reset della macchina.
- Nessun userspace, nessuna separazione dei privilegi, nessuna syscall, nessun controllo di accesso.
- Nessun allocatore, nessuna paginazione propria: le mappature sono quelle create da Limine. I permessi dei segmenti derivano dai flag `PT_LOAD` del linker script (richieste RW, testo RX, rodata R, dati RW); il kernel non modifica ancora le page table.
- Nessun filesystem, nessuno storage, nessuna rete, nessun servizio. La superficie d'attacco di rete è nulla in questa versione.
- Fiducia nel bootloader e nel firmware: Limine 12.12.0 e il firmware (SeaBIOS/OVMF) sono parte della base fidata. Non c'è Secure Boot configurato, misurazione del boot, firma della ISO o KASLR.
- Input esterni limitati ai dati del bootloader. Il kernel valida: base revision supportata, presenza delle risposte, geometria/colore del framebuffer (32 bpp RGB, canali 8 bit non sovrapposti, pitch coerente), limite superiore alle entry della memory map (4096) e scansione limitata delle stringhe del bootloader. I dati di bootloader e firmware non sono però autenticati.
- Serial driver: scrittura polled con attesa limitata; nessun overflow infinito. Il self-test loopback verifica la comunicazione interna dell'UART.
- Boot UI: tutte le scritture sul framebuffer sono bounds-checked e il driver limita le dimensioni massime. La panic screen è best-effort e non alloca né acquisisce lock.
- Superficie `unsafe`: confinata a port I/O UART, scrittura pixel volatile, lettura delle strutture del protocollo Limine e cella globale single-core; ogni blocco ha un commento di sicurezza. Il resto del codice è Rust sicuro.

Cosa **non** esiste ancora e quindi non va assunto:

- Separazione kernel/userspace, protezione della memoria tra processi, permessi file, firewall, gestione utenti, cifratura dei segreti, aggiornamenti firmati, auditing.
- Difese contro attacchi fisici o DMA, hardening del compilatore, stack canary, KASLR.

## Segreti

- In 0.1.0 non esistono segreti: nessuna API key, nessun token, nessuna credenziale nel repository, nella ISO, nei log o nei test.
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

1. **0.2+**: TSS e GDT proprie, IDT con gestori di fault, stack di kernel per processo, W^X e page table proprie.
2. **Userspace e privilegi**: processi in Ring 3, syscall con validazione rigorosa di puntatori e lunghezze, capability-based IPC, supervisore di servizi.
3. **Segreti**: servizio dedicato con archivio cifrato (passphrase utente), accesso mediato e audit; mai visibili al kernel in chiaro né agli altri processi.
4. **Filesystem**: permessi, proprietari, mount con opzioni, protezione da path traversal e corruzione.
5. **Networking**: stack con validazione dei pacchetti, firewall implementabile (regole per porta/protocollo/indirizzo), nessun servizio esposto di default.
6. **AI**: consenso registrato, conferma esplicita per comandi, redazione dei segreti, timeout e limiti di risposta, nessun eseguibile suggerito lanciato in automatico.
7. **Boot**: verifica hash di configurazione e kernel (Limine supporta hash blake2b nei path), documento di minacce aggiornato, test di sicurezza in CI.

## Segnalazioni

Il progetto è sperimentale e non ha ancora un canale di sicurezza dedicato. Aprire una issue pubblica **senza** includere segreti, dati personali o dettagli sfruttabili; per problemi sensibili attendere un canale privato che verrà definito prima della 1.0.
