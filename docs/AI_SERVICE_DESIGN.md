# Progettazione del servizio AI userspace (milestone 0.6)

> **Stato: IMPLEMENTAZIONE IN CORSO — 0.6-A1 e 0.6-A2 fatti.** Base verificata: GEMINI-OS **0.5.0** (112 test host, 126 controlli QEMU BIOS/UEFI), **0.6-A1** (processi Ring 3, scheduler, ELF loader, syscall) e **0.6-A2** (canali IPC, handle, capability, supervisore kernel, attesa bloccante e timeout) e **0.6-A3 parziale** (socket API per processi con `CAP_NET`, connect/send/recv/close/resolve bloccanti, test HTTP reale da Ring 3; 119 test host, 144 controlli QEMU BIOS/UEFI). `services/ai-service/`, il crate TLS, TCP robusto su WAN, HTTP/1.1, JSON e RTC/CSPRNG **non esistono ancora**: restano da fare nelle fasi 0.6-A4..A5 e 0.6-B. Il documento dice cosa manca, in che ordine va costruito e come si verifica.

Documenti collegati: [AI.md](AI.md) (requisiti e configurazione prevista), [ARCHITECTURE.md](ARCHITECTURE.md), [SECURITY.md](SECURITY.md), [ROADMAP.md](ROADMAP.md), [COMPATIBILITY.md](COMPATIBILITY.md), [TESTING.md](TESTING.md).

## 1. Obiettivo e confini

Il servizio AI è un **processo userspace separato dal kernel**. Parla con due provider:

- **Ollama**: API HTTP su endpoint configurabile (di solito nella rete locale, `http://<host>:11434`; può essere HTTPS dietro reverse proxy).
- **Google Gemini**: API HTTPS su `https://generativelanguage.googleapis.com`, con verifica TLS obbligatoria e chiave nell'header `x-goog-api-key`.

Il servizio offre: selettore provider deterministico, chat con streaming, cronologia locale, configurazione senza segreti, consenso esplicito per i provider remoti, redazione dei segreti nei log. Il kernel non conosce prompt, risposte, chiavi o cronologia.

**Non è un obiettivo del 0.6**: desktop grafico (0.7), inferenza locale dentro GEMINI-OS, esecuzione automatica di comandi suggeriti dall'AI, tool calling, immagini o allegati, TLS lato server, HTTP/2, IPv6, ARMv6 (0.8), installer (0.9).

## 2. Base reale verificata (0.5.0)

| Pezzo | Stato reale | File / prova | Riusabile nel 0.6? |
|---|---|---|---|
| Stack IPv4 in kernel | Ethernet, ARP, IPv4, ICMP, UDP, TCP, DHCP client, DNS A, firewall in ingresso; 14 test host | `crates/gemini-net/`, `kernel/src/net/mod.rs` | Sì, come base del socket layer |
| Driver NIC | Intel e1000 82540EM, polled DMA, MMIO 128 KiB, 1 NIC | `drivers/e1000/`, `kernel/src/net/e1000.rs` | Sì, invariato |
| Servizio HTTP 8080 e `fetch` | Solo per il terminale; HTTP/1.0; una connessione client e una server; corpo `fetch` max 600 byte | `kernel/src/net/mod.rs` | No, troppo limitato: serve un client HTTP/1.1 nuovo |
| TCP | Header 20 byte senza opzioni; finestra fissa 4096; buffer client 2048 byte; nessuna ritrasmissione completa | `crates/gemini-net/src/tcp.rs`, `kernel/src/net/mod.rs` | Base da estendere |
| Rete | DHCP al boot, `netconfig`, DNS A, `ping`, `dns`, `fetch`, `fw`; tutto in Ring 0 | `kernel/src/terminal.rs`, `kernel/src/net/mod.rs` | Sì, dietro syscall |
| Processi | **Nessun processo, nessuno scheduler, nessuna syscall, nessun Ring 3** | `kernel/src/main.rs` (main loop unico) | No |
| GDT/TSS/IDT | GDT con 5 slot: null, kernel code `0x08`, kernel data `0x10`, TSS `0x18`; IDT con gate DPL 0; `InterruptFrame` solo Ring 0 | `kernel/src/arch/x86_64/{gdt.rs,idt.rs}` | Base da estendere |
| Memoria | PMM bitmap; paging proprio solo per heap (64 pagine, 256 KiB), MMIO APIC, MMIO e1000; pagine RW senza NX | `kernel/src/{paging.rs,memory.rs,pmm.rs}` | Base da estendere |
| Disco e filesystem | ATA PIO LBA28 primary master; GemFS v1: file max 4096 byte, 64 inode, 128 voci per directory, path 4 livelli, max 2 MiB; niente journal, niente cifratura, solo uid 0 | `kernel/src/{disk.rs,fs.rs}`, `crates/gemini-fs/` | Parziale: troppo piccolo per cronologia e archivio segreti |
| Tempo | Solo tick PIT a 100 Hz dal boot; nessun orologio di calendario, nessun RTC | `kernel/src/timer.rs` | No per TLS (serve UTC) |
| Casuale | Nessun CSPRNG, nessun RDRAND, nessun seed | — | No per TLS |
| Crittografia | Nessun hash, AEAD, X25519, bigint, ASN.1/X.509, TLS | — | No per TLS |
| Configurazione servizi | Nessun supervisore, nessuna IPC, nessun ELF utente | — | No |

