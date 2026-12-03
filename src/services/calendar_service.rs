/// services/calendar_service.rs — Calendario di un atleta in un periodo
///
/// Unisce gli allenamenti pianificati (con l'attività collegata) e le attività svolte
/// non collegate ad alcun pianificato, con i giorni nel fuso dell'atleta. Accessibile
/// all'atleta e ai coach con link `active` (`access_service::resolve_target`). Non
/// conosce HTTP.
use std::collections::HashMap;

use sqlx::PgPool;

use crate::dto::workout::{CalendarDto, CalendarQuery, PlannedWorkoutDto};
use crate::errors::AppError;
use crate::middleware::AuthUser;
use crate::repositories::{planned_workout_repository, user_repository};
use crate::services::auth_service::validation_error;
use crate::services::{access_service, date_bounds};

/// Differenza massima tra `to` e `from` in giorni: il periodo copre al massimo 62 giorni.
const MAX_SPAN_DAYS: i64 = 61;

/// Calendario di `query.athlete_id` (o dell'utente stesso) tra `from` e `to` inclusi.
///
/// La validazione (anni, `from <= to`, al massimo 62 giorni) precede il controllo
/// d'accesso. Il caricamento è set-based: una query per i pianificati, una per le loro
/// attività, una per le attività non collegate.
pub async fn get(
    pool: &PgPool,
    auth: &AuthUser,
    query: CalendarQuery,
) -> Result<CalendarDto, AppError> {
    let CalendarQuery {
        from,
        to,
        athlete_id,
    } = query;
    date_bounds::check_year("from", Some(from))?;
    date_bounds::check_year("to", Some(to))?;
    if from > to {
        return Err(validation_error("from non può essere successivo a to"));
    }
    if (to - from).num_days() > MAX_SPAN_DAYS {
        return Err(validation_error(format!(
            "il periodo non può superare {} giorni",
            MAX_SPAN_DAYS + 1
        )));
    }

    let athlete = access_service::resolve_target(pool, auth, athlete_id).await?;
    let timezone = user_repository::timezone_of(pool, athlete).await?;

    let rows = planned_workout_repository::list_in_range(pool, athlete, from, to).await?;
    let activity_ids: Vec<i64> = rows.iter().filter_map(|r| r.activity_id).collect();
    let mut activities: HashMap<i64, _> = if activity_ids.is_empty() {
        HashMap::new()
    } else {
        planned_workout_repository::activity_summaries(pool, &activity_ids, &timezone)
            .await?
            .into_iter()
            .map(|a| (a.id, a))
            .collect()
    };

    let planned_workouts = rows
        .into_iter()
        .map(|row| {
            let activity = row.activity_id.and_then(|id| activities.remove(&id));
            PlannedWorkoutDto::from_row(row, activity)
        })
        .collect();
    let unplanned_activities =
        planned_workout_repository::list_unplanned_activities(pool, athlete, from, to, &timezone)
            .await?;

    Ok(CalendarDto {
        athlete_id: athlete,
        timezone,
        from,
        to,
        planned_workouts,
        unplanned_activities,
    })
}
