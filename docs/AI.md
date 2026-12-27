# Assistente AI (Ollama e Google Gemini)

> **Stato: PROGETTAZIONE, NON IMPLEMENTATO in 0.5.0.** Il servizio `services/ai-service/` non esiste ancora e sarà introdotto nel milestone 0.6. Questo documento fissa requisiti, interfacce previste e politiche di sicurezza. La progettazione di dettaglio, i prerequisiti reali mancanti (processi userspace, percorso di rete per i processi, TLS con verifica certificati, CSPRNG, RTC, CA root store) e i criteri di accettazione sono in [AI_SERVICE_DESIGN.md](AI_SERVICE_DESIGN.md). In 0.5.0 il kernel non ha userspace e non contiene alcun client AI, alcuna API key e alcuna cronologia. La 0.5 aggiunge uno stack IPv4 e un servizio HTTP in chiaro dentro il kernel (nessun TLS, nessun userspace): il servizio AI del 0.6 avrà bisogno di TLS per Gemini (oggi assente) e di un percorso di rete per i processi (oggi assente). Il filesystem locale minimale (GemFS, file fino a 4096 byte) potrà ospitare configurazione e cronologia, ma senza cifratura e con soli permessi del proprietario: non è adatto a segreti.

## Architettura prevista

- **Servizio userspace separato dal kernel**: `services/ai-service/`, processo isolato con accesso alla rete solo tramite lo stack di rete di GEMINI-OS. Lo stack di rete esiste dalla 0.5 ma gira ancora in Ring 0 e non esiste userspace: il 0.6 dovrà definire come il servizio accede alla rete (syscall/servizio di rete) e aggiungere TLS per Gemini. Il kernel non conosce API key, prompt, risposte o cronologia.
- **Client HTTP Rust** nel servizio:
  - Ollama: HTTP semplice verso endpoint configurabile (default `http://localhost:11434`, esempio LAN `http://192.168.1.100:11434`), API nativa Ollama.
  - Google Gemini: HTTPS verso l'endpoint ufficiale `https://generativelanguage.googleapis.com`, con verifica TLS obbligatoria.
- **Interfaccia utente**: l'app AI Assistant del desktop (0.7) e la modalità terminale (0.3) parlano con il servizio tramite IPC; il selettore provider e le impostazioni sono nel servizio.
- **Persistenza**: cronologia conversazioni e configurazione in file dell'utente (in futuro sul filesystem di GEMINI-OS, oggi GemFS v1); i segreti non stanno nella configurazione in chiaro.

## Provider e API

| Provider | Endpoint previsto | Autenticazione | Uso |
|---|---|---|---|
| Ollama | `GET {endpoint}/api/version`, `GET {endpoint}/api/tags`, `POST {endpoint}/api/chat` | Nessuna per Ollama locale; eventuale bearer token solo per endpoint protetti, mai salvato in chiaro | Chat con `model`, `messages`, `stream`; streaming NDJSON |
| Gemini | `POST https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent` (streaming: `:streamGenerateContent?alt=sse`), `GET /v1beta/models` per l'elenco modelli | Header `x-goog-api-key` con chiave personale | Chat con `contents`; streaming SSE se supportato |

Note di sicurezza: la chiave Gemini va nell'header `x-goog-api-key`, **non** nella query string (`?key=`) e mai nei log. La versione dell'API e i nomi dei modelli sono verificati a runtime tramite l'elenco modelli; il servizio non presume modelli hardcoded.

## Configurazione prevista

File di configurazione del servizio (senza segreti), esempio `/etc/gemini-ai/config.toml` o nella home utente:

```toml
provider = "auto"            # "ollama" | "gemini" | "auto"
consent_remote = false       # true solo dopo consenso esplicito dell'utente

[ollama]
endpoint = "http://192.168.1.100:11434"
model = "esempio-modello"
timeout_seconds = 30

[gemini]
endpoint = "https://generativelanguage.googleapis.com"
api_version = "v1beta"
model = "esempio-modello"
timeout_seconds = 45
```

Segreti (solo per il servizio, mai in questo repository né nella ISO):

- `GEMINI_API_KEY`: variabile d'ambiente letta dal servizio all'avvio, oppure chiave inserita nell'archivio protetto di GEMINI-OS (file utente cifrato con passphrase, permessi `0600`, sbloccato solo su richiesta dell'utente).
- La chiave non viene mai scritta nel file di configurazione, nella cronologia, nei log, nei core dump, nei commit o nelle immagini.