## 3. Cosa manca oggi (riepilogo)

| # | Prerequisito | Stato in 0.5.0 | Blocca il 0.6? |
|---|---|---|---|
| P1 | Scheduler e processi Ring 3, memoria per processo, ELF loader | **Fatto in 0.6-A1** | **Sì** |
| P2 | Syscall ABI con validazione di puntatori e lunghezze | **Parziale in 0.6-A1**: `exit`, `write`, `getpid`, `yield`; mancano IPC, socket, file | **Sì** |
| P3 | IPC tra processi (canali con handle/capability) e supervisore minimo | **Fatto in 0.6-A2** (canali, handle, capacità, attesa bloccante, supervisore kernel; self-test IPC) | **Sì** |
| P4 | Socket API per processi e TCP adatto a WAN (più connessioni, ritrasmissione, flusso) | **Parziale in 0.6-A3**: socket API e percorso TCP per processi funzionante (SYN con ritrasmissione, ricezione 16 KiB, FIN/RST, timeout bloccanti); mancano ritrasmissione dati, riordino, congestione e più socket per processo | **Sì** |
| P5 | Client HTTP/1.1 con chunked, streaming, timeout e limiti | Mancante | **Sì** |
| P6 | Parser e serializer JSON `no_std` con limiti | Mancante | **Sì** |
| P7 | TLS 1.3 con verifica certificati, hostname e catena | Mancante | **Sì** |
| P8 | CSPRNG seminato (RDRAND se presente + jitter) | Mancante | **Sì** |
| P9 | Orologio UTC (RTC CMOS) per validità certificati | Mancante | **Sì** |
| P10 | Archivio root CA (bundle Mozilla) incluso e verificato | Mancante | **Sì** |
| P11 | Spazio filesystem per configurazione e cronologia | Parziale: GemFS v1, file 4 KiB | **Sì, con limiti dichiarati** (GemFS v2 per cronologia completa) |
| P12 | Segreti: input senza eco, memoria del supervisore, zeroize | Mancante (nessun archivio cifrato) | **Sì**, in forma minima |
| P13 | Test TLS/HTTPS con CA di test e server mock | Mancante | **Sì** per la CI |
| P14 | Verifica con Ollama reale e Gemini reale | Non eseguita | No per il codice; **sì** per dichiarare "verificato" |

## 4. Prerequisiti di piattaforma (fase 0.6-A)

### 4.1 Processi, memoria e Ring 3 (P1)

Cosa manca oggi, con prova nel codice:

- La GDT ha solo selettori kernel (`0x08`, `0x10`) e TSS (`0x18`): non ci sono selettori user code/data (per esempio `0x20`/`0x28` con DPL 3).
- La TSS (104 byte) imposta solo `IST1` (double fault) e `IST2` (NMI); `rsp0` (offset 4) è zero e serve per passare allo stack kernel quando un interrupt o una syscall arriva da Ring 3.
- L'IDT usa gate `0x8E` (DPL 0); un gate DPL 3 per le syscall non esiste. `InterruptFrame` non ha i campi `rsp`/`ss` che la CPU spinge quando cambia livello di privilegio.
- `paging.rs` sa mappare solo pagine `present | writable` (più PWT/PCD per MMIO), senza bit U/S, senza NX e senza `invlpg` di un intero spazio. Il CR3 attivo è quello di Limine; esiste una sola mappa: heap kernel nello slot 510, kernel nello slot 511, HHDM nello slot 256. Non esiste un PML4 per processo.
- `EFER.NXE` non è abilitato; le pagine heap sono RW senza NX. Non c'è W^X.
- Il kernel è un unico ELF caricato da Limine; non esiste un loader ELF64 per processi, né heap/stack utente.
- Il main loop (`sti; hlt` + eventi tastiera) è l'unico flusso di esecuzione; non esiste scheduler, non esistono commutazione di contesto né idle task.
- Un'eccezione (page fault, illegal instruction, GP) in codice utente oggi finisce in `fatal_exception` → panico del kernel. Deve invece terminare il processo colpevole.

Progetto proposto:

