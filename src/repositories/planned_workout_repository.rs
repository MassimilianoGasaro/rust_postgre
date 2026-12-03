/// repositories/planned_workout_repository.rs — Query SQL per gli allenamenti pianificati
///
/// Nessun controllo d'accesso qui: la visibilità (atleta o coach collegato) è decisa dal
/// service. Gli step sono salvati come JSONB.
use chrono::NaiveDate;
use sqlx::PgExecutor;
use sqlx::types::Json;

use crate::errors::AppError;
use crate::models::workout::{PlannedWorkoutRow, ValidWorkout, WorkoutElement};

/// Crea un allenamento pianificato sul calendario di `athlete_id` e lo ritorna.
pub async fn insert<'e>(
    executor: impl PgExecutor<'e>,
    athlete_id: i64,
    created_by: i64,
    date: NaiveDate,
    w: &ValidWorkout,
) -> Result<PlannedWorkoutRow, AppError> {
    let row = sqlx::query_as!(
        PlannedWorkoutRow,
        r#"
        INSERT INTO planned_workouts (
            athlete_id, created_by, date, sport, name, description, steps,
            planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING id, athlete_id, created_by, date, sport, name, description,
                  steps AS "steps: Json<Vec<WorkoutElement>>",
                  planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual,
                  activity_id, created_at, updated_at
        "#,
        athlete_id,
        created_by,
        date,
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

/// Allenamento pianificato per id, se esiste.
pub async fn find_by_id<'e>(
    executor: impl PgExecutor<'e>,
    id: i64,
) -> Result<Option<PlannedWorkoutRow>, AppError> {
    let row = sqlx::query_as!(
        PlannedWorkoutRow,
        r#"
        SELECT id, athlete_id, created_by, date, sport, name, description,
               steps AS "steps: Json<Vec<WorkoutElement>>",
               planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual,
               activity_id, created_at, updated_at
        FROM planned_workouts
        WHERE id = $1
        "#,
        id
    )
    .fetch_optional(executor)
    .await?;

    Ok(row)
}

/// Sostituisce il contenuto (non data né collegamento) e aggiorna `updated_at`.
pub async fn update_content<'e>(
    executor: impl PgExecutor<'e>,
    id: i64,
    w: &ValidWorkout,
) -> Result<Option<PlannedWorkoutRow>, AppError> {
    let row = sqlx::query_as!(
        PlannedWorkoutRow,
        r#"
        UPDATE planned_workouts
        SET sport = $2, name = $3, description = $4, steps = $5,
            planned_duration_s = $6, duration_is_manual = $7,
            planned_distance_m = $8, distance_is_manual = $9,
            updated_at = NOW()
        WHERE id = $1
        RETURNING id, athlete_id, created_by, date, sport, name, description,
                  steps AS "steps: Json<Vec<WorkoutElement>>",
                  planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual,
                  activity_id, created_at, updated_at
        "#,
        id,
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

/// Sposta l'allenamento a `date`. Se la data cambia il collegamento con l'attività
/// si scioglie (`activity_id = NULL`); con la stessa data resta.
pub async fn update_date<'e>(
    executor: impl PgExecutor<'e>,
    id: i64,
    date: NaiveDate,
) -> Result<Option<PlannedWorkoutRow>, AppError> {
    let row = sqlx::query_as!(
        PlannedWorkoutRow,
        r#"
        UPDATE planned_workouts
        SET activity_id = CASE WHEN date <> $2 THEN NULL ELSE activity_id END,
            date = $2,
            updated_at = NOW()
        WHERE id = $1
        RETURNING id, athlete_id, created_by, date, sport, name, description,
                  steps AS "steps: Json<Vec<WorkoutElement>>",
                  planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual,
                  activity_id, created_at, updated_at
        "#,
        id,
        date
    )
    .fetch_optional(executor)
    .await?;

    Ok(row)
}

/// Elimina l'allenamento pianificato; `false` se non esiste.
pub async fn delete<'e>(executor: impl PgExecutor<'e>, id: i64) -> Result<bool, AppError> {
    let result = sqlx::query!("DELETE FROM planned_workouts WHERE id = $1", id)
        .execute(executor)
        .await?;

    Ok(result.rows_affected() > 0)
}
