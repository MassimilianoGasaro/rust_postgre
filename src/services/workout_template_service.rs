/// services/workout_template_service.rs — Logica di business della libreria di modelli
///
/// I modelli sono privati: solo il proprietario li legge e li modifica (nemmeno un coach
/// collegato). Per chiunque altro un modello "non esiste" (404). Non conosce HTTP.
use axum::http::StatusCode;
use sqlx::PgPool;

use crate::dto::workout::{WorkoutTemplateDto, WorkoutTemplateSummaryDto};
use crate::errors::AppError;
use crate::middleware::AuthUser;
use crate::models::workout::{ValidWorkout, WorkoutInput, validate};
use crate::repositories::workout_template_repository;

fn not_found(id: i64) -> AppError {
    AppError::coded(
        StatusCode::NOT_FOUND,
        "WORKOUT_TEMPLATE_NOT_FOUND",
        format!("Modello di allenamento {id} non trovato"),
    )
}

/// Modelli dell'utente, ordinati per nome e poi per id.
pub async fn list(
    pool: &PgPool,
    auth: &AuthUser,
) -> Result<Vec<WorkoutTemplateSummaryDto>, AppError> {
    workout_template_repository::list(pool, auth.id).await
}

/// Crea un modello dell'utente. `400 VALIDATION_FAILED` se il contenuto non è valido.
pub async fn create(
    pool: &PgPool,
    auth: &AuthUser,
    input: WorkoutInput,
) -> Result<WorkoutTemplateDto, AppError> {
    let workout = validate(input)?;
    let row = workout_template_repository::insert(pool, auth.id, &workout).await?;
    Ok(row.into())
}

/// Dettaglio di un modello dell'utente.
pub async fn get(pool: &PgPool, auth: &AuthUser, id: i64) -> Result<WorkoutTemplateDto, AppError> {
    let row = workout_template_repository::find_owned(pool, auth.id, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    Ok(row.into())
}

/// Sostituisce il contenuto di un modello dell'utente (`updated_at` aggiornato).
///
/// Il contenuto errato è `400` anche per un modello altrui: la validazione precede la ricerca.
pub async fn replace(
    pool: &PgPool,
    auth: &AuthUser,
    id: i64,
    input: WorkoutInput,
) -> Result<WorkoutTemplateDto, AppError> {
    let workout = validate(input)?;
    let row = workout_template_repository::update_owned(pool, auth.id, id, &workout)
        .await?
        .ok_or_else(|| not_found(id))?;
    Ok(row.into())
}

/// Elimina un modello dell'utente.
pub async fn delete(pool: &PgPool, auth: &AuthUser, id: i64) -> Result<(), AppError> {
    if workout_template_repository::delete_owned(pool, auth.id, id).await? {
        Ok(())
    } else {
        Err(not_found(id))
    }
}

/// Contenuto di un modello del proprietario, pronto per essere copiato in un allenamento
/// pianificato. `404 WORKOUT_TEMPLATE_NOT_FOUND` se non esiste o è di un altro utente.
pub async fn find_owned(pool: &PgPool, owner_id: i64, id: i64) -> Result<ValidWorkout, AppError> {
    let row = workout_template_repository::find_owned(pool, owner_id, id)
        .await?
        .ok_or_else(|| not_found(id))?;
    Ok(ValidWorkout {
        sport: row.sport,
        name: row.name,
        description: row.description,
        steps: row.steps.0,
        planned_duration_s: row.planned_duration_s,
        duration_is_manual: row.duration_is_manual,
        planned_distance_m: row.planned_distance_m,
        distance_is_manual: row.distance_is_manual,
    })
}