- **Scheduler** (`kernel/src/proc/sched.rs`): single-core, preemptivo, round-robin a quantum di 2 tick PIT (20 ms) con priorità solo per il kernel network task; stati `Ready/Running/Blocked/Zombie`; commutazione con salvataggio dei registri callee-saved e `CR3`; idle task che esegue `sti; hlt`; lista processi a capacità fissa (per esempio 8 processi) per evitare heap nel percorso di switch.
- **Processo** (`kernel/src/proc/mod.rs`): PID, stato, PML4 proprio, tabella pagine utente, stack kernel (per esempio 16 KiB) e `TSS.rsp0` aggiornato a ogni switch; stack utente con guard page; quota di frame fisica per processo; `exit`, `wait`, `kill`; un fault in Ring 3 chiude il processo e stampa un log, non manda in panico il kernel.
- **Spazi di indirizzi**: PML4 nuovo dal PMM; copia delle voci supervisor kernel (HHDM slot 256, kernel slot 511, heap/MMIO slot 510) con U/S=0; memoria utente negli slot bassi (0..255) con U/S=1; stack non eseguibile e dati non eseguibili (NX); heap kernel U/S=0. `map_page` viene generalizzato con flag (`USER`, `NX`, `WRITE`). `EFER.NXE` abilitato prima del primo processo.
- **Loader ELF64** (`kernel/src/proc/elf.rs`): solo `ET_EXEC` x86_64, `PT_LOAD`, niente interpreti, niente sezioni; verifica offset/dimensione/virtual address, W^X (segmento con `PF_X` e `PF_W` insieme rifiutato), limite dimensione (per esempio 256 KiB per processo), immagine letta da GemFS o da una partizione/initrd in sola lettura; stack a indirizzo fisso con guard page.
- **Syscall**: per il 0.6 si usa il vettore `0x80` con interrupt gate DPL 3 (riusa stub e frame esistenti; costo accettabile). In futuro si può passare a `syscall`/`sysret` con MSR `LSTAR/STAR/SFMASK` e `swapgs`. Argomenti: `rax` numero, `rdi/rsi/rdx/r10/r8/r9`; ritorno in `rax` (`0` o errore negativo); nessun puntatore kernel accettato.
- **Validazione puntatori** (`kernel/src/proc/uaccess.rs`): `copy_from_user`/`copy_to_user` controllano che l'intervallo sia interamente in memoria utente mappata del processo, con U/S=1, non overflow, non canonico, non kernel; ogni buffer ha un tetto massimo; i percorsi di rete, filesystem e IPC copiano sempre prima di usare i dati. Nessuna `unsafe` con puntatori utente fuori da questo modulo.
- **GDT**: aggiungere user code `0x20` (DPL 3) e user data `0x28` (DPL 3), TSS `0x18` invariato ma con `rsp0`; `iretq` verso Ring 3 con `cs=0x23`, `ss=0x2B`.

### 4.2 IPC e supervisore (P3)

- **Canali IPC** (`kernel/src/ipc.rs`): coppie di code circolari con capacità limitata (per esempio 8 KiB per canale), create dal kernel; ogni estremità è un **handle** di proprietà di un processo, non un indirizzo globale. Operazioni: `ipc_send(handle, buf, len)`, `ipc_recv(handle, buf, max_len)`, `ipc_wait(handle, timeout_ms)`; attesa bloccante gestita dallo scheduler (niente busy polling); chiusura di un'estremità notificata all'altra.
- **Supervisore 0.6**: per il 0.6 è un kernel thread privilegiato minimale (`kernel/src/proc/supervisor.rs`) che carica `ai-service` da GemFS, crea il canale IPC con il terminale, assegna le capability e avvia il processo. Diventerà un processo `init` in userspace nel 0.7. Il supervisore è Trusted Computing Base: nel 0.6 non è isolato dal kernel.
- **Capability**: ogni processo riceve: socket (create/connect/send/recv/close), risoluzione DNS, orologio, random, accesso filesystem limitato a `/ai/`, canale IPC del terminale. Nessuna capability NIC/PCI/DMA, nessun accesso a memoria kernel o di altri processi.
- **Terminale**: aggiunge i comandi del client AI (per esempio `ai status`, `ai chat ...`, `ai consent ...`) che parlano con `ai-service` via IPC e stampano le risposte; il terminale resta un kernel task nel 0.6.

### 4.3 Percorso di rete per i processi (P4)

Oggi lo stack è solo kernel e il suo poll è chiamato dal main loop e dai cicli di attesa dei comandi (`kernel/src/net/mod.rs`). Per un processo TLS/HTTP che resta in attesa mentre la rete lavora servono tre cambi:

1. **Socket API in kernel** (`kernel/src/net/socket.rs`): socket TCP solo client (`AF_INET`, `SOCK_STREAM`), al massimo 4 socket contemporanei, buffer circolari da 16 KiB per direzione (allocati dal kernel, non dal processo), stati `Closed/SynSent/Established/FinWait/Closing/TimeWait/Error`. Syscall proposte (numeri assegnati in `crates/gemini-abi`): `net_socket() -> fd`, `net_connect(fd, ip, port, timeout_ms)`, `net_send(fd, buf, len)`, `net_recv(fd, buf, len, timeout_ms) -> n`, `net_close(fd)`, `net_resolve(name, out_ip)`, `net_info(out)`. `fd` è un handle nel processo, non un indice globale; il firewall in ingresso 0.5 resta per il servizio 8080.
2. **Polling indipendente dal processo**: `net::poll()` passa a un kernel network task schedulato a ogni tick (100 Hz) o su richiesta; un processo in `net_connect`/`net_recv` è `Blocked` sullo scheduler e viene svegliato quando arrivano dati, FIN/RST o timeout. Nessuna syscall fa busy polling. La tastiera e il terminale restano reattivi durante una richiesta AI.
3. **TCP adatto a WAN** (`crates/gemini-net/src/tcp.rs` esteso, stato di connessione in kernel): oggi mancano opzioni, ritrasmissione, controllo di flusso/congestione, più connessioni e finestra grande. Da aggiungere: MSS 1460, più connessioni, ritrasmissione su timeout (RTO iniziale 200 ms, raddoppio, max 5 tentativi), riassemblaggio dei segmenti fuori ordine, finestra di ricezione 16 KiB, crescita del congestion window minima (slow start + AIMD, senza SACK/timestamp/window scaling), chiusura ordinata FIN/ACK, RST, TIME_WAIT breve, timeout di inattività. Senza frammentazione IP (0.5) si assume MTU 1500 con DF: una rete con MTU più bassa fallisce in modo esplicito.

