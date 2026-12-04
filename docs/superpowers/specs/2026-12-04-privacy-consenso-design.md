# Informativa privacy e consenso alla registrazione — design

Riguarda backend (`rust_postgre`) e client (`rust_postgre_client`).

## Perché

VO2maxxy diventa pubblica: chiunque online può registrarsi. Il titolare la pubblica come
**privato**, ma il GDPR si applica comunque, perché l'esenzione per uso personale o domestico non
copre un servizio aperto al pubblico. L'app tratta dati delicati:

- **tracciati GPS** nei file delle attività, che rivelano ad esempio dove l'utente abita;
- **frequenza cardiaca**: valori medi e massimi delle attività, FC massima e a riposo nel
  profilo. Le autorità tendono a considerarla un **dato relativo alla salute** (art. 9 GDPR), che
  richiede un consenso esplicito e libero.

Oggi non c'è né un'informativa né un consenso. L'obiettivo è poter aprire l'app al pubblico con:

1. un'informativa chiara e accessibile a tutti;
2. un consenso dimostrabile;
3. un consenso sulla frequenza cardiaca davvero libero: chi lo rifiuta usa comunque l'app.

Questo design non è una consulenza legale. Il testo dell'informativa va fatto rileggere a un
esperto prima dell'apertura al pubblico.

## Obiettivi

- Pagina **Informativa privacy** pubblica (senza login), in italiano e inglese.
- Alla registrazione, **due consensi separati**, entrambi non spuntati all'inizio:
  1. **servizio** (obbligatorio): informativa letta, trattamento dei dati per usare l'app;
  2. **frequenza cardiaca** (facoltativo).
- Il backend **registra** data e ora di ciascun consenso e la versione dell'informativa accettata.
- Chi non dà il consenso alla frequenza cardiaca non ha dati cardiaci salvati, da nessuna parte.
- Il consenso alla frequenza cardiaca si può **dare o revocare in qualsiasi momento** dal profilo.
  Alla revoca, i dati cardiaci già salvati vengono cancellati.

## Non obiettivi

- Termini d'uso (pagina separata, in un secondo momento).
- Banner dei cookie: non serve. L'app salva nel browser solo il token di accesso e la lingua, che
  sono strumenti tecnici, e il font è già servito dall'app (PR `chore/self-host-font`).
- Esportazione automatica dei dati (portabilità): per ora si chiede via email, come indicato
  nell'informativa.
- Schermata di consenso per gli account già esistenti: in produzione ci sono solo account di
  prova, che il titolare sistema a mano.
- Riconsenso quando cambia l'informativa: si salva la versione accettata, così sarà possibile
  aggiungerlo in futuro, ma il meccanismo non è incluso ora.

## Anti-obiettivi (cose che renderebbero il lavoro un fallimento)

- Un consenso cardiaco obbligatorio o già spuntato.
- Valori di frequenza cardiaca **misurati** salvati per chi non ha dato il consenso. Vale anche
  dentro il file originale conservato. Gli **obiettivi di frequenza cardiaca** negli allenamenti
  pianificati e nei modelli (`StepTarget::HeartRate`) sono prescrizioni scritte da atleta o coach,
  non misure: restano fuori dal consenso e si possono usare comunque.
- Un'informativa raggiungibile solo dopo il login.
- Un aspetto diverso dal resto dell'app: si usano il tema `--ui-*` / `ui-*` esistente, i
  componenti e le icone già presenti.

## Decisioni del titolare

- Titolare del trattamento: **Massimiliano Gasaro**, privato, contatto
  **gasaromassimiliano@gmail.com**. Questi dati compaiono nell'informativa pubblica: il titolare
  lo ha chiesto esplicitamente.
- Destinatari: chiunque online.
- Due caselle separate: servizio obbligatoria, frequenza cardiaca facoltativa.
- Account esistenti: nessuna schermata, li sistema a mano.

## Comportamento

### Registrazione (`/register`)

Sotto i campi esistenti, prima del pulsante:

- [ ] **Obbligatoria:** "Ho almeno 14 anni, ho letto l'[informativa privacy](/privacy) e acconsento
  al trattamento dei miei dati per usare VO2maxxy." Il link apre l'informativa in una nuova scheda,
  così i dati del modulo non si perdono.
- [ ] **Facoltativa:** "Acconsento al trattamento dei dati sulla mia frequenza cardiaca (dalle
  attività importate e dal profilo) per le statistiche di allenamento. Posso revocare il consenso
  in qualsiasi momento dal profilo."

