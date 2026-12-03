/// services/planned_workout_service.rs — Logica di business degli allenamenti pianificati
///
/// Un allenamento pianificato appartiene al calendario di un atleta; lo gestiscono
/// l'atleta e i coach con link `active` (`access_service::resolve_target`). Per chi non
/// ha accesso un allenamento "non esiste" (404), anche dopo la revoca del link. Il
/// contenuto copiato da un modello è indipendente dal modello. Non conosce HTTP.
use axum::http::StatusCode;
use chrono::NaiveDate;
use sqlx::PgPool;

use crate::dto::workout::{CreatePlannedWorkoutRequest, PlannedWorkoutDto};
use crate::errors::AppError;
use crate::middleware::AuthUser;
use crate::models::workout::{PlannedWorkoutRow, ValidWorkout, WorkoutInput, validate};
use crate::repositories::planned_workout_repository;
use crate::services::auth_service::validation_error;
use crate::services::{access_service, date_bounds, workout_template_service};

fn not_found(id: i64) -> AppError {
    AppError::coded(
        StatusCode::NOT_FOUND,
        "PLANNED_WORKOUT_NOT_FOUND",
        format!("Allenamento pianificato {id} non trovato"),
    )
}

/// Contenuto dell'allenamento da pianificare: da un modello (da copiare) oppure già validato.
enum Content {
    Template(i64),
    Input(ValidWorkout),
}

/// Pianifica un allenamento (da modello oppure da zero) sul calendario dell'atleta.
///
/// Ordine: validazione dell'input → accesso all'atleta → contenuto (modello dell'utente
/// che pianifica, oppure input) → inserimento con `created_by = auth.id`.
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

    let row =
        planned_workout_repository::insert(pool, athlete, auth.id, req.date, &workout).await?;
    Ok(to_dto(row))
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
async fn load_accessible(
    pool: &PgPool,
    auth: &AuthUser,
    id: i64,
) -> Result<PlannedWorkoutRow, AppError> {
    let row = planned_workout_repository::find_by_id(pool, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    access_service::resolve_target(pool, auth, Some(row.athlete_id))
        .await
        .map_err(|_| not_found(id))?;
    Ok(row)
}

fn to_dto(row: PlannedWorkoutRow) -> PlannedWorkoutDto {
    // Il collegamento con l'attività svolta arriva con l'abbinamento
    PlannedWorkoutDto::from_row(row, None)
}

/// Dettaglio di un allenamento pianificato.
pub async fn get(pool: &PgPool, auth: &AuthUser, id: i64) -> Result<PlannedWorkoutDto, AppError> {
    Ok(to_dto(load_accessible(pool, auth, id).await?))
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
    Ok(to_dto(row))
}

/// Sposta l'allenamento a un'altra data; se la data cambia il collegamento con
/// l'attività si scioglie.
pub async fn move_to(
    pool: &PgPool,
    auth: &AuthUser,
    id: i64,
    date: NaiveDate,
) -> Result<PlannedWorkoutDto, AppError> {
    date_bounds::check_year("date", Some(date))?;
    load_accessible(pool, auth, id).await?;
    let row = planned_workout_repository::update_date(pool, id, date)
        .await?
        .ok_or_else(|| not_found(id))?;
    Ok(to_dto(row))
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
