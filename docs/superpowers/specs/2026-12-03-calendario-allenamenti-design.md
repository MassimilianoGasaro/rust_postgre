# Calendario allenamenti: allenamenti pianificati, libreria, collegamento alle attività

Data: 2026-12-03
Repo: `rust_postgre` (backend). Il client (`rust_postgre_client`) seguirà con un design/piano proprio; questo documento fissa il contratto API che il client userà.

Legenda: **[deciso]** = scelto dal proprietario del progetto; **[scelta del designer]** = default proposto durante il design, modificabile; tutto il resto non marcato è lasciato al builder.

## 1. Intento

Dare all'atleta, e al suo coach, un **calendario degli allenamenti** sul modello di TrainingPeaks/Coros: si pianificano allenamenti strutturati nei giorni, si spostano con drag & drop, e ogni allenamento pianificato si confronta con l'attività realmente svolta (importata da file). È il primo passo verso la visione "piano di allenamento" della Fase 1 (§3 di `2026-11-22-piattaforma-allenamento-fase1-design.md`): l'allenatore aggiunge/modifica/cancella allenamenti del piano dell'atleta.

Questo documento copre **solo il backend**.

## 2. Comportamento richiesto

### 2.1 Chi

- Un allenamento nel calendario di un atleta lo può creare, modificare, spostare ed eliminare **l'atleta stesso o il suo coach** con collegamento `active` **[deciso]**. Il controllo passa da `access_service::resolve_target` (stesso errore `403 ATHLETE_ACCESS_DENIED` di oggi).
- Ogni allenamento pianificato registra chi l'ha creato (`created_by`), per mostrarlo nel client **[scelta del designer]**. Se il collegamento coach-atleta finisce, gli allenamenti creati dal coach **restano** nel calendario dell'atleta **[scelta del designer]**.

### 2.2 Libreria (modelli di allenamento)

- Pagina in cui si creano allenamenti "modello" riutilizzabili **[deciso]**.
- Ogni utente ha la **sua** libreria privata; il coach la usa per pianificare a tutti i suoi atleti; l'atleta **non** vede la libreria del coach **[deciso]**.
- Mettere un modello nel calendario ne crea una **copia**: modificare il pianificato non cambia il modello e viceversa; eliminare il modello non tocca i pianificati **[deciso]**.
- Si può anche creare un allenamento pianificato da zero, senza modello **[deciso]**.

### 2.3 Contenuto di un allenamento (modello o pianificato) **[deciso]**

- **Sport** (obbligatorio): gli stessi valori normalizzati delle attività (`Sport` in `src/parsing/mod.rs`: running, cycling, swimming, walking, hiking, strength, other).
- **Nome** (obbligatorio, max 100 caratteri **[scelta del designer]**).
- **Descrizione** (opzionale, max 300 caratteri).
- **Step** ordinati. Ogni step ha:
  - **tipo**: `warmup` | `active` | `recovery` | `cooldown`;
  - **durata**: `time` (secondi, > 0) | `distance` (metri, > 0) | `lap_button` (fino al tasto lap, nessun valore);
  - **obiettivo**: `none` | `pace` (s/km) | `heart_rate` (bpm) | `power` (W) | `cadence` (rpm/spm), con `min` e `max` **assoluti** (min ≤ max, entrambi > 0). Zone e percentuali **non** in questa fase.
- **Blocco ripetuto**: "ripeti N volte" (2–99 **[scelta del designer]**) che contiene step semplici; **niente blocchi annidati** **[deciso]**.
- Limiti **[scelta del designer]**: al massimo 50 elementi al primo livello e 20 step dentro un blocco.
- **Totali previsti** (durata in secondi, distanza in metri) **[deciso]**: calcolati dal backend dagli step quando possibile, altrimenti inseribili a mano. Regola **[scelta del designer]**:
  - durata calcolata = somma degli step `time` (moltiplicati per le ripetizioni) **solo se tutti** gli step sono `time`; distanza calcolata = analogamente se **tutti** sono `distance`; altrimenti `null`;
  - se la richiesta contiene `planned_duration_s` / `planned_distance_m`, vince il valore manuale;
  - la risposta indica per ciascuno se è calcolato o manuale, così il client può mostrarlo.