## Selettore provider

- **Ollama**: usa solo Ollama; errore chiaro se endpoint non raggiungibile o modello assente.
- **Gemini**: usa solo Gemini; richiede chiave configurata e consenso all'invio dati a Google; errore chiaro se manca la chiave o la rete.
- **Automatico**: regola deterministica e trasparente:
  1. se Ollama è configurato, raggiungibile (verifica con timeout breve su `/api/version`) e il modello selezionato è presente in `/api/tags` → Ollama (locale);
  2. altrimenti, se Gemini è configurato con chiave e `consent_remote = true` → Gemini (remoto);
  3. altrimenti → nessun invio e messaggio all'utente con la causa.
  L'utente vede sempre quale provider ha risposto. **Nessun fallback silenzioso** a un provider remoto senza consenso.

## Comportamento richiesto

- **Verifica connessione**: pulsante/comando "Verifica connessione" con esito, latenza e versione server; timeout brevi e separati per connessione e risposta.
- **Timeout**: per richieste normali e streaming; l'utente può annullare; nessun blocco indefinito della UI.
- **Errori**: mappatura di errori di rete, TLS, HTTP (401/403/404/429/5xx), timeout, risposta malformata, modello mancante; messaggi leggibili senza esporre segreti.
- **Streaming**: mostrato incrementalmente se supportato (NDJSON Ollama, SSE Gemini); in caso contrario risposta completa. Il servizio deve funzionare anche senza streaming (fallback non-stream).
- **Cronologia**: conversazioni salvate localmente con titolo, data, provider e modello; l'utente può cancellarle ed esportarle. La cronologia non contiene segreti né header HTTP.
- **Configurazione**: provider, endpoint, modello, timeout, consenso remoto; modifica da UI (0.7) o file; validazione degli input (URL, timeout, nomi modello) prima dell'uso.

## Consenso e sicurezza

- **Nessun invio di dati a un provider senza consenso.** Il consenso è esplicito per provider remoto (Gemini; anche Ollama se l'endpoint non è localhost). La prima richiesta a un provider remoto mostra cosa viene inviato e a quale endpoint.
- **Nessuna esecuzione automatica di comandi suggeriti dall'AI.** Testo e blocchi di codice sono mostrati come testo; se in futuro l'utente vorrà eseguire un comando suggerito, dovrà confermarlo esplicitamente comando per comando, con visualizzazione integrale e nessuna shell automatica. L'AI non ha accesso diretto a file, rete o esecuzione.
- **Segreti**: archivio protetto/ambiente; redazione nei log (la chiave non compare mai); niente chiavi nei test, nei file di esempio o nella CI.
- **TLS**: verifica certificati e hostname obbligatoria; nessuna disattivazione della verifica per workaround.
- **Dati**: le conversazioni restano locali salvo invio esplicito al provider selezionato; il servizio non telefona a casa.

## Raspberry Pi 1 e hardware limitato

Su Raspberry Pi 1 (ARMv6, 512 MB) l'inferenza locale non è realistica e **non va presunta**: il servizio AI, se e quando disponibile, usa esclusivamente provider remoti via rete (Ollama su un'altra macchina o Gemini), con le stesse regole di consenso e timeout. In assenza di rete o di configurazione, l'app mostra "AI non configurata" e non finge risposte.

## Stato dei prerequisiti (0.5.0)

La 0.5.0 non contiene processi userspace, syscall, scheduler, socket per processi, TLS, CSPRNG, orologio RTC o archivio CA. Il servizio AI non può girare in 0.5.0. Il 0.6 è diviso in tre fasi: **0.6-A** prerequisiti di piattaforma (processi, IPC, rete per processi, TLS, HTTP/1.1, JSON), **0.6-B** servizio AI userspace, **0.6-C** verifica con server mock e, fuori CI, provider reali. Dettagli in [AI_SERVICE_DESIGN.md](AI_SERVICE_DESIGN.md).

## Piano di test (0.6)

- Server mock HTTP/HTTPS locali per Ollama e Gemini: richieste, streaming, timeout, errori HTTP, risposte malformate, redazione della chiave nei log.
- Test di consenso: nessuna richiesta parte senza consenso; `auto` non passa a Gemini senza `consent_remote`.
- Test di cronologia e configurazione; nessun segreto nei file prodotti.
- Test su QEMU x86_64 con Ollama reale su rete locale, fuori dalla CI (la CI usa solo mock, senza segreti).
