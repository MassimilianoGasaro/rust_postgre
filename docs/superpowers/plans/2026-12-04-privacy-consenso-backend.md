# Informativa privacy e consenso — piano backend

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** L'API registra il consenso al servizio e quello facoltativo alla frequenza cardiaca, non salva dati cardiaci (né file originali) senza consenso, e permette di dare o revocare il consenso cardiaco cancellando i dati.

**Architecture:** Due migration (consensi su `users`, `activities.file_path` facoltativo). La registrazione valida e salva i consensi; `GET /api/users/me` li espone; un nuovo `PUT /api/users/me/hr-consent` li cambia. L'import legge il consenso dentro la transazione, dopo il lock dell'utente, e scarta FC e file se manca.

**Tech Stack:** Rust, axum, sqlx (macro con cache offline `.sqlx/`), PostgreSQL 16, test `#[sqlx::test]`.

**Spec:** `docs/superpowers/specs/2026-12-04-privacy-consenso-design.md`

## Global Constraints

- Versione dell'informativa: costante `pub const PRIVACY_POLICY_VERSION: &str = "2026-12-04";` in un nuovo modulo `src/privacy.rs` (registrato in `src/lib.rs`).
- Codici d'errore nuovi (stringhe letterali con `AppError::coded`, come quelli esistenti):
  - `400 PRIVACY_POLICY_OUTDATED`: `privacy_policy_version` diversa da `PRIVACY_POLICY_VERSION`;
  - `400 HR_CONSENT_REQUIRED`: `max_hr`/`resting_hr` non nulli senza consenso cardiaco.
- `service_consent` assente o `false` → `400 VALIDATION_FAILED` (assente: già così via `AppJson`; `false`: con `validation_error`).
- `hr_consent` facoltativo nel JSON, default `false` (`#[serde(default)]`).
- Le migration non si modificano dopo l'applicazione; LF obbligatorio; intestazione `-- migrations/000N_nome.sql` e commenti in italiano come le esistenti.
- Dopo ogni modifica a `query!`/`query_as!`/`query_scalar!`: `cargo sqlx prepare -- --all-targets` su un database migrato e commit di `.sqlx/` (la CI usa `SQLX_OFFLINE=true`).
- Controlli prima di ogni commit: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (serve Postgres locale: `docker compose up -d`, `DATABASE_URL` da `.env`).
- Messaggi di commit Conventional Commits; email autore `163313224+MassimilianoGasaro@users.noreply.github.com` (già configurata nel repo).
- Gli obiettivi FC degli allenamenti (`StepTarget::HeartRate`) non si toccano.
- Documentare ogni campo, endpoint e codice nuovo nel README (tabella `## API` l.137-175, note l.177-190, esempio curl l.195-197).

**Ruling rispetto alla spec:** la spec rende facoltativi `file_path` **e** `file_format`. Qui diventa facoltativo solo `file_path`: il formato (FIT/GPX/TCX) non contiene dati cardiaci, resta nell'`ActivityDto` come oggi e il client non cambia. Costo se sbagliato: una migration in più per rendere nullable anche `file_format`.

## Review Focus

1. **Revoca durante un import in corso:** nessuna attività salvata dopo la revoca deve avere FC o file. L'import legge il consenso dopo `lock_user_for_import` e la revoca aggiorna per prima la riga `users`, così le due transazioni si serializzano → test in Task 4.
2. **Coach dopo la revoca dell'atleta:** `GET /api/activities?athlete_id=` deve restituire `avg_hr`/`max_hr` nulli → test in Task 4.
3. **PATCH del profilo che azzera la FC senza consenso** (`"max_hr": null`): deve riuscire, è il modo per pulire → test in Task 2.
4. **Eliminazione di attività e account senza file salvati:** non deve fallire per l'assenza del file o della cartella → test in Task 3.
5. **Ricaricare lo stesso file senza consenso:** deve risultare duplicato anche senza file su disco (`file_sha256`) → test in Task 3.

---

### Task 1: Consensi alla registrazione e in `GET /api/users/me`

