/// repositories/planned_workout_repository.rs — Query SQL per gli allenamenti pianificati
///
/// Nessun controllo d'accesso qui: la visibilità (atleta o coach collegato) è decisa dal
/// service. Gli step sono salvati come JSONB.
///
/// Il collegamento con un'attività svolta (`activity_id`) è unico per attività
/// (indice `planned_workouts_activity_unique`): una scrittura che lo violerebbe
/// fallisce con `ACTIVITY_LINK_TAKEN`. Il giorno di un'attività è
/// `(start_time AT TIME ZONE <fuso dell'atleta>)::date`.
use axum::http::StatusCode;
use chrono::NaiveDate;
use sqlx::PgExecutor;
use sqlx::types::Json;

use crate::dto::workout::ActivitySummaryDto;
use crate::errors::AppError;
use crate::models::workout::{PlannedWorkoutRow, ValidWorkout, WorkoutElement};

/// Codice dell'errore restituito quando l'attività è già collegata a un altro
/// allenamento pianificato (violazione di `planned_workouts_activity_unique`).
pub const ACTIVITY_LINK_TAKEN: &str = "ACTIVITY_LINK_TAKEN";

/// Converte la violazione dell'indice unico sul collegamento in `ACTIVITY_LINK_TAKEN`.
fn map_link_error(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::Database(db)
            if db.constraint() == Some("planned_workouts_activity_unique") =>
        {
            AppError::coded(
                StatusCode::CONFLICT,
                ACTIVITY_LINK_TAKEN,
                "Attività già collegata a un altro allenamento pianificato",
            )
        }
        e => AppError::Database(e),
    }
}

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

/// Collega l'attività `activity_id` dell'atleta al primo allenamento pianificato
/// (`ORDER BY created_at, id`) dello stesso sport e dello stesso giorno locale non
/// ancora collegato. Nessuna modifica se l'attività è già collegata o non c'è un
/// candidato. Ritorna `true` se ha collegato.
pub async fn link_activity_to_first_planned<'e>(
    executor: impl PgExecutor<'e>,
    athlete_id: i64,
    activity_id: i64,
    timezone: &str,
) -> Result<bool, AppError> {
    // `activity_id IS NULL` è ripetuto fuori dalla subquery: con due abbinamenti
    // concorrenti sullo stesso pianificato il secondo, dopo l'attesa del lock sulla
    // riga, la rivaluta e non sovrascrive il primo
    let result = sqlx::query!(
        r#"
        UPDATE planned_workouts
        SET activity_id = $2
        WHERE activity_id IS NULL
          AND id = (
            SELECT p.id
            FROM planned_workouts p
            JOIN activities a ON a.id = $2 AND a.user_id = $1
            WHERE p.athlete_id = $1
              AND p.activity_id IS NULL
              AND p.sport = a.sport
              AND p.date = (a.start_time AT TIME ZONE $3)::date
              AND NOT EXISTS (SELECT 1 FROM planned_workouts l WHERE l.activity_id = $2)
            ORDER BY p.created_at, p.id
            LIMIT 1
          )
        "#,
        athlete_id,
        activity_id,
        timezone
    )
    .execute(executor)
    .await
    .map_err(map_link_error)?;

    Ok(result.rows_affected() > 0)
}

/// Collega al pianificato `id`, se non è collegato, la prima attività (`ORDER BY
/// start_time, id`) del suo atleta, dello stesso sport e dello stesso giorno locale,
/// non collegata ad altri pianificati. Ritorna l'id dell'attività collegata.
pub async fn link_first_activity_to_planned<'e>(
    executor: impl PgExecutor<'e>,
    id: i64,
    timezone: &str,
) -> Result<Option<i64>, AppError> {
    let linked = sqlx::query_scalar!(
        r#"
        WITH candidate AS (
            SELECT a.id
            FROM planned_workouts p
            JOIN activities a
              ON a.user_id = p.athlete_id
             AND a.sport = p.sport
             AND (a.start_time AT TIME ZONE $2)::date = p.date
            WHERE p.id = $1
              AND p.activity_id IS NULL
              AND NOT EXISTS (SELECT 1 FROM planned_workouts l WHERE l.activity_id = a.id)
            ORDER BY a.start_time, a.id
            LIMIT 1
        )
        UPDATE planned_workouts
        SET activity_id = candidate.id
        FROM candidate
        WHERE planned_workouts.id = $1
          AND planned_workouts.activity_id IS NULL
        RETURNING candidate.id AS "activity_id!"
        "#,
        id,
        timezone
    )
    .fetch_optional(executor)
    .await
    .map_err(map_link_error)?;

    Ok(linked)
}

/// Data dell'allenamento pianificato, con la riga bloccata fino a fine transazione
/// (serializza collegamento manuale e spostamento). `None` se non esiste.
pub async fn lock_date<'e>(
    executor: impl PgExecutor<'e>,
    id: i64,
) -> Result<Option<NaiveDate>, AppError> {
    let date = sqlx::query_scalar!(
        "SELECT date FROM planned_workouts WHERE id = $1 FOR UPDATE",
        id
    )
    .fetch_optional(executor)
    .await?;

    Ok(date)
}

