/// services/planned_workout_service.rs — Logica di business degli allenamenti pianificati
///
/// Un allenamento pianificato appartiene al calendario di un atleta; lo gestiscono
/// l'atleta e i coach con link `active` (`access_service::resolve_target`). Per chi non
/// ha accesso un allenamento "non esiste" (404), anche dopo la revoca del link. Il
/// contenuto copiato da un modello è indipendente dal modello. Non conosce HTTP.
///
/// Collegamento con le attività svolte (al massimo un'attività per pianificato e un
/// pianificato per attività, garantito dall'indice unico):
/// - automatico all'import di un'attività (`auto_link_activity`) e alla creazione o allo
///   spostamento su un altro giorno di un pianificato (`auto_link_planned`): stesso sport
///   e stesso giorno nel fuso dell'atleta. Un conflitto sull'indice unico (abbinamenti
///   concorrenti) equivale a "nessun abbinamento";
/// - manuale (`link_activity`/`unlink_activity`): attività dello stesso giorno, anche di
///   sport diverso; se era collegata a un altro pianificato viene spostata su questo.
use axum::http::StatusCode;
use chrono::NaiveDate;
use sqlx::PgPool;

use crate::dto::workout::{CreatePlannedWorkoutRequest, PlannedWorkoutDto};
use crate::errors::AppError;
use crate::middleware::AuthUser;
use crate::models::workout::{PlannedWorkoutRow, ValidWorkout, WorkoutInput, validate};
use crate::repositories::{planned_workout_repository, user_repository};
use crate::services::auth_service::validation_error;
use crate::services::{access_service, date_bounds, workout_template_service};

/// Tentativi del collegamento manuale: un abbinamento concorrente della stessa attività
/// fa fallire il primo con `ACTIVITY_LINK_TAKEN`; il secondo lo vede e lo sposta.
const LINK_ATTEMPTS: u32 = 2;

fn not_found(id: i64) -> AppError {
    AppError::coded(
        StatusCode::NOT_FOUND,
        "PLANNED_WORKOUT_NOT_FOUND",
        format!("Allenamento pianificato {id} non trovato"),
    )
}

fn activity_not_found(id: i64) -> AppError {
    AppError::coded(
        StatusCode::NOT_FOUND,
        "ACTIVITY_NOT_FOUND",
        format!("Attività {id} non trovata"),
    )
}

/// `true` se l'errore è il conflitto sull'indice unico del collegamento.
fn is_link_taken(e: &AppError) -> bool {
    matches!(e, AppError::Coded { code, .. } if *code == planned_workout_repository::ACTIVITY_LINK_TAKEN)
}

/// Contenuto dell'allenamento da pianificare: da un modello (da copiare) oppure già validato.
enum Content {
    Template(i64),
    Input(ValidWorkout),
}

/// Pianifica un allenamento (da modello oppure da zero) sul calendario dell'atleta.
///
/// Ordine: validazione dell'input → accesso all'atleta → contenuto (modello dell'utente
/// che pianifica, oppure input) → inserimento con `created_by = auth.id` → abbinamento
/// automatico con un'attività già svolta.
pub async fn create(
    pool: &PgPool,
    auth: &AuthUser,
    req: CreatePlannedWorkoutRequest,
) -> Result<PlannedWorkoutDto, AppError> {
    date_bounds::check_year("date", Some(req.date))?;
    let content = parse_content(&req)?;

    let athlete = access_service::resolve_target(pool, auth, req.athlete_id).await?;

    let workout = match content {
        Content::Template(template_id) => {
            workout_template_service::find_owned(pool, auth.id, template_id).await?
        }
        Content::Input(workout) => workout,
    };

    let mut row =
        planned_workout_repository::insert(pool, athlete, auth.id, req.date, &workout).await?;
    link_after_write(pool, &mut row).await;
    to_dto(pool, row).await
}