**Files:**
- Create: `migrations/0007_privacy_consent.sql`, `src/privacy.rs`
- Modify: `src/lib.rs` (mod), `src/dto/auth.rs` (`RegisterRequest`), `src/services/auth_service.rs` (`register`), `src/models/user.rs` (`User`), `src/repositories/user_repository.rs` (`create` e tutte le liste di colonne di `User`), `src/dto/user.rs` (`MeResponse`), `src/services/user_service.rs` (`build_me`), `tests/common/mod.rs`, `tests/auth_tests.rs`, `README.md`, `.sqlx/`

**Interfaces:**
- Produces:
  - colonne `users.service_consent_at TIMESTAMPTZ NULL`, `users.privacy_policy_version TEXT NULL`, `users.hr_consent_at TIMESTAMPTZ NULL`;
  - `User` con `service_consent_at: Option<DateTime<Utc>>`, `privacy_policy_version: Option<String>`, `hr_consent_at: Option<DateTime<Utc>>`;
  - `RegisterRequest { email, username, password, role, service_consent: bool, #[serde(default)] hr_consent: bool, privacy_policy_version: String }`;
  - `user_repository::create(conn, email, username, password_hash, role, hr_consent: bool) -> Result<User, AppError>` che scrive `service_consent_at = NOW()`, `privacy_policy_version = PRIVACY_POLICY_VERSION`, `hr_consent_at = CASE WHEN $hr THEN NOW() END`;
  - `MeResponse` con i campi top-level `hr_consent: bool` e `privacy_policy_version: Option<String>`;
  - `TestApp::register(email, username, role)` invia `service_consent: true, hr_consent: true, privacy_policy_version: PRIVACY_POLICY_VERSION`; nuovo `TestApp::register_without_hr_consent(email, username, role) -> (i64, String)` con `hr_consent: false`.

- [ ] **Step 1: Test che falliscono** in `tests/auth_tests.rs` (aggiornare anche `valid_body()` con i tre campi nuovi):
  - `register_without_service_consent_is_rejected`: `service_consent: false` → `400`, `code == "VALIDATION_FAILED"`;
  - `register_missing_service_consent_is_rejected`: campo assente → `400`, `"VALIDATION_FAILED"`;
  - `register_with_outdated_policy_version_is_rejected`: `privacy_policy_version: "2000-01-01"` → `400`, `"PRIVACY_POLICY_OUTDATED"`; nessun utente creato (`SELECT COUNT(*) FROM users` = 0);
  - `register_stores_consents`: con `hr_consent: true` → `GET /api/users/me` ha `hr_consent == true` e `privacy_policy_version == "2026-12-04"`; in DB `service_consent_at IS NOT NULL`;
  - `register_without_hr_consent_field_defaults_to_false`: senza `hr_consent` → `/me` ha `hr_consent == false`.
- [ ] **Step 2:** `cargo test --test auth_tests` → i nuovi test falliscono (compilazione o asserzioni).
- [ ] **Step 3:** Migration, `src/privacy.rs`, modello, repository (tutte le query `query_as!(User, …)` con le tre colonne nuove), DTO, servizio. In `auth_service::register` i controlli di consenso e versione vengono prima dell'hash della password.
- [ ] **Step 4:** Aggiornare `tests/common/mod.rs` come in Interfaces; `cargo sqlx prepare -- --all-targets`; `cargo test` → tutto verde.
- [ ] **Step 5:** README: campi nuovi nella riga `POST /api/auth/register`, campi `hr_consent`/`privacy_policy_version` nella riga `GET /api/users/me`, codice `PRIVACY_POLICY_OUTDATED` nelle note, curl di esempio aggiornato.
- [ ] **Step 6:** fmt + clippy + commit `feat: consenso privacy e cardiaco alla registrazione`.

### Task 2: Profilo — FC solo con consenso

**Files:**
- Modify: `src/services/user_service.rs` (`update_me`), `tests/user_tests.rs`, `README.md`