`net_resolve` usa il resolver configurato (DHCP o `netconfig`); solo record A, IPv4. Il servizio AI non parla mai con la NIC o con il driver e1000: passa solo dalle syscall socket. Un futuro firewall in uscita potrà essere aggiunto nel socket layer senza cambiare il servizio.

### 4.4 HTTP/1.1 e JSON (P5, P6)

- Il `fetch` del kernel non basta: HTTP/1.0, una richiesta per connessione, corpo massimo 600 byte, nessun header parsing. Il servizio avrà un client HTTP/1.1 proprio (`crates/gemini-http`, `no_std` + `alloc`): richiesta `Connection: close` con `Host`, `Content-Type`, `Content-Length`, header extra (per Gemini `x-goog-api-key`); risposta con status line, header case-insensitive, `Content-Length`, `Transfer-Encoding: chunked` o corpo fino a chiusura; API di streaming che restituisce i byte appena arrivano; limiti: header 8 KiB, corpo 1 MiB, riga 8 KiB, timeout di connessione 10 s e di inattività 30 s, cancellazione su richiesta; niente keep-alive, redirect, proxy, HTTP/2, TLS dentro il client (TLS è uno strato sotto, `Stream`).
- Parser SSE e NDJSON come moduli sopra il client: ogni evento `data: {...}` o riga JSON viene passato al provider con limiti di dimensione; righe vuote e commenti ignorati.
- **JSON** (`crates/gemini-json`, `no_std` + `alloc`): parser stretto con profondità massima (16), stringhe UTF-8 con escape, numeri interi e booleani, niente duplicati ambigui, limiti di dimensione; serializer per i corpi richiesta. Test host con casi validi e malformati; niente dipendenze `serde` esterne in questa fase.
- **URL**: parser minimale (`http`/`https`, host, porta, path) con rifiuto di userinfo, spazi, byte di controllo e stringhe oltre 256 byte; niente query arbitraria per Gemini (l'API usa header e path; `alt=sse` è un parametro fisso ammesso).

## 5. TLS con verifica certificati (P7–P10)

TLS è il prerequisito a rischio più alto. Oggi non esiste nulla: nessun hash, nessun AEAD, nessuno scambio di chiavi, nessun ASN.1/X.509, nessun generatore casuale, nessun orologio di calendario, nessun archivio CA.

### 5.1 Requisiti minimi accettabili

- **Versione**: TLS 1.3 client soltanto. TLS 1.2 non è supportato: se il server non offre 1.3 la connessione fallisce con errore chiaro. Niente resumption, niente 0-RTT, niente renegotiation, niente PSK.
- **Suite**: `TLS_AES_128_GCM_SHA256` come suite base; `TLS_CHACHA20_POLY1305_SHA256` opzionale. Key share `X25519`. HKDF-SHA256, transcript SHA-256, record layer cifrato, `close_notify`.
- **Estensioni**: SNI, ALPN `http/1.1` (niente HTTP/2), `supported_versions` 1.3, `signature_algorithms` coerenti con la verifica certificati.
- **Verifica obbligatoria, senza interruttori**: catena fino a una root fidata del bundle incluso; firma di ogni certificato (ECDSA P-256/P-384, RSA-PSS, RSA PKCS#1 v1.5); validità `notBefore`/`notAfter` con orologio UTC; `basicConstraints` CA e `pathLen`; `keyUsage`/`keyCertSign`; EKU `serverAuth`; nome del server nelle SAN DNS (wildcard solo al primo label, come RFC 6125; niente fallback al CN); `CertificateVerify` sul transcript; `Finished` verificato. Nessun flag `insecure`, nessuna funzione di verifica disattivabile, nessun fallback in chiaro da HTTPS a HTTP.
- **Limiti**: record TLS massimo 16 KiB + overhead (circa 16.4 KiB), che richiede un buffer TCP di almeno 16 KiB; certificato massimo 16 KiB, catena massimo 6 certificati, handshake massimo 64 KiB.
- **Fuori portata, dichiarato**: revoca CRL/OCSP (salvo eventuale controllo della risposta OCSP staple, da valutare in 0.6-B), Certificate Transparency, pinning, TLS 1.2, client certificate, rilevamento MITM oltre la verifica standard.

### 5.2 Orario UTC (P9)

La validità dei certificati richiede data e ora UTC. Oggi esiste solo il contatore di tick PIT dal boot. Progetto: driver RTC CMOS (`kernel/src/rtc.rs`, porte `0x70`/`0x71`, registri secondi/minuti/ora/giorno/mese/anno, gestione BCD/binario, 12/24 h, century register se presente) letto al boot e esposto con syscall `clock_gettime`; il tempo monotono resta il PIT. Se l'RTC non risponde o restituisce una data fuori intervallo (per esempio prima del 2025 o dopo il 2100) il servizio dichiara TLS non disponibile e non tenta connessioni. **Limite dichiarato**: l'orologio del guest è controllato dall'host/firmware e non è autenticato; un host ostile può spostarlo e far accettare un certificato scaduto. SNTP (non autenticato) può essere aggiunto dopo, ma non elimina il problema alla radice.

### 5.3 Entropia e CSPRNG (P8)

TLS richiede byte casuali imprevedibili per `ClientHello.random`, chiavi effimere X25519 e chiavi di sessione. Oggi non c'è alcuna sorgente. Progetto: modulo `kernel/src/random.rs` con DRBG ChaCha20 (o AES-CTR) con re-seed, buffer di entropia iniziale da: `RDRAND` se `CPUID.07H:EBX[18]` esiste (attenzione: il modello CPU predefinito di QEMU può non offrirlo; verificare con `-cpu max` nei test e con CPU diverse), jitter di PIT/TSC, punti temporali di IRQ tastiera e di eventi di rete, MAC e dati RTC. Syscall `random(buf, len)`. Se l'entropia stimata è insufficiente all'avvio, il servizio rifiuta TLS (fail closed). **Limite dichiarato**: la qualità dell'entropia non è verificabile in software; i test possono controllare solo che il DRBG non si ripeta e che gli output differiscano tra avvi; su hardware reale senza RDRAND resterebbe solo jitter, da valutare prima di dichiarare TLS robusto.

### 5.4 Bundle root CA (P10)

GemFS v1 non può contenere il bundle (file max 4096 byte, filesystem max 2 MiB) e non esiste un trust store di sistema. Progetto: bundle root **Mozilla CA** (formato PEM/DER) incluso come risorsa in sola lettura nel servizio (`services/ai-service/src/roots.rs` o file `roots.bin` embedded), con provenienza, data di snapshot, licenza e SHA256 documentati in `services/ai-service/ROOTS.md`; aggiornamento solo con una nuova build. In test si aggiunge una root di test separata solo nella build di test (feature `test-roots`), mai nella ISO di release, con controllo automatico che l'artefatto di release non la contenga.

### 5.5 Scelta della libreria TLS: adottare, non scrivere

Scrivere crittografia e X.509 da zero è inaccettabile per un servizio che deve verificare certificati. Il progetto adotta una libreria Rust revisionata, `no_std` con `alloc`, e unisce il buco con uno **spike** breve (fase 0.6-A4) prima di impegnare il resto del lavoro:

| Opzione | Stato noto (ricerca web, dicembre 2026) | Valutazione |
|---|---|---|
| **`embedded-tls`** (Embassy, `github.com/embassy-rs/embedded-tls`) | TLS 1.3 nativo `no_std`, modi async e blocking, usa `embassy-crypto`; supporta verifica certificati con `webpki::CertVerifier` (`rustls-webpki`, funziona senza `std`) con feature `p256`/`p384`/`ed25519`/`rsa`; il verifier `rustpki` accetta solo certificati firmati direttamente dalla root | **Candidato principale**: include il verifier `rustls-webpki` senza std; da verificare con spike: versione, licenza, completezza della verifica hostname/validità/EKU, dimensioni, compatibilità con il target `x86_64-unknown-none` e allocatore custom |
| **`rustls`** (`rustls/rustls`) | Provider crittografico sostituibile; il supporto senza `std` è dichiarato come lavoro in corso (issue #3013, aprile 2026: piano per 0.24, `alloc` necessario). Esistono provider RustCrypto sperimentali (`rustls-rustcrypto`, `rustls-pure`) | Alternativa se lo spike `embedded-tls` fallisce e `rustls` no_std diventa utilizzabile; richiede comunque un provider crittografico pure-Rust testato con vettori |
| **Implementazione propria** | — | **Scartata**: rischio troppo alto |

Vincoli per lo spike: niente `std`, niente C o assembly non portabile; dipendenze bloccate in `Cargo.lock`, licenze compatibili, `cargo test` host con vettori RFC 8448 e test negativi (certificato scaduto, host sbagliato, auto-firmato, catena incompleta, firma alterata, CA senza `CA:TRUE`, TLS 1.2 forzato); il crate `gemini-tls` espone solo `connect(stream, hostname) -> Result<TlsStream, TlsError>` con verifica sempre attiva.

## 6. Configurazione, cronologia e segreti (P11, P12)

- **GemFS v1 non basta per una cronologia reale**: file max 4096 byte, 64 inode, 2 MiB totali, nessun journal. Nel 0.6 il servizio accede con syscall a una directory riservata `/ai/` (il terminale non la tocca; il kernel serializza gli accessi single-core): `config` (max 2 KiB), `history/0..3` (al massimo 4 conversazioni, max 3 KiB ciascuna), con potatura della più vecchia e limite visibile all'utente. **Cronologia completa e illimitata = GemFS v2** (blocchi indiretti, file ≥ 64 KiB, disco più grande): prerequisito rimandato, dichiarato come limite del 0.6, non nascosto.
- **Configurazione** (`config`): `provider = auto|ollama|gemini`, `consent_remote = false`, endpoint Ollama (default `http://<host>:11434`, modificabile), modello Ollama, endpoint Gemini (default ufficiale), modello Gemini, timeout. Nessun segreto nel file. `http://` è ammesso solo per endpoint Ollama in loopback o rete privata, con avviso esplicito in chiaro; Gemini richiede sempre `https://` e verifica TLS.
- **Segreti**: in 0.6 la chiave `GEMINI_API_KEY` non viene mai scritta su disco, in configurazione, cronologia o log. Due canali ammessi: (a) canale del supervisore che la inietta nella memoria del servizio (usato dai test con chiave finta); (b) comando interattivo con input senza eco e senza log, tenuto in memoria dal supervisore e passato al servizio. Il servizio copia la chiave in memoria propria, la usa solo nell'header `x-goog-api-key`, la azzera alla chiusura (`zeroize` manuale su buffer) e applica una funzione di redazione a ogni riga di log e di cronologia. **Archivio cifrato con passphrase**: rimandato; dipende da crypto e filesystem robusti (GemFS v2, journal) e non è promesso in 0.6. Un solo utente root: i segreti sono protetti da altri processi e dal disco, non da chi controlla il terminale.

## 7. Architettura del servizio (fase 0.6-B)

```text
Ring 3 (userspace)
  ai-service (ELF64 separato, no_std + alloc, heap proprio con limiti)
    main/event loop IPC  ── richieste del terminale (0.7: desktop)
    config + selector provider (auto | ollama | gemini)
    provider/ollama  ── HTTP/1.1 (gemini-http) + JSON + NDJSON
    provider/gemini  ── TLS 1.3 (gemini-tls, verify sempre attiva) + HTTP/1.1 + JSON + SSE
    history (/ai/history/*), segreti in memoria, redazione
         │ syscall (int 0x80, puntatori validati)
Ring 0 (kernel)
  IPC/capability | file system (/ai) | clock/random | socket client TCP | DNS A | scheduler | e1000 | GemFS/KernelDisk
```

- **Collocazione**: `services/ai-service/` (binario utente) e crate `crates/gemini-{abi,http,json,tls,url}`; il kernel resta senza logica dei provider. Il codice dei provider non è mai nel kernel né nella ISO come modulo kernel.
- **Avvio**: il supervisore (kernel thread nel 0.6) carica l'ELF da GemFS (o initrd in sola lettura), crea il canale IPC con il terminale, concede le capability e avvia il processo; se l'ELF manca o il caricamento fallisce, il terminale risponde "AI non disponibile" senza panic.
- **Protocollo IPC** (versione 1, frame con lunghezza massima 8 KiB, payload JSON con schema validato): richieste `status`, `list_models {provider}`, `chat {request_id, provider, model, messages, stream}`, `cancel {request_id}`, `history_list`, `history_get {id}`, `history_delete {id}`, `consent_set {remote}`, `key_set` (solo canale supervisore); risposte/eventi `ready`, `provider_used {provider, reason}`, `delta {request_id, text}`, `done {request_id, finish_reason, usage?}`, `error {request_id, code, message}`. Un `request_id` alla volta in 0.6; l'event loop usa `ipc_wait` bloccante, non spin.
- **Selettore provider** (deterministico, nessun fallback silenzioso): `auto` → Ollama se configurato, raggiungibile entro il timeout breve (per esempio 2 s su `/api/version`) e con il modello presente in `/api/tags`; altrimenti Gemini solo se chiave presente, `consent_remote = true` e endpoint `https`; altrimenti errore con la causa. L'utente vede sempre quale provider ha risposto.
- **Ollama**: `GET /api/version`, `GET /api/tags`, `POST /api/chat` con `model`, `messages` (`role`/`content`), `stream`; streaming NDJSON con `message.content` e `done`; fallback non-stream (`stream: false`) se lo streaming non è disponibile; timeout di connessione 10 s, inattività 30 s, totale 120 s (configurabili con limiti).
- **Gemini**: `GET /v1beta/models` (con `x-goog-api-key`), `POST /v1beta/models/{model}:streamGenerateContent?alt=sse` (streaming SSE) e `:generateContent` (non-stream); corpo con `contents` (`role`/`parts[].text`); risposta con `candidates[].content.parts[].text`, `finishReason`, `usageMetadata`; errori JSON mappati (401/403/404/429/5xx, timeout, risposta malformata) senza esporre la chiave. I nomi esatti di modelli e versione API sono verificati a runtime con l'elenco modelli; nessun modello hardcoded obbligatorio. La forma esatta delle richieste va confrontata con la documentazione ufficiale Google al momento dell'implementazione.
- **Cronologia**: salvataggio dopo ogni risposta completa (non durante lo streaming), con provider, modello, data (UTC), ruolo e testo; esclusi header e segreti; `history_list`/`history_get`/`history_delete`; limiti dichiarati al punto 6.
- **Consenso**: `consent_remote` default `false`; `chat` verso Gemini o verso Ollama non in loopback/privato senza consenso → errore `consent_required`, nessun pacchetto inviato; il consenso si registra con `consent_set` dopo un messaggio esplicito che dice cosa viene inviato e a quale endpoint.
- **Nessuna esecuzione automatica**: l'output dell'AI è testo; il servizio non esegue comandi, non apre file, non accede alla rete fuori dai provider configurati; in 0.6 niente tool calling, niente function calling.

## 8. Verifica e test (fase 0.6-C)

0.6-A1, 0.6-A2 e 0.6-A3 parziale sono stati eseguiti e documentati in [TESTING.md](TESTING.md) (144 controlli QEMU BIOS/UEFI, fault in Ring 3 isolato al processo, IPC bloccante con timeout, HTTP reale da Ring 3 via socket). Le fasi 0.6-A4, 0.6-A5 e 0.6-B non hanno ancora test: ogni fase deve aggiungere test reali e log a [TESTING.md](TESTING.md) prima di dichiararsi fatta.

### 8.1 Test host (senza QEMU, senza segreti)

- `gemini-json`: parsing/serializzazione, escape, Unicode, limiti di profondità e dimensione, input malformati e troncati.
- `gemini-http`: status line, header, `Content-Length`, chunked, corpo fino a chiusura, streaming a pezzi, timeout, limiti superati, risposta troncata.
- Parser SSE/NDJSON: eventi completi, righe vuote, commenti, `data:` multi-riga, JSON malformato, stream troncato, limiti di riga.
- `gemini-tls`: vettori RFC 8448, handshake completo contro server mock in memoria o locale, casi negativi (certificato scaduto, host sbagliato, auto-firmato, catena incompleta, root non fidata, CA senza `CA:TRUE`, firma alterata, EKU sbagliato, TLS 1.2 forzato, record alterato, `Finished` errato).
- CSPRNG: nessuna ripetizione, output diversi tra seed diversi, fail closed senza entropia.
- Selettore provider: regole `auto`, `consent_remote`, endpoint non raggiungibile, modello assente, chiave assente; sempre nessun fallback silenzioso.
- Redazione: chiave e header `x-goog-api-key` assenti da log, errori, cronologia e configurazione; `zeroize` verificato.
- Configurazione e URL: campi mancanti, URL non validi, `http://` remoto rifiutato per Gemini, limiti di dimensione.
- TCP esteso: ritrasmissione, riassemblaggio, finestra, chiusura, più connessioni (test host su `gemini-net`).

### 8.2 Test QEMU BIOS e UEFI (CI)

- **Processi**: avvio di un processo Ring 3 di prova, scrittura via syscall, `exit`, `wait`; un accesso a memoria kernel da Ring 3 termina solo il processo; due processi non leggono la memoria l'altro; un fault in Ring 3 non manda in panico il kernel.
- **IPC**: echo terminale ↔ `ai-service`; un servizio che muore non blocca il terminale.
- **Rete per processi**: `ai-service` scarica da un server HTTP locale del host (`10.0.2.2`, Python) un corpo di almeno 64 KiB con chunked; timeout e connessione rifiutata gestiti; il terminale resta reattivo durante l'attesa.
- **Ollama mock** (HTTP, host `10.0.2.2:11434` o porta locale inoltrata): `/api/version`, `/api/tags`, `/api/chat` con streaming NDJSON e non-stream; risposte, errori 404/500, timeout, stream troncato; provider mostrato all'utente.
- **Gemini mock** (HTTPS con CA di test nella build di test): handshake TLS 1.3, streaming SSE, non-stream, elenco modelli, errori 401/429/500, JSON malformato; certificato scaduto, host sbagliato e CA non fidata rifiutati; TLS 1.2 rifiutato; scansione del log e della cronologia per verificare che la chiave finta non compaia.
- **Consenso e cronologia**: nessun pacchetto verso Gemini senza `consent_remote`; cronologia letta dopo un riavvio (stesso disco), limiti e potatura rispettati, cancellazione funzionante.
- **Artefatto**: l'ELF di `ai-service` è un file separato nella ISO/GemFS; la ISO di release non contiene root di test né chiavi; `readelf` conferma che non è linkato nel kernel.

### 8.3 Verifica con provider reali (fuori CI, manuale)

- **Ollama reale** su una macchina della rete locale: il guest QEMU (rete utente) raggiunge l'IP del host; test di `status`, elenco modelli, chat con streaming. Se la rete utente non raggiunge l'IP LAN, usare un inoltro porta del host verso QEMU o documentare il limite.
- **Gemini reale**: solo su richiesta dell'utente, con la sua chiave inserita senza eco, consenso remoto esplicito; una richiesta di prova e controllo che la chiave non compaia in log, cronologia o schermo. Senza chiave utente questo test **non** viene eseguito e la matrice resta "non verificato con Gemini reale".
- VirtualBox, hardware reale, Raspberry Pi 1 e CI GitHub restano non verificati anche dopo il 0.6, salvo prove specifiche.

## 9. Rischi e decisioni aperte

| Rischio | Impatto | Mitigazione prevista |
|---|---|---|
| TLS e X.509 sono complessi; una libreria `no_std` scelta può non coprire tutte le verifiche | Alto | Spike 0.6-A4 con test negativi; se nessuna libreria soddisfa i requisiti, il 0.6-B si ferma e si rivaluta (niente modalità insicura) |
| TCP 0.5 non è robusto su WAN reale (perdite, riordino, più flussi) | Alto | Fase 0.6-A3 con test host e QEMU; limite dichiarato se la finestra resta 16 KiB |
| Orologio RTC non autenticato | Medio | Fail closed se data non plausibile; rischio dichiarato; SNTP non risolve la fiducia |
| Entropia debole senza RDRAND | Medio | RDRAND + jitter, DRBG, fail closed; test su CPU diverse; limite dichiarato |
| CA bundle da aggiornare; nessuna revoca CRL/OCSP | Medio | Snapshot datato e verificato; aggiornamento con nuova build; revoca dichiarata fuori portata |
| GemFS v1: cronologia max 4 conversazioni da 3 KiB, niente journal | Medio | Limite esplicito; GemFS v2 prerequisito per cronologia completa |
| Segreti: un solo utente root, niente archivio cifrato | Medio | Chiave solo in memoria, input senza eco, redazione; nessuna persistenza in chiaro; utente avvisato |
| `ai-service` in userspace ma supervisore e socket nel kernel | Basso/Medio | Syscall con validazione rigorosa, capability minime, nessun accesso NIC/DMA; supervisore in userspace nel 0.7 |
| Ampiezza del milestone (processi + TCP + TLS + AI) | Alto | Fasi con criteri di ingresso; ogni fase ha test e documentazione propri; nessuna fase si dichiara fatta senza log |

## 10. Criteri di accettazione del 0.6 (definition of done)

1. `services/ai-service/` è un ELF64 separato che gira in Ring 3 e non è linkato nel kernel; il kernel non contiene logica dei provider né chiavi.
2. Tutti i test host e i test QEMU BIOS/UEFI delle fasi 0.6-A e 0.6-B sono verdi in CI, con log e artefatti in [TESTING.md](TESTING.md).
3. Ollama mock e Gemini mock (HTTPS con CA di test) funzionano in QEMU, inclusi streaming, errori, timeout e cancellazione.
4. TLS rifiuta certificati non validi e TLS 1.2; non esiste alcun interruttore per disattivare la verifica; la ISO di release non contiene root di test.
5. Il consenso remoto è obbligatorio e verificato; `auto` non passa a Gemini senza consenso.
6. Nessuna chiave o header segreto compare in repository, ISO, configurazione, cronologia, log o screenshot; i test di redazione passano.
7. La cronologia sopravvive a un riavvio entro i limiti dichiarati; la configurazione è validata.
8. [AI.md](AI.md), [AI_SERVICE_DESIGN.md](AI_SERVICE_DESIGN.md), [ARCHITECTURE.md](ARCHITECTURE.md), [SECURITY.md](SECURITY.md), [COMPATIBILITY.md](COMPATIBILITY.md), [ROADMAP.md](ROADMAP.md), [TESTING.md](TESTING.md), README e CHANGELOG sono aggiornati con ciò che è stato verificato e ciò che non lo è (Ollama reale, Gemini reale, VirtualBox, hardware, Pi 1).

## 11. File previsti (non esistono ancora)

```text
crates/gemini-abi/        numeri e strutture delle syscall condivise tra kernel e userspace
crates/gemini-http/       client HTTP/1.1 con chunked, streaming, timeout, limiti
crates/gemini-json/       parser e serializer JSON no_std con limiti
crates/gemini-tls/        TLS 1.3 client con verifica certificati (wrapper della libreria scelta)
crates/gemini-url/        parsing URL http/https
kernel/src/proc/          processi, scheduler, ELF loader, uaccess, supervisore
kernel/src/ipc.rs         canali IPC con handle/capability
kernel/src/net/socket.rs  socket TCP client per processi
kernel/src/rtc.rs         orologio UTC da CMOS
kernel/src/random.rs      CSPRNG (RDRAND + jitter + DRBG)
services/ai-service/      binario userspace: config, selector, provider Ollama/Gemini, cronologia, segreti, redazione
```

Questi file verranno creati solo quando conterranno codice reale e test. La presenza di questo elenco non è una prova di implementazione: lo stato resta **progettazione, non implementato**.