Senza la prima casella il pulsante di registrazione dà un errore sul campo, come gli altri
controlli del modulo. Il backend rifiuta comunque la registrazione senza consenso al servizio
(`400 VALIDATION_FAILED`), così un client che non manda il campo non può aggirarlo.

### Informativa (`/privacy`)

Pagina pubblica, raggiungibile:

- dalla pagina di registrazione (link nella casella);
- dalla pagina di login (link in fondo);
- dal menu dell'app per chi ha fatto l'accesso.

Il testo è nelle traduzioni it/en e dichiara in alto la data di versione (es. "Versione del 4
dicembre 2026"). Contenuti minimi:

1. Titolare e contatto.
2. Dati trattati:
   - account: email, username, ruolo, password cifrata;
   - profilo: lingua, fuso orario, data di nascita, sesso, peso, FTP, ritmo soglia;
   - attività importate, con il file originale e il tracciato GPS;
   - frequenza cardiaca, **solo con consenso**;
   - allenamenti pianificati e modelli;
   - collegamenti con il coach.
3. Finalità: fornire il servizio (archivio attività, statistiche, calendario, condivisione con il
   coach scelto dall'atleta).
4. Basi giuridiche:
   - contratto (art. 6.1.b) per il servizio;
   - consenso esplicito (art. 9.2.a) per la frequenza cardiaca.
5. Chi vede i dati:
   - l'utente;
   - il coach che l'atleta ha collegato, finché il collegamento è attivo;
   - nessun altro utente.
6. Fornitori, che trattano i dati per conto del titolare:
   - Render (server dell'API, Francoforte);
   - Neon (database);
   - Cloudflare (pubblicazione del sito).

   Le regioni e i trasferimenti extra UE sono da verificare nei pannelli dei fornitori: vedi
   "Cose da fare fuori dal codice".
7. Conservazione: finché l'account esiste. Eliminando un'attività o l'account si cancellano i
   relativi dati e file. I backup dei fornitori possono conservarli per un periodo limitato.
8. Diritti: accesso, rettifica, cancellazione (anche dal profilo), limitazione, portabilità (via
   email), opposizione, revoca del consenso (dal profilo, senza effetti sui trattamenti
   precedenti), reclamo al Garante per la protezione dei dati personali (garanteprivacy.it).
9. Strumenti nel browser: token di accesso e lingua salvati nel browser, solo tecnici; nessun
   cookie di profilazione né statistiche di terze parti.
10. Età minima: 14 anni.

### Profilo

Nuova sezione **Privacy**:

- stato del consenso alla frequenza cardiaca, con un interruttore;
- **attivazione:** immediata. Da quel momento i dati cardiaci si salvano. Le attività già
  importate restano senza FC, perché il file originale non è stato conservato;
- **revoca:** finestra di conferma (`app-confirm-modal`), che spiega che verranno cancellati
  definitivamente:
  - FC media e massima di tutte le attività;
  - FC massima e a riposo del profilo;
  - i file originali delle attività.

  Dopo la conferma il backend cancella tutto;
- link all'informativa.

Senza consenso, i campi FC massima e FC a riposo del profilo sono nascosti. Il backend rifiuta
comunque valori FC per chi non ha il consenso.

### Import senza consenso cardiaco

- I valori `avg_hr` e `max_hr` estratti dai file vengono scartati prima del salvataggio.
- Il **file originale non viene conservato**, perché contiene ancora la frequenza cardiaca. Il
  controllo dei duplicati continua a funzionare, perché usa l'hash `file_sha256` salvato nel
  database e non il file. Il file oggi non viene mai riletto, quindi non conservarlo non toglie
  funzioni.
- Con il consenso, l'import resta com'è oggi.

### Dashboard

Senza dati cardiaci, la sezione delle metriche di forma (efficienza, fasce FC) mostra lo stato
vuoto che ha già quando mancano i dati, con un rimando al profilo per dare il consenso. Nella
dashboard dell'atleta vista dal coach il rimando non compare: il consenso lo può dare solo l'atleta.

### Consenso e import in corso

Il consenso cardiaco si controlla al momento del salvataggio di ogni attività, non all'inizio
dell'import: se l'utente revoca mentre un import è in corso, le attività salvate dopo la revoca non
hanno FC e non conservano il file.

### Coach

Il coach vede i dati cardiaci dell'atleta solo se l'atleta ha dato il consenso: senza consenso non
esistono. Nessuna logica in più.

## Dati (backend)

Nuova migration con, sulla tabella `users`:

- `service_consent_at timestamptz` — data e ora del consenso al servizio;
- `privacy_policy_version text` — versione dell'informativa accettata (es. `2026-12-04`);
- `hr_consent_at timestamptz null` — valorizzato se il consenso cardiaco è attivo, `null`
  altrimenti.

Gli utenti già esistenti restano con valori nulli, quindi `service_consent_at` è nullable e il login
continua a funzionare. Sono trattati come **senza consenso cardiaco**: i dati che hanno già restano
dove sono finché il titolare li sistema a mano (sono solo account di prova). Il client nasconde i
campi FC del profilo, quindi non li reinvia e non riceve il `400`. I nuovi utenti hanno sempre
`service_consent_at` valorizzato: lo garantisce la registrazione.

Sulla tabella `activities`, `file_path` e `file_format` diventano nullable: un'attività importata
senza consenso cardiaco, o dopo una revoca, non ha più il file. `file_sha256` resta obbligatorio per
il controllo dei duplicati. Il codice che elimina i file (eliminazione di un'attività, dell'account,
revoca) deve gestire l'assenza del file e continuare a usare il controllo `file_path_in_use`.

**Versione dell'informativa.** Il client invia alla registrazione la versione che ha mostrato
(`privacy_policy_version`). Il backend ha la versione corrente come costante e rifiuta una versione
diversa (`400`, codice dedicato): così il consenso salvato corrisponde sempre al testo che l'utente
ha visto, anche se backend e client vengono pubblicati in momenti diversi. Quando cambia il testo si
aggiornano la costante del backend e il testo con la versione nel client.

## API (backend)

- `POST /api/auth/register`: nuovi campi `service_consent: bool` (deve essere `true`),
  `hr_consent: bool` e `privacy_policy_version: string` (deve coincidere con la versione corrente).
- `GET /api/users/me` (o l'endpoint del profilo): espone `hr_consent` (bool) e
  `privacy_policy_version`.
- Nuovo endpoint per dare o revocare il consenso cardiaco, ad esempio
  `PUT /api/users/me/hr-consent { "consent": bool }`. La revoca cancella i dati cardiaci in una
  transazione; i file originali vengono eliminati dopo il commit. Il formato esatto lo decide il
  builder, coerente con gli endpoint esistenti.
- Aggiornamento del profilo: `max_hr` e `resting_hr` non nulli senza consenso → `400`, con un
  codice d'errore dedicato documentato nel README.
- Documentare i nuovi campi ed endpoint nel README del backend.

## Versioni e rilascio

- È una funzionalità nuova (`feat:`): backend API 0.4.0, client 0.5.0. Riga di compatibilità
  `| 0.5.x | 0.4.0 |` nel README del client.
- Il campo `service_consent` è obbligatorio, quindi i client vecchi non riescono più a registrare
  utenti. Va scritto nella Release dell'API. Si rilascia prima l'API e subito dopo il client.

## Cose da fare fuori dal codice (titolare)

- Accettare o scaricare i contratti per il trattamento dei dati (DPA) di Render, Neon e
  Cloudflare.
- Verificare la regione del database Neon; se possibile, deve essere in UE.
- Tenere un registro dei trattamenti (obbligatorio con dati sanitari, anche per i privati): un
  documento semplice con dati, finalità, fornitori e conservazione.
- Far rileggere il testo dell'informativa prima dell'apertura al pubblico.
- Sistemare a mano gli account di prova esistenti.

## Lasciato al builder

- Struttura dei componenti Angular e dei moduli Rust, nomi interni.
- Formato esatto del nuovo endpoint e dei codici d'errore, coerente con quelli esistenti.
- Impaginazione della pagina informativa, dentro il tema esistente.
- Gestione della migration per gli utenti esistenti, come descritto sopra.

## Decisioni prese da Claude (da confermare)

- Età minima **14 anni**, l'età del consenso digitale in Italia, dichiarata nella casella
  obbligatoria.
- **Peso**, data di nascita e sesso trattati come dati del servizio, non come dati sanitari.
  Solo la frequenza cardiaca ha il consenso separato.
- Senza consenso cardiaco **il file originale non si conserva**.
- La revoca **cancella** i dati cardiaci già salvati, invece di nasconderli.
- Dando il consenso più tardi, le attività già importate **non** recuperano la FC.
- Il link all'informativa dalla registrazione si apre in una **nuova scheda**.
- Gli **obiettivi FC degli allenamenti pianificati** restano fuori dal consenso: sono prescrizioni,
  non misure.
- Gli account esistenti sono trattati come **senza consenso cardiaco**, con i dati lasciati dove sono.
- Il client **invia la versione dell'informativa** mostrata e il backend la verifica.
- Nella dashboard vista dal coach **non compare** il rimando al consenso.