**Interfaces:**
- Consumes: `User.hr_consent_at`, `TestApp::register_without_hr_consent` (Task 1).

- [ ] **Step 1: Test che falliscono** in `tests/user_tests.rs`:
  - `patch_me_hr_without_consent_is_rejected`: utente senza consenso, `PATCH /api/users/me {"max_hr": 190}` → `400`, `code == "HR_CONSENT_REQUIRED"`; idem con `resting_hr: 50`; il profilo resta invariato;
  - `patch_me_clearing_hr_without_consent_is_allowed`: `{"max_hr": null, "resting_hr": null}` → `200`;
  - `patch_me_other_fields_without_hr_consent_work`: `{"weight_kg": 70}` → `200`.
- [ ] **Step 2:** `cargo test --test user_tests` → falliscono.
- [ ] **Step 3:** In `update_me`, accanto a `check_positive`, se `user.hr_consent_at.is_none()` e `max_hr` o `resting_hr` è `Some(Some(_))` → `AppError::coded(BAD_REQUEST, "HR_CONSENT_REQUIRED", …)`.
- [ ] **Step 4:** `cargo test` → verde.
- [ ] **Step 5:** README: `HR_CONSENT_REQUIRED` nelle note e nella riga `PATCH /api/users/me`. fmt + clippy + commit `feat: frequenza cardiaca nel profilo solo con consenso`.

### Task 3: Import senza consenso — niente FC, niente file

**Files:**
- Create: `migrations/0008_activity_file_optional.sql` (`ALTER TABLE activities ALTER COLUMN file_path DROP NOT NULL`)
- Modify: `src/models/activity.rs` (`file_path: Option<String>`), `src/repositories/activity_repository.rs` (`insert`, `list`, `delete_owned`), `src/repositories/user_repository.rs` (nuova `hr_consent_of`), `src/services/import_service.rs` (`import_file`), `src/services/activity_service.rs` (`delete`), `tests/import_tests.rs`, `tests/stats_tests.rs`, `tests/activity_tests.rs`, `tests/user_tests.rs`, `.sqlx/`

**Interfaces:**
- Consumes: `TestApp::register_without_hr_consent` (Task 1).
- Produces:
  - `activity_repository::insert<'e>(executor, user_id: i64, a: &ParsedActivity, format: FileFormat, file_path: Option<&str>, sha: &str) -> Result<i64, AppError>`;
  - `activity_repository::delete_owned<'e>(executor, id: i64, user_id: i64) -> Result<Option<Option<String>>, AppError>` (esterno `None` = 404, interno `None` = attività senza file);
  - `user_repository::hr_consent_of(conn: &mut PgConnection, user_id: i64) -> Result<bool, AppError>` (`SELECT hr_consent_at IS NOT NULL`).

- [ ] **Step 1: Test che falliscono:**
  - `tests/import_tests.rs` `import_without_hr_consent_drops_hr_and_file`: utente senza consenso importa il FIT di `upload_fit_imports_activity` → attività con `avg_hr` e `max_hr` nulli; in DB `file_path IS NULL`; la cartella `upload_dir/{user_id}` non esiste o è vuota;
  - `tests/import_tests.rs` `reimport_without_hr_consent_is_duplicate`: stesso file due volte → il secondo è duplicato, una sola attività;
  - `tests/activity_tests.rs` `delete_activity_without_file_succeeds`: attività importata senza consenso → `DELETE` → `204`, poi `404` alla seconda;
  - `tests/user_tests.rs` `delete_me_without_stored_files_succeeds`: utente senza consenso con un'attività importata → `DELETE /api/users/me` → `204`.
