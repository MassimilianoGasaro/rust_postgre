# Calendario allenamenti (backend) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** API per libreria di allenamenti, calendario degli allenamenti pianificati (con drag & drop = cambio data) e collegamento automatico/manuale con le attività svolte.

**Architecture:** Stessa stratificazione esistente (controller → service → repository, `AppError` JSON, `AppJson`/`AppPath`/`AppQuery`). Il contenuto di un allenamento (sport, nome, step) è un tipo Rust condiviso da modelli e pianificati, validato nel service e salvato come JSONB. L'accesso al calendario di un atleta passa sempre da `access_service::resolve_target`.

**Tech Stack:** Rust 2024, axum 0.7, sqlx 0.8 (Postgres, macro verificate a compile time + cache `.sqlx/`), serde, chrono.

**Spec:** `docs/superpowers/specs/2026-12-03-calendario-allenamenti-design.md`

## Global Constraints

- Branch `feature/training-calendar`; commit con `git -c user.email=163313224+MassimilianoGasaro@users.noreply.github.com commit ...`; mai committare `.env`, `docs/files/`; niente push senza richiesta dell'utente.
- Commenti e messaggi d'errore in italiano, come il codice esistente; header `///` in testa a ogni nuovo file come negli altri moduli.
- Errori: input malformato → `400 VALIDATION_FAILED`; accesso negato all'atleta → `403 ATHLETE_ACCESS_DENIED` (da `resolve_target`); risorsa altrui o inesistente → `404` con codice specifico (`WORKOUT_TEMPLATE_NOT_FOUND`, `PLANNED_WORKOUT_NOT_FOUND`, `ACTIVITY_NOT_FOUND`).
- Limiti: nome 1–100 caratteri (dopo trim), descrizione ≤ 300 caratteri, ≤ 50 elementi al primo livello, blocco ripetuto 2–99 volte con 1–20 step, niente blocchi annidati, valori di durata/obiettivo > 0, `min ≤ max`; intervallo calendario ≤ 62 giorni; anni via `date_bounds::check_year`.
- Sport: solo i valori di `Sport::from_str_opt` (`src/parsing/mod.rs`).
- "Giorno" di un'attività = `(start_time AT TIME ZONE <fuso del profilo dell'atleta>)::date`, fuso letto con `user_repository::timezone_of(pool, athlete_id)`.
- Ogni task che aggiunge/cambia query `sqlx::query!` rigenera la cache: `cargo sqlx prepare -- --all-targets` e committa `.sqlx/`.
- Se `target/` è bloccato da un `cargo run` dell'utente, usare `CARGO_TARGET_DIR=target/claude`.
- Test di integrazione: `#[sqlx::test]` + `tests/common` (`test_app`, `register`, `request`, `upload`, `wait_import`), come i file esistenti.

## Review Focus

