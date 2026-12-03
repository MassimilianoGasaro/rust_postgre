/// repositories/workout_template_repository.rs — Query SQL per i modelli di allenamento
///
/// Ogni query è vincolata al proprietario (`owner_id`): il modello di un altro
/// utente per queste funzioni non esiste. Gli step sono salvati come JSONB.
use sqlx::PgExecutor;
use sqlx::types::Json;

use crate::dto::workout::WorkoutTemplateSummaryDto;
use crate::errors::AppError;
use crate::models::workout::{ValidWorkout, WorkoutElement, WorkoutTemplate};

/// Crea un modello per `owner_id` e lo ritorna.
pub async fn insert<'e>(
    executor: impl PgExecutor<'e>,
    owner_id: i64,
    w: &ValidWorkout,
) -> Result<WorkoutTemplate, AppError> {
    let row = sqlx::query_as!(
        WorkoutTemplate,
        r#"
        INSERT INTO workout_templates (
            owner_id, sport, name, description, steps,
            planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id, owner_id, sport, name, description,
                  steps AS "steps: Json<Vec<WorkoutElement>>",
                  planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual,
                  created_at, updated_at
        "#,
        owner_id,
        w.sport,
        w.name,
        w.description,
        Json(&w.steps) as Json<&Vec<WorkoutElement>>,
        w.planned_duration_s,
        w.duration_is_manual,
        w.planned_distance_m,
        w.distance_is_manual
    )
    .fetch_one(executor)
    .await?;

    Ok(row)
}

/// Modelli del proprietario, ordinati per nome e poi per id (senza step né descrizione).
pub async fn list<'e>(
    executor: impl PgExecutor<'e>,
    owner_id: i64,
) -> Result<Vec<WorkoutTemplateSummaryDto>, AppError> {
    let rows = sqlx::query_as!(
        WorkoutTemplateSummaryDto,
        r#"
        SELECT id, sport, name, planned_duration_s, duration_is_manual,
               planned_distance_m, distance_is_manual, created_at, updated_at
        FROM workout_templates
        WHERE owner_id = $1
        ORDER BY name, id
        "#,
        owner_id
    )
    .fetch_all(executor)
    .await?;

    Ok(rows)
}

/// Modello del proprietario, se esiste.
pub async fn find_owned<'e>(
    executor: impl PgExecutor<'e>,
    owner_id: i64,
    id: i64,
) -> Result<Option<WorkoutTemplate>, AppError> {
    let row = sqlx::query_as!(
        WorkoutTemplate,
        r#"
        SELECT id, owner_id, sport, name, description,
               steps AS "steps: Json<Vec<WorkoutElement>>",
               planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual,
               created_at, updated_at
        FROM workout_templates
        WHERE id = $1 AND owner_id = $2
        "#,
        id,
        owner_id
    )
    .fetch_optional(executor)
    .await?;

    Ok(row)
}

/// Sostituisce il contenuto del modello (aggiorna `updated_at`); `None` se non è del proprietario.
pub async fn update_owned<'e>(
    executor: impl PgExecutor<'e>,
    owner_id: i64,
    id: i64,
    w: &ValidWorkout,
) -> Result<Option<WorkoutTemplate>, AppError> {
    let row = sqlx::query_as!(
        WorkoutTemplate,
        r#"
        UPDATE workout_templates
        SET sport = $3, name = $4, description = $5, steps = $6,
            planned_duration_s = $7, duration_is_manual = $8,
            planned_distance_m = $9, distance_is_manual = $10,
            updated_at = NOW()
        WHERE id = $1 AND owner_id = $2
        RETURNING id, owner_id, sport, name, description,
                  steps AS "steps: Json<Vec<WorkoutElement>>",
                  planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual,
                  created_at, updated_at
        "#,
        id,
        owner_id,
        w.sport,
        w.name,
        w.description,
        Json(&w.steps) as Json<&Vec<WorkoutElement>>,
        w.planned_duration_s,
        w.duration_is_manual,
        w.planned_distance_m,
        w.distance_is_manual
    )
    .fetch_optional(executor)
    .await?;

    Ok(row)
}

/// Elimina il modello del proprietario; `false` se non esiste o è di un altro utente.
pub async fn delete_owned<'e>(
    executor: impl PgExecutor<'e>,
    owner_id: i64,
    id: i64,
) -> Result<bool, AppError> {
    let result = sqlx::query!(
        "DELETE FROM workout_templates WHERE id = $1 AND owner_id = $2",
        id,
        owner_id
    )
    .execute(executor)
    .await?;

    Ok(result.rows_affected() > 0)
}