- [ ] **Step 2:** `cargo test --test import_tests --test activity_tests --test user_tests` → falliscono.
- [ ] **Step 3:** Migration e modello; `insert` con `file_path: Option<&str>`; `list` e `delete_owned` con il tipo nullable; in `import_file`, dopo `lock_user_for_import`, `hr_consent_of(&mut tx, ctx.user_id)`: se `false` azzera `avg_hr`/`max_hr` di una copia mutabile di `ParsedActivity`, salta `storage::save` e passa `None`; la pulizia su errore (`remove_file_if_unreferenced`) avviene solo se il file è stato salvato. `activity_service::delete` chiama `remove_file_if_unreferenced` solo con `Some(path)`. Aggiornare le chiamate dirette a `insert` in `tests/import_tests.rs` (l.511, 516) e `tests/stats_tests.rs` (l.41).
- [ ] **Step 4:** `cargo sqlx prepare -- --all-targets`; `cargo test` → verde (anche `failed_insert_removes_saved_file`).
- [ ] **Step 5:** README: nota su `POST /api/imports` ("senza consenso cardiaco FC non salvata e file originale non conservato"). fmt + clippy + commit `feat: import senza frequenza cardiaca né file originale senza consenso`.

### Task 4: `PUT /api/users/me/hr-consent`

**Files:**
- Modify: `src/lib.rs` (route `/me/hr-consent` nel router `user_routes`, commenti delle route), `src/dto/user.rs` (`HrConsentRequest { consent: bool }`), `src/controllers/user_controller.rs`, `src/services/user_service.rs`, `src/repositories/user_repository.rs`, `tests/user_tests.rs`, `README.md`, `.sqlx/`

**Interfaces:**
- Consumes: `User.hr_consent_at`, `activities.file_path` nullable, `storage::remove` (esistente).
- Produces: `user_service::set_hr_consent(pool: &PgPool, upload_dir: &Path, user_id: i64, consent: bool) -> Result<MeResponse, AppError>`; risposta `200` con `MeResponse`.

Comportamento:
- `consent: true`: `hr_consent_at = COALESCE(hr_consent_at, NOW())`. Nient'altro.
- `consent: false`, in una transazione, in quest'ordine: `UPDATE users SET hr_consent_at = NULL` (prende il lock della riga, come `lock_user_for_import`); `UPDATE user_profiles SET max_hr = NULL, resting_hr = NULL`; `UPDATE activities SET avg_hr = NULL, max_hr = NULL, file_path = NULL WHERE user_id = $1` restituendo i vecchi `file_path` non nulli. Dopo il commit, `storage::remove(upload_dir, path)` per ognuno; gli errori di rimozione si registrano nei log senza far fallire la richiesta (come `remove_file_if_unreferenced`). Ripetere la revoca non dà errore.

- [ ] **Step 1: Test che falliscono** in `tests/user_tests.rs`:
  - `revoke_hr_consent_deletes_hr_data_and_files`: utente con consenso, profilo `max_hr: 190`, `resting_hr: 50`, FIT importato → `PUT {"consent": false}` → `200`, `hr_consent == false`; `/me` profilo con FC nulle; attività con `avg_hr`/`max_hr` nulli; `file_path IS NULL` in DB; file assente su disco;
  - `revoke_hr_consent_twice_is_ok`: seconda revoca → `200`;
  - `grant_hr_consent_enables_hr_on_next_import`: utente senza consenso → `PUT {"consent": true}` → `hr_consent == true`; un nuovo import salva `avg_hr` e il file;
  - `coach_sees_no_hr_after_athlete_revokes`: coach collegato, l'atleta revoca → `GET /api/activities?athlete_id=` con `avg_hr`/`max_hr` nulli;
  - `hr_consent_requires_auth`: senza token → `401`.
- [ ] **Step 2:** `cargo test --test user_tests` → falliscono.
- [ ] **Step 3:** DTO, route, controller, servizio, repository (`set_hr_consent_granted(conn, user_id)`, `revoke_hr_consent(conn, user_id) -> Result<Vec<String>, AppError>` che esegue i tre UPDATE e restituisce i percorsi).
- [ ] **Step 4:** `cargo sqlx prepare -- --all-targets`; `cargo test` → verde.
- [ ] **Step 5:** README: riga `PUT /api/users/me/hr-consent` dopo `DELETE /api/users/me`, con l'effetto della revoca. fmt + clippy + commit `feat: endpoint per dare o revocare il consenso cardiaco`.