/// Giorno locale (nel fuso `timezone`) dell'attività `activity_id` di `athlete_id`;
/// `None` se non esiste o è di un altro atleta. La riga resta bloccata in
/// `FOR KEY SHARE` fino a fine transazione: non può essere eliminata nel frattempo.
pub async fn activity_local_date<'e>(
    executor: impl PgExecutor<'e>,
    athlete_id: i64,
    activity_id: i64,
    timezone: &str,
) -> Result<Option<NaiveDate>, AppError> {
    let date = sqlx::query_scalar!(
        r#"
        SELECT (start_time AT TIME ZONE $3)::date AS "local_date!"
        FROM activities
        WHERE id = $1 AND user_id = $2
        FOR KEY SHARE
        "#,
        activity_id,
        athlete_id,
        timezone
    )
    .fetch_optional(executor)
    .await?;

    Ok(date)
}

/// Scollega l'attività da ogni pianificato diverso da `except_id`.
pub async fn unlink_activity_except<'e>(
    executor: impl PgExecutor<'e>,
    activity_id: i64,
    except_id: i64,
) -> Result<(), AppError> {
    sqlx::query!(
        "UPDATE planned_workouts SET activity_id = NULL WHERE activity_id = $1 AND id <> $2",
        activity_id,
        except_id
    )
    .execute(executor)
    .await?;

    Ok(())
}

/// Imposta il collegamento del pianificato `id` (`None` → scollega); `false` se non esiste.
pub async fn set_activity<'e>(
    executor: impl PgExecutor<'e>,
    id: i64,
    activity_id: Option<i64>,
) -> Result<bool, AppError> {
    let result = sqlx::query!(
        "UPDATE planned_workouts SET activity_id = $2 WHERE id = $1",
        id,
        activity_id
    )
    .execute(executor)
    .await
    .map_err(map_link_error)?;

    Ok(result.rows_affected() > 0)
}

/// Allenamenti pianificati di `athlete_id` con data tra `from` e `to` (inclusi),
/// per data, `created_at` e id.
pub async fn list_in_range<'e>(
    executor: impl PgExecutor<'e>,
    athlete_id: i64,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<PlannedWorkoutRow>, AppError> {
    let rows = sqlx::query_as!(
        PlannedWorkoutRow,
        r#"
        SELECT id, athlete_id, created_by, date, sport, name, description,
               steps AS "steps: Json<Vec<WorkoutElement>>",
               planned_duration_s, duration_is_manual, planned_distance_m, distance_is_manual,
               activity_id, created_at, updated_at
        FROM planned_workouts
        WHERE athlete_id = $1 AND date BETWEEN $2 AND $3
        ORDER BY date, created_at, id
        "#,
        athlete_id,
        from,
        to
    )
    .fetch_all(executor)
    .await?;

    Ok(rows)
}

/// Riepilogo delle attività `activity_ids`, con il giorno locale nel fuso `timezone`
/// (una sola query per l'intero elenco).
pub async fn activity_summaries<'e>(
    executor: impl PgExecutor<'e>,
    activity_ids: &[i64],
    timezone: &str,
) -> Result<Vec<ActivitySummaryDto>, AppError> {
    let summaries = sqlx::query_as!(
        ActivitySummaryDto,
        r#"
        SELECT id, sport, name, start_time,
               (start_time AT TIME ZONE $2)::date AS "local_date!",
               elapsed_s, moving_s, distance_m
        FROM activities
        WHERE id = ANY($1)
        "#,
        activity_ids,
        timezone
    )
    .fetch_all(executor)
    .await?;

    Ok(summaries)
}

/// Attività di `athlete_id` con giorno locale (fuso `timezone`) tra `from` e `to`
/// (inclusi) non collegate ad alcun allenamento pianificato, per `start_time` e id.
pub async fn list_unplanned_activities<'e>(
    executor: impl PgExecutor<'e>,
    athlete_id: i64,
    from: NaiveDate,
    to: NaiveDate,
    timezone: &str,
) -> Result<Vec<ActivitySummaryDto>, AppError> {
    let activities = sqlx::query_as!(
        ActivitySummaryDto,
        r#"
        SELECT a.id, a.sport, a.name, a.start_time,
               (a.start_time AT TIME ZONE $4)::date AS "local_date!",
               a.elapsed_s, a.moving_s, a.distance_m
        FROM activities a
        WHERE a.user_id = $1
          AND (a.start_time AT TIME ZONE $4)::date BETWEEN $2 AND $3
          AND NOT EXISTS (SELECT 1 FROM planned_workouts p WHERE p.activity_id = a.id)
        ORDER BY a.start_time, a.id
        "#,
        athlete_id,
        from,
        to,
        timezone
    )
    .fetch_all(executor)
    .await?;

    Ok(activities)
}

/// Riepilogo dell'attività `activity_id`, con il giorno locale nel fuso `timezone`.
pub async fn activity_summary<'e>(
    executor: impl PgExecutor<'e>,
    activity_id: i64,
    timezone: &str,
) -> Result<Option<ActivitySummaryDto>, AppError> {
    let summary = sqlx::query_as!(
        ActivitySummaryDto,
        r#"
        SELECT id, sport, name, start_time,
               (start_time AT TIME ZONE $2)::date AS "local_date!",
               elapsed_s, moving_s, distance_m
        FROM activities
        WHERE id = $1
        "#,
        activity_id,
        timezone
    )
    .fetch_optional(executor)
    .await?;

    Ok(summary)
}