- Base Fitness, Load Impact, Intensity Trend e il grafico degli step **non** sono in questa fase.

### 2.4 Calendario

- Un allenamento pianificato appartiene a un **giorno** (data senza ora) nel calendario di un atleta. Più allenamenti nello stesso giorno sono ammessi; l'ordine nel giorno è per data di creazione (niente ordinamento manuale **[scelta del designer]**).
- **Drag & drop**: spostare = cambiare la data.
- Il calendario restituisce, per un intervallo di date: gli allenamenti pianificati (con l'eventuale attività collegata, in forma riassuntiva) e le **attività non pianificate** (non collegate a nessun pianificato), che il client mostra come card "solo svolto" **[deciso]**.
- Il "giorno" di un'attività è la data locale di `start_time` nel **fuso del profilo dell'atleta** (`user_profiles.timezone`), come già fanno elenchi e statistiche (`start_time AT TIME ZONE $tz`) **[scelta del designer]**. Per un coach si usa il fuso dell'atleta, non il proprio.
- Intervallo massimo per una richiesta: 62 giorni **[scelta del designer]**; anni entro `date_bounds::check_year`.

### 2.5 Collegamento pianificato ↔ attività svolta **[deciso]**

- **Automatico**: un'attività si collega all'allenamento pianificato dello **stesso giorno e dello stesso sport**; se ce ne sono più di uno, al primo (per creazione) non ancora collegato.
- Quando avviene l'abbinamento automatico:
  - all'import di un'attività (dopo l'inserimento riuscito in `import_service`) **[deciso]**;
  - alla creazione di un pianificato e quando viene spostato su un altro giorno: si collega la prima attività non collegata di quel giorno e sport **[scelta del designer]**.
- **Spostando** un pianificato già collegato su un altro giorno, il collegamento si perde (poi vale la regola sopra per il nuovo giorno).
- **Manuale**: si può scollegare, o collegare un'altra attività **dello stesso giorno** (anche di sport diverso **[scelta del designer]**). Se l'attività scelta era collegata a un altro pianificato, viene spostata su questo **[scelta del designer]**.
- Un'attività è collegata al massimo a **un** pianificato, e un pianificato ad al massimo un'attività: va garantito dal database (vincolo di unicità), come per `coach_links_one_open`.
- Eliminando l'attività, il pianificato resta e perde il collegamento.
- Modificare sport o contenuto di un pianificato **non** toglie il collegamento esistente **[scelta del designer]**.

## 3. Contratto API **[scelta del designer]**

Tutti gli endpoint richiedono JWT; errori nel formato JSON esistente (`code`, `error`, `status`). `athlete_id` opzionale come negli altri endpoint (assente = me stesso).

Libreria (solo il proprietario; un modello di altri → `404 WORKOUT_TEMPLATE_NOT_FOUND`):

| Metodo | Percorso | Note |
|---|---|---|
| GET | `/api/workout-templates` | elenco dei miei modelli (riassunto: id, sport, nome, totali) |
| POST | `/api/workout-templates` | crea; 201 |
| GET | `/api/workout-templates/:id` | dettaglio con step |
| PUT | `/api/workout-templates/:id` | sostituzione completa |
| DELETE | `/api/workout-templates/:id` | 204 |

Calendario (atleta o coach con link attivo; un pianificato non accessibile → `404 PLANNED_WORKOUT_NOT_FOUND`, senza distinguere "altrui" da "inesistente"):

| Metodo | Percorso | Note |
|---|---|---|
| GET | `/api/calendar?from=&to=&athlete_id=` | pianificati + attività non pianificate nel periodo (date inclusive) |
| POST | `/api/planned-workouts` | `{athlete_id?, date, template_id}` (copia dal modello, che deve essere del chiamante) **oppure** `{athlete_id?, date, sport, name, description?, steps, planned_duration_s?, planned_distance_m?}`; 201 |
| GET | `/api/planned-workouts/:id` | dettaglio con step e attività collegata |
| PUT | `/api/planned-workouts/:id` | sostituzione completa del contenuto (non la data) |
| PATCH | `/api/planned-workouts/:id` | `{date}`: spostamento (drag & drop) |
| DELETE | `/api/planned-workouts/:id` | 204 |
| PUT | `/api/planned-workouts/:id/activity` | `{activity_id}`: collegamento manuale; l'attività deve essere dello stesso atleta e dello stesso giorno, altrimenti `400 VALIDATION_FAILED` / `404 ACTIVITY_NOT_FOUND` |
| DELETE | `/api/planned-workouts/:id/activity` | scollega; 204 |

Un allenamento pianificato nella risposta contiene almeno: `id`, `athlete_id`, `date`, `sport`, `name`, `description`, `steps`, `planned_duration_s` + `duration_is_manual`, `planned_distance_m` + `distance_is_manual`, `created_by`, `created_at`, `updated_at`, `activity` (null oppure `{id, sport, name, start_time, elapsed_s, moving_s, distance_m}`). Il JSON degli step usa campi con tag espliciti (`kind: "step" | "repeat"`, `duration: {type, value}`, `target: {type, min, max}`), validati per intero: un valore sconosciuto → `400 VALIDATION_FAILED`.

## 4. Dati **[scelta del designer]**

- Nuova migration `0006_training_calendar.sql`: tabelle `workout_templates` (owner) e `planned_workouts` (athlete, created_by, data, `activity_id` nullable con `ON DELETE SET NULL` e indice unico parziale), indice `(athlete_id, date)`.
- Gli step si salvano come **JSONB** nella riga dell'allenamento: si leggono e scrivono sempre interi, e la struttura è definita e validata da tipi Rust (serde) prima di arrivare al DB. Il builder può scegliere tabelle relazionali se trova un motivo concreto.
- `created_by` con `ON DELETE SET NULL` (il coach eliminato non cancella il piano dell'atleta); `athlete_id` e il proprietario del modello con `ON DELETE CASCADE`, come le altre tabelle.
- Concorrenza: due import paralleli possono tentare di collegare lo stesso pianificato; il vincolo unico decide, e un conflitto equivale a "nessun abbinamento" (l'import non fallisce).
- Un pianificato che perde la sua attività per un collegamento manuale altrove resta scollegato (nessun nuovo abbinamento automatico).
- Se l'atleta cambia fuso, i collegamenti esistenti restano; il nuovo fuso vale per i nuovi abbinamenti e per la vista del calendario.
- Le attività non pianificate in `/api/calendar` usano gli stessi campi riassuntivi dell'oggetto `activity` collegato.

## 5. Non-obiettivi

Zone/percentuali e soglie personali, blocchi annidati, Base Fitness / Load Impact / Intensity Trend, grafico degli step, ordinamento manuale nel giorno, condivisione della libreria tra utenti, ripetizioni ricorrenti ("ogni martedì"), notifiche al cambio del piano, export verso orologi (FIT workout), client (design separato).

## 6. Anti-obiettivi

- Un coach senza collegamento `active` legge o modifica il calendario di un atleta; un utente vede la libreria di un altro.
- Un'attività risulta collegata a due allenamenti, o un collegamento punta a un'attività di un altro atleta.
- Step malformati salvati a DB (si scoprono solo in lettura).
- L'abbinamento automatico fallisce e fa fallire l'import dell'attività: l'import deve riuscire comunque (l'errore si registra nei log).
- Giorni calcolati nel fuso sbagliato (attività a cavallo di mezzanotte nel giorno sbagliato rispetto alle statistiche).

## 7. Verifica

Test di integrazione con DB reale (`#[sqlx::test]`, come gli esistenti) per: permessi atleta/coach/estraneo; CRUD libreria e calendario; copia da modello indipendente dal modello; validazione step (limiti, tipi sconosciuti, ripetizioni, annidamento rifiutato); totali calcolati e manuali; abbinamento automatico all'import, alla creazione e allo spostamento; collegamento manuale e spostamento del collegamento; eliminazione dell'attività; attività non pianificate nel calendario; fuso del profilo vicino alla mezzanotte. Cache `.sqlx/` aggiornata; README con i nuovi endpoint.