1. Attività a cavallo della mezzanotte: un'attività alle `2026-01-10T23:30:00Z` di un atleta `Europe/Rome` appartiene all'**11 gennaio** (si abbina al pianificato dell'11, non del 10) — test in Task 4.
2. Coach con link revocato: perde l'accesso (403 su calendario/creazione, 404 sul singolo pianificato), ma gli allenamenti che aveva creato restano visibili all'atleta — test in Task 3.
3. Modello eliminato o modificato dopo averlo pianificato: il pianificato non cambia — test in Task 3.
4. Attività eliminata: il pianificato resta con `activity: null` — test in Task 4.
5. Spostamento sulla stessa data (drop nello stesso giorno): il collegamento resta — test in Task 4.

---

### Task 1: Modello del contenuto di un allenamento e validazione

**Files:**
- Modify: `Cargo.toml` (aggiungere la feature `"json"` a `sqlx`)
- Create: `src/models/workout.rs` (+ `pub mod workout;` in `src/models/mod.rs`)
- Test: unit test nello stesso file

**Interfaces:**
- Produces (tutti `Serialize, Deserialize, Clone, Debug, PartialEq`):
  - `enum StepType { Warmup, Active, Recovery, Cooldown }` — `rename_all = "snake_case"`
  - `enum StepDuration { Time(i32), Distance(f64), LapButton }` — `#[serde(tag = "type", content = "value", rename_all = "snake_case")]` → `{"type":"time","value":300}`, `{"type":"lap_button"}`
  - `enum StepTarget { None, Pace { min: i32, max: i32 }, HeartRate {..}, Power {..}, Cadence {..} }` — `#[serde(tag = "type", rename_all = "snake_case")]` → `{"type":"pace","min":270,"max":285}`, `{"type":"none"}`
  - `struct Step { #[serde(rename = "type")] step_type: StepType, duration: StepDuration, target: StepTarget }`
  - `enum WorkoutElement { Step(Step), Repeat { times: i32, steps: Vec<WorkoutElement> } }` — `#[serde(tag = "kind", rename_all = "snake_case")]`; gli elementi interni sono `WorkoutElement` perché il client manda `kind` anche dentro il blocco; l'annidamento si rifiuta in validazione.
  - `struct WorkoutInput { sport: String, name: String, description: Option<String>, #[serde(default)] steps: Vec<WorkoutElement>, planned_duration_s: Option<i32>, planned_distance_m: Option<f64> }`
  - `struct ValidWorkout { sport: String, name: String /* trim */, description: Option<String> /* trim, vuota → None */, steps: Vec<WorkoutElement>, planned_duration_s: Option<i32>, duration_is_manual: bool, planned_distance_m: Option<f64>, distance_is_manual: bool }`
  - `pub fn validate(input: WorkoutInput) -> Result<ValidWorkout, AppError>` — applica i limiti dei Global Constraints (`400 VALIDATION_FAILED`, messaggio in italiano che nomina il campo) e risolve i totali.
  - `pub fn computed_totals(steps: &[WorkoutElement]) -> (Option<i32>, Option<f64>)` — durata = somma degli step `Time` × ripetizioni **solo se** `steps` non è vuoto e ogni step foglia è `Time`; distanza analoga con `Distance`; altrimenti `None`.
- Totali in `validate`: valore manuale presente (deve essere > 0) → usato con `*_is_manual = true`; altrimenti `computed_totals` con `*_is_manual = false`. `steps` vuoto è ammesso.

- [ ] **Step 1: Write the failing tests** (in `src/models/workout.rs`, `#[cfg(test)]`)
  - `parses_spec_json`: deserializza `[{"kind":"step","type":"warmup","duration":{"type":"time","value":300},"target":{"type":"none"}},{"kind":"repeat","times":15,"steps":[{"kind":"step","type":"active","duration":{"type":"distance","value":400.0},"target":{"type":"pace","min":200,"max":210}},{"kind":"step","type":"recovery","duration":{"type":"distance","value":400.0},"target":{"type":"none"}}]}]` e la riserializza uguale (`assert_eq!` su `serde_json::Value`).
  - `computed_duration_multiplies_repeats`: warmup 300 s + repeat 3×(60 s + 30 s) + cooldown 300 s → `(Some(870), None)`.
  - `computed_distance_only_when_all_distance`: 15×(400 m + 400 m) → `(None, Some(12000.0))`; mix tempo/distanza → `(None, None)`; una `LapButton` → `(None, None)`; vuoto → `(None, None)`.
  - `manual_totals_win`: input con step tutti a tempo e `planned_duration_s: Some(3600)` → `planned_duration_s == Some(3600) && duration_is_manual`.
  - `rejects_invalid`: ciascuno di questi dà `Err` con codice `VALIDATION_FAILED`: sport `"rowing"`; nome `"   "`; nome di 101 caratteri; descrizione di 301 caratteri; 51 step; repeat `times: 1` e `times: 100`; repeat con 0 e con 21 step; repeat dentro repeat; durata `Time(0)`; `Distance(-1.0)`; `Distance(f64::NAN)`; target pace `min: 300, max: 200`; target `min: 0`; `planned_duration_s: Some(0)`.
  - `accepts_limits`: nome di 100 caratteri multibyte (`"à".repeat(100)`), descrizione di 300, 50 step, repeat 99×20 → `Ok`.
- [ ] **Step 2: Run** `cargo test --lib models::workout` → FAIL (tipi inesistenti).
- [ ] **Step 3: Implement** i tipi e le funzioni sopra in `src/models/workout.rs`; conteggio caratteri con `.chars().count()`.
- [ ] **Step 4: Run** `cargo test --lib models::workout` → PASS; `cargo clippy --all-targets -- -D warnings` pulito.
- [ ] **Step 5: Commit** `feat: modello e validazione del contenuto degli allenamenti`

### Task 2: Migration e libreria (modelli di allenamento)

**Files:**
- Create: `migrations/0006_training_calendar.sql`
- Create: `src/repositories/workout_template_repository.rs`, `src/services/workout_template_service.rs`, `src/controllers/workout_template_controller.rs`, `src/dto/workout.rs` (registrarli nei rispettivi `mod.rs`)
- Modify: `src/lib.rs` (route + commento della struttura route)
- Test: `tests/workout_template_tests.rs`

**Interfaces:**
- Consumes: `WorkoutInput`, `ValidWorkout`, `WorkoutElement`, `validate` (Task 1).
- Produces:
  - Migration (schema completo della feature, anche le parti usate dai Task 3–5):
    ```sql
    CREATE TABLE workout_templates (
        id                 BIGSERIAL        PRIMARY KEY,
        owner_id           BIGINT           NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        sport              TEXT             NOT NULL,
        name               TEXT             NOT NULL,
        description        TEXT,
        steps              JSONB            NOT NULL DEFAULT '[]',
        planned_duration_s INTEGER,
        duration_is_manual BOOLEAN          NOT NULL DEFAULT FALSE,
        planned_distance_m DOUBLE PRECISION,
        distance_is_manual BOOLEAN          NOT NULL DEFAULT FALSE,
        created_at         TIMESTAMPTZ      NOT NULL DEFAULT NOW(),
        updated_at         TIMESTAMPTZ      NOT NULL DEFAULT NOW()
    );
    CREATE INDEX workout_templates_owner_idx ON workout_templates(owner_id);

    CREATE TABLE planned_workouts (
        id                 BIGSERIAL        PRIMARY KEY,
        athlete_id         BIGINT           NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        created_by         BIGINT           REFERENCES users(id) ON DELETE SET NULL,
        date               DATE             NOT NULL,
        -- stesse colonne di contenuto di workout_templates (sport … distance_is_manual)
        activity_id        BIGINT           REFERENCES activities(id) ON DELETE SET NULL,
        created_at         TIMESTAMPTZ      NOT NULL DEFAULT NOW(),
        updated_at         TIMESTAMPTZ      NOT NULL DEFAULT NOW()
    );
    CREATE INDEX planned_workouts_athlete_date_idx ON planned_workouts(athlete_id, date);
    -- Un'attività è collegata al massimo a un allenamento pianificato
    CREATE UNIQUE INDEX planned_workouts_activity_unique ON planned_workouts(activity_id) WHERE activity_id IS NOT NULL;
    ```
  - Gli step si leggono/scrivono con `sqlx::types::Json<Vec<WorkoutElement>>` (`steps AS "steps: Json<Vec<WorkoutElement>>"` nelle `query_as!`).
  - DTO in `src/dto/workout.rs`: `WorkoutTemplateDto { id, sport, name, description, steps, planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual, created_at, updated_at }`; `WorkoutTemplateSummaryDto` = stessi campi senza `steps` e `description`.
  - Service: `list(pool, auth) -> Vec<WorkoutTemplateSummaryDto>` (ordinati per nome, poi id), `create(pool, auth, WorkoutInput) -> WorkoutTemplateDto`, `get(pool, auth, id)`, `replace(pool, auth, id, WorkoutInput)` (aggiorna `updated_at`), `delete(pool, auth, id)`; e `pub async fn find_owned(pool: &PgPool, owner_id: i64, id: i64) -> Result<ValidWorkout, AppError>` (404 `WORKOUT_TEMPLATE_NOT_FOUND` se non è del proprietario) usata dal Task 3.
  - Route: `GET|POST /api/workout-templates`, `GET|PUT|DELETE /api/workout-templates/:id`, sotto `auth_middleware`. POST → 201, DELETE → 204.

- [ ] **Step 1: Write the failing tests** in `tests/workout_template_tests.rs`:
  - `create_get_list_template`: POST con gli step di `parses_spec_json` (sport `running`, nome `"15x400"`) → 201, `planned_distance_m == null` (warmup a tempo), `steps` uguale all'input; GET `/:id` uguale; GET elenco → 1 elemento senza campo `steps`.
  - `computed_and_manual_totals`: step solo a tempo (300 + 3600 + 300) → `planned_duration_s == 4200`, `duration_is_manual == false`; PUT con `planned_duration_s: 3000` → `3000`, `true`.
  - `replace_and_delete`: PUT cambia nome e step; DELETE → 204; GET → 404 `WORKOUT_TEMPLATE_NOT_FOUND`.
  - `templates_are_private`: utente B (anche coach collegato all'atleta A) su GET/PUT/DELETE del modello di A → 404 `WORKOUT_TEMPLATE_NOT_FOUND`; elenco di B vuoto.
  - `invalid_template_is_400`: sport sconosciuto, `kind: "loop"`, `duration.type: "calories"`, repeat annidato → 400 `VALIDATION_FAILED`.
  - `requires_auth`: GET senza token → 401.
- [ ] **Step 2: Run** `cargo test --test workout_template_tests` → FAIL.
- [ ] **Step 3: Implement** migration, repository, service, controller, DTO, route.
- [ ] **Step 4: Run** `cargo test --test workout_template_tests` → PASS; poi `cargo sqlx prepare -- --all-targets`.
- [ ] **Step 5: Commit** (codice + `.sqlx/`) `feat: libreria degli allenamenti (workout-templates)`

### Task 3: Allenamenti pianificati (CRUD, spostamento, permessi)

**Files:**
- Create: `src/repositories/planned_workout_repository.rs`, `src/services/planned_workout_service.rs`, `src/controllers/planned_workout_controller.rs`
- Modify: `src/dto/workout.rs`, `src/lib.rs`
- Test: `tests/planned_workout_tests.rs`

**Interfaces:**
- Consumes: `validate`, `ValidWorkout` (Task 1); `workout_template_service::find_owned` (Task 2); `access_service::resolve_target`.
- Produces:
  - `ActivitySummaryDto { id, sport, name, start_time, local_date: NaiveDate, elapsed_s, moving_s, distance_m }` (`local_date` = giorno nel fuso dell'atleta; usato anche dal Task 5).
  - `PlannedWorkoutDto { id, athlete_id, date, sport, name, description, steps, planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual, created_by: Option<i64>, created_at, updated_at, activity: Option<ActivitySummaryDto> }`.
  - `CreatePlannedWorkoutRequest { athlete_id: Option<i64>, date: NaiveDate, template_id: Option<i64>, sport: Option<String>, name: Option<String>, description: Option<String>, steps: Option<Vec<WorkoutElement>>, planned_duration_s: Option<i32>, planned_distance_m: Option<f64> }`: con `template_id` nessun campo di contenuto ammesso (altrimenti 400); senza `template_id` `sport` e `name` obbligatori (400 se mancano) e si costruisce un `WorkoutInput`.
  - `MovePlannedWorkoutRequest { date: NaiveDate }`.
  - Service:
    - `create(pool, auth, req) -> PlannedWorkoutDto` — ordine: validazione input (anno della data compreso) → `resolve_target(auth, req.athlete_id)` → contenuto da modello (`find_owned(auth.id, …)`) o da input → insert con `created_by = auth.id`.
    - `async fn load_accessible(pool, auth, id) -> Result<PlannedWorkoutRow, AppError>`: riga inesistente **o** `resolve_target` fallito → `404 PLANNED_WORKOUT_NOT_FOUND`.
    - `get`, `replace(pool, auth, id, WorkoutInput)` (contenuto, non data né collegamento), `move_to(pool, auth, id, date)`, `delete`.
  - Route: `POST /api/planned-workouts` (201), `GET|PUT|PATCH|DELETE /api/planned-workouts/:id` (DELETE 204).
  - In questo task `activity` è sempre `null` e `move_to` imposta `activity_id = NULL` solo se la data cambia; l'abbinamento arriva nel Task 4.

- [ ] **Step 1: Write the failing tests** in `tests/planned_workout_tests.rs` (helper `linked_coach` come in `tests/activity_tests.rs`):
  - `athlete_creates_from_scratch`: POST `{date:"2026-12-07", sport:"running", name:"Lungo", steps:[…]}` senza `athlete_id` → 201, `athlete_id` = atleta, `created_by` = atleta, `activity == null`.
  - `coach_creates_for_athlete_from_template`: il coach crea un modello, POST `{athlete_id, date, template_id}` → 201 con il contenuto del modello e `created_by` = coach; l'atleta lo legge con GET.
  - `template_copy_is_independent` (Review Focus 3): dopo la pianificazione il coach modifica (PUT) e poi elimina il modello → il pianificato è invariato; PUT sul pianificato non cambia il modello.
  - `template_of_someone_else_is_404`: l'atleta usa il `template_id` del coach → 404 `WORKOUT_TEMPLATE_NOT_FOUND`.
  - `template_and_content_together_is_400`, `missing_name_without_template_is_400`, `date_year_out_of_range_is_400` (`"1800-01-01"`).
  - `move_changes_date`: PATCH `{date:"2026-12-09"}` → 200 con la nuova data.
  - `stranger_gets_404_or_403`: un altro atleta → GET/PUT/PATCH/DELETE 404 `PLANNED_WORKOUT_NOT_FOUND`; POST con `athlete_id` altrui → 403 `ATHLETE_ACCESS_DENIED`.
  - `revoked_coach_loses_access_but_workouts_stay` (Review Focus 2): il coach crea, poi il link viene revocato (`POST /api/coach-links/:id/revoke`) → GET del coach 404; GET dell'atleta 200 con `created_by` = coach.
  - `delete_planned_workout`: DELETE → 204, poi GET 404.
- [ ] **Step 2: Run** `cargo test --test planned_workout_tests` → FAIL.
- [ ] **Step 3: Implement** repository, service, controller, DTO, route.
- [ ] **Step 4: Run** `cargo test --test planned_workout_tests` → PASS; `cargo sqlx prepare -- --all-targets`.
- [ ] **Step 5: Commit** `feat: allenamenti pianificati nel calendario`

### Task 4: Collegamento con le attività svolte (automatico e manuale)

**Files:**
- Modify: `src/repositories/planned_workout_repository.rs`, `src/services/planned_workout_service.rs`, `src/controllers/planned_workout_controller.rs`, `src/lib.rs`, `src/services/import_service.rs` (dopo l'inserimento riuscito in `import_file`)
- Test: `tests/workout_matching_tests.rs`

**Interfaces:**
- Consumes: Task 3 (`load_accessible`, `PlannedWorkoutDto`, `ActivitySummaryDto`).
- Produces:
  - `pub async fn auto_link_activity(pool: &PgPool, athlete_id: i64, activity_id: i64) -> Result<(), AppError>`: collega l'attività al primo pianificato (`ORDER BY created_at, id`) dello stesso atleta, stesso sport e stesso giorno locale con `activity_id IS NULL`; nessuna modifica se l'attività è già collegata. Una violazione dell'indice unico (concorrenza) = nessun abbinamento, `Ok(())`.
  - `async fn auto_link_planned(pool, planned_id) -> Result<(), AppError>`: se il pianificato non è collegato, gli collega la prima attività (`ORDER BY start_time, id`) dello stesso atleta, sport e giorno locale non collegata ad altri; chiamata da `create` e da `move_to` (solo se la data cambia). Violazione dell'indice unico = nessun abbinamento.
  - Import: in `import_file`, dopo il commit riuscito, `auto_link_activity(&ctx.pool, ctx.user_id, id)`; un errore si registra con `tracing::warn!` e **non** cambia l'esito dell'import.
  - `pub async fn link_activity(pool, auth, id, activity_id) -> PlannedWorkoutDto`: attività inesistente o di un altro atleta → `404 ACTIVITY_NOT_FOUND`; giorno locale diverso dalla data del pianificato → `400 VALIDATION_FAILED`; sport diverso ammesso; in una transazione scollega l'attività da un altro pianificato e la collega a questo.
  - `pub async fn unlink_activity(pool, auth, id)` → 204.
  - `LinkActivityRequest { activity_id: i64 }`; route `PUT|DELETE /api/planned-workouts/:id/activity` (PUT → 200 con `PlannedWorkoutDto`).
  - `get`/`create`/`move_to`/`replace` restituiscono ora `activity` valorizzata (join con `activities`, `local_date` nel fuso dell'atleta).

- [ ] **Step 1: Write the failing tests** in `tests/workout_matching_tests.rs` (helper `insert` di attività come in `tests/activity_tests.rs`; per l'import `tests/fixtures/run.gpx`, corsa del `2026-01-10` alle 07:00Z):
  - `import_links_same_day_same_sport`: pianificato `running` il `2026-01-10` → upload di `run.gpx` + `wait_import` → GET del pianificato: `activity.id` = attività importata, `activity.local_date == "2026-01-10"`.
  - `import_ignores_other_sport_and_day`: pianificati `cycling` il 10 e `running` l'11 → dopo l'import entrambi `activity == null`.
  - `first_unlinked_planned_wins`: due pianificati `running` il 10 → dopo l'import solo il primo creato è collegato, il secondo `activity == null`.
  - `create_links_existing_activity`: attività `running` del 10 già presente (insert diretto) → POST di un pianificato `running` il 10 → risposta con `activity` valorizzata; un secondo pianificato `running` il 10 → `activity == null` (attività già presa).
  - `midnight_uses_athlete_timezone` (Review Focus 1): atleta con fuso `Europe/Rome` (default), attività `running` a `2026-01-10T23:30:00Z` → POST pianificato il `2026-01-10` → `activity == null`; POST pianificato il `2026-01-11` → collegato.
  - `move_drops_link_and_relinks`: pianificato collegato il 10, PATCH al 12 (dove c'è un'altra corsa non collegata) → collegato alla corsa del 12; PATCH al 13 (vuoto) → `activity == null`.
  - `move_to_same_date_keeps_link` (Review Focus 5).
  - `manual_link_moves_activity`: attività del 10 collegata al pianificato A; PUT `/B/activity` (B il 10, sport `cycling`) → 200, B collegato, A `activity == null`.
  - `manual_link_rejects_other_day_and_foreign_activity`: attività dell'11 → 400 `VALIDATION_FAILED`; attività di un altro atleta → 404 `ACTIVITY_NOT_FOUND`.
  - `unlink`: DELETE `/:id/activity` → 204, GET → `activity == null`.
  - `coach_can_link_for_athlete`: il coach collegato esegue PUT `/activity` sul pianificato dell'atleta → 200.
  - `deleting_activity_keeps_planned` (Review Focus 4): DELETE `/api/activities/:id` → il pianificato esiste con `activity == null`.
- [ ] **Step 2: Run** `cargo test --test workout_matching_tests` → FAIL.
- [ ] **Step 3: Implement** le funzioni sopra e l'aggancio in `import_service`.
- [ ] **Step 4: Run** `cargo test --test workout_matching_tests --test planned_workout_tests --test import_tests` → PASS; `cargo sqlx prepare -- --all-targets`.
- [ ] **Step 5: Commit** `feat: collegamento tra allenamenti pianificati e attività svolte`

### Task 5: Endpoint calendario e documentazione

**Files:**
- Create: `src/services/calendar_service.rs`, `src/controllers/calendar_controller.rs`
- Modify: `src/repositories/planned_workout_repository.rs` (elenco per periodo e attività non collegate), `src/dto/workout.rs`, `src/lib.rs`, `README.md` (tabella endpoint)
- Test: `tests/calendar_tests.rs`

**Interfaces:**
- Consumes: `PlannedWorkoutDto`, `ActivitySummaryDto` (Task 3/4).
- Produces:
  - `CalendarQuery { from: NaiveDate, to: NaiveDate, athlete_id: Option<i64> }` (entrambe le date obbligatorie, inclusive).
  - `CalendarDto { athlete_id: i64, timezone: String, from, to, planned_workouts: Vec<PlannedWorkoutDto> /* per date, created_at, id */, unplanned_activities: Vec<ActivitySummaryDto> /* per start_time */ }` — le attività non collegate a nessun pianificato con giorno locale nel periodo.
  - `calendar_service::get(pool, auth, query) -> CalendarDto`: validazione (`check_year`, `from <= to`, `(to - from).num_days() <= 61`, cioè massimo 62 giorni) **prima** di `resolve_target`.
  - Route `GET /api/calendar`.

- [ ] **Step 1: Write the failing tests** in `tests/calendar_tests.rs`:
  - `calendar_lists_planned_and_unplanned`: settimana 2026-01-05..2026-01-11 con un pianificato collegato a una corsa, un pianificato senza attività e una pedalata non pianificata → `planned_workouts.len() == 2` (quello collegato con `activity` valorizzata), `unplanned_activities` contiene solo la pedalata; un pianificato del 2026-01-12 non compare.
  - `calendar_uses_athlete_timezone`: un'attività a `2026-01-11T23:30:00Z` (= 12 gennaio a Roma) non compare nel periodo che finisce l'11.
  - `coach_reads_athlete_calendar`: coach collegato con `athlete_id` → 200; estraneo → 403 `ATHLETE_ACCESS_DENIED`.
  - `calendar_validation`: manca `to` → 400; `from > to` → 400; 63 giorni (`2026-01-01..2026-03-04`) → 400; 62 giorni (`2026-01-01..2026-03-03`) → 200; anno 1800 → 400.
- [ ] **Step 2: Run** `cargo test --test calendar_tests` → FAIL.
- [ ] **Step 3: Implement** service, controller, query, route; aggiungere al README le righe degli endpoint `workout-templates`, `planned-workouts` (incluso `/activity`) e `calendar`, e al commento della struttura route in `src/lib.rs`.
- [ ] **Step 4: Run** l'intera suite: `cargo test` → PASS; `cargo clippy --all-targets -- -D warnings`; `cargo fmt --check`; `cargo sqlx prepare -- --all-targets` e verifica con `SQLX_OFFLINE=true cargo build --all-targets`.
- [ ] **Step 5: Commit** `feat: endpoint calendario allenamenti`