/// Da `template_id` nessun campo di contenuto è ammesso; senza, `sport` e `name` sono
/// obbligatori e il contenuto viene validato.
fn parse_content(req: &CreatePlannedWorkoutRequest) -> Result<Content, AppError> {
    if let Some(template_id) = req.template_id {
        if req.sport.is_some()
            || req.name.is_some()
            || req.description.is_some()
            || req.steps.is_some()
            || req.planned_duration_s.is_some()
            || req.planned_distance_m.is_some()
        {
            return Err(validation_error(
                "con template_id non sono ammessi sport, name, description, steps, \
                 planned_duration_s e planned_distance_m",
            ));
        }
        return Ok(Content::Template(template_id));
    }

    let sport = req
        .sport
        .clone()
        .ok_or_else(|| validation_error("sport obbligatorio senza template_id"))?;
    let name = req
        .name
        .clone()
        .ok_or_else(|| validation_error("name obbligatorio senza template_id"))?;
    let workout = validate(WorkoutInput {
        sport,
        name,
        description: req.description.clone(),
        steps: req.steps.clone().unwrap_or_default(),
        planned_duration_s: req.planned_duration_s,
        planned_distance_m: req.planned_distance_m,
    })?;
    Ok(Content::Input(workout))
}

/// Carica l'allenamento se esiste e l'utente può accedere al calendario del suo atleta;
/// altrimenti `404 PLANNED_WORKOUT_NOT_FOUND` (nessuna differenza osservabile).
/// Gli altri errori (es. del database) si propagano invariati.
async fn load_accessible(
    pool: &PgPool,
    auth: &AuthUser,
    id: i64,
) -> Result<PlannedWorkoutRow, AppError> {
    let row = planned_workout_repository::find_by_id(pool, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    match access_service::resolve_target(pool, auth, Some(row.athlete_id)).await {
        Ok(_) => Ok(row),
        Err(AppError::Coded {
            code: "ATHLETE_ACCESS_DENIED",
            ..
        }) => Err(not_found(id)),
        Err(e) => Err(e),
    }
}

/// DTO con l'eventuale attività collegata (giorno locale nel fuso dell'atleta).
async fn to_dto(pool: &PgPool, row: PlannedWorkoutRow) -> Result<PlannedWorkoutDto, AppError> {
    let activity = match row.activity_id {
        Some(activity_id) => {
            let timezone = user_repository::timezone_of(pool, row.athlete_id).await?;
            planned_workout_repository::activity_summary(pool, activity_id, &timezone).await?
        }
        None => None,
    };
    Ok(PlannedWorkoutDto::from_row(row, activity))
}

/// Dettaglio di un allenamento pianificato.
pub async fn get(pool: &PgPool, auth: &AuthUser, id: i64) -> Result<PlannedWorkoutDto, AppError> {
    let row = load_accessible(pool, auth, id).await?;
    to_dto(pool, row).await
}

/// Sostituisce il contenuto (non la data né il collegamento).
///
/// Il contenuto errato è `400` anche per un allenamento altrui: la validazione precede la ricerca.
pub async fn replace(
    pool: &PgPool,
    auth: &AuthUser,
    id: i64,
    input: WorkoutInput,
) -> Result<PlannedWorkoutDto, AppError> {
    let workout = validate(input)?;
    load_accessible(pool, auth, id).await?;
    let row = planned_workout_repository::update_content(pool, id, &workout)
        .await?
        .ok_or_else(|| not_found(id))?;
    to_dto(pool, row).await
}

/// Sposta l'allenamento a un'altra data; se la data cambia il collegamento con
/// l'attività si scioglie e si cerca un'attività da abbinare nel nuovo giorno.
pub async fn move_to(
    pool: &PgPool,
    auth: &AuthUser,
    id: i64,
    date: NaiveDate,
) -> Result<PlannedWorkoutDto, AppError> {
    date_bounds::check_year("date", Some(date))?;
    let before = load_accessible(pool, auth, id).await?;
    let mut row = planned_workout_repository::update_date(pool, id, date)
        .await?
        .ok_or_else(|| not_found(id))?;
    if before.date != date {
        link_after_write(pool, &mut row).await;
    }
    to_dto(pool, row).await
}

/// Elimina l'allenamento pianificato.
pub async fn delete(pool: &PgPool, auth: &AuthUser, id: i64) -> Result<(), AppError> {
    load_accessible(pool, auth, id).await?;
    if planned_workout_repository::delete(pool, id).await? {
        Ok(())
    } else {
        Err(not_found(id))
    }
}

/// Collega manualmente l'attività `activity_id` all'allenamento pianificato `id`.
///
/// L'attività deve essere dell'atleta (`404 ACTIVITY_NOT_FOUND`) e del giorno del
/// pianificato nel suo fuso (`400 VALIDATION_FAILED`); lo sport può essere diverso.
/// In una transazione l'attività viene scollegata da un eventuale altro pianificato e
/// collegata a questo.
pub async fn link_activity(
    pool: &PgPool,
    auth: &AuthUser,
    id: i64,
    activity_id: i64,
) -> Result<PlannedWorkoutDto, AppError> {
    let row = load_accessible(pool, auth, id).await?;
    let timezone = user_repository::timezone_of(pool, row.athlete_id).await?;

    let mut attempt = 1;
    loop {
        match link_in_transaction(pool, row.athlete_id, id, activity_id, &timezone).await {
            Err(e) if is_link_taken(&e) && attempt < LINK_ATTEMPTS => attempt += 1,
            result => break result?,
        }
    }

    let row = planned_workout_repository::find_by_id(pool, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    to_dto(pool, row).await
}

/// Controlli e scritture del collegamento manuale, in un'unica transazione.
///
/// La riga del pianificato resta bloccata (uno spostamento concorrente non può
/// cambiarne la data dopo il controllo) e l'attività non può essere eliminata fino al
/// commit.
async fn link_in_transaction(
    pool: &PgPool,
    athlete_id: i64,
    id: i64,
    activity_id: i64,
    timezone: &str,
) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;

    let date = planned_workout_repository::lock_date(&mut *tx, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    let activity_date = planned_workout_repository::activity_local_date(
        &mut *tx,
        athlete_id,
        activity_id,
        timezone,
    )
    .await?
    .ok_or_else(|| activity_not_found(activity_id))?;
    if activity_date != date {
        return Err(validation_error(format!(
            "l'attività è del {activity_date} e l'allenamento del {date}: \
             devono essere dello stesso giorno"
        )));
    }

    planned_workout_repository::unlink_activity_except(&mut *tx, activity_id, id).await?;
    planned_workout_repository::set_activity(&mut *tx, id, Some(activity_id)).await?;
    tx.commit().await?;
    Ok(())
}

/// Scollega l'attività dall'allenamento pianificato (nessun effetto se non è collegato).
pub async fn unlink_activity(pool: &PgPool, auth: &AuthUser, id: i64) -> Result<(), AppError> {
    load_accessible(pool, auth, id).await?;
    if planned_workout_repository::set_activity(pool, id, None).await? {
        Ok(())
    } else {
        Err(not_found(id))
    }
}

/// Collega un'attività appena importata al primo allenamento pianificato (per
/// creazione) non collegato dello stesso atleta, sport e giorno locale.
///
/// Nessuna modifica se l'attività è già collegata o non c'è un candidato; un conflitto
/// sull'indice unico (abbinamento concorrente) equivale a nessun abbinamento.
pub async fn auto_link_activity(
    pool: &PgPool,
    athlete_id: i64,
    activity_id: i64,
) -> Result<(), AppError> {
    let timezone = user_repository::timezone_of(pool, athlete_id).await?;
    match planned_workout_repository::link_activity_to_first_planned(
        pool,
        athlete_id,
        activity_id,
        &timezone,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(e) if is_link_taken(&e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Se il pianificato non è collegato, gli collega la prima attività (per orario di
/// inizio) dello stesso atleta, sport e giorno locale non collegata ad altri.
///
/// Ritorna l'id dell'attività collegata; un conflitto sull'indice unico equivale a
/// nessun abbinamento.
async fn auto_link_planned(
    pool: &PgPool,
    row: &PlannedWorkoutRow,
) -> Result<Option<i64>, AppError> {
    if row.activity_id.is_some() {
        return Ok(None);
    }
    let timezone = user_repository::timezone_of(pool, row.athlete_id).await?;
    match planned_workout_repository::link_first_activity_to_planned(pool, row.id, &timezone).await
    {
        Ok(linked) => Ok(linked),
        Err(e) if is_link_taken(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Abbinamento automatico dopo una creazione o uno spostamento già salvati: un errore
/// viene solo registrato, perché la scrittura principale è riuscita e non va
/// riportata al client come fallita.
async fn link_after_write(pool: &PgPool, row: &mut PlannedWorkoutRow) {
    match auto_link_planned(pool, row).await {
        Ok(Some(activity_id)) => row.activity_id = Some(activity_id),
        Ok(None) => {}
        Err(e) => tracing::warn!(
            planned_workout_id = row.id,
            "abbinamento automatico con un'attività fallito: {e}"
        ),
    }
}
