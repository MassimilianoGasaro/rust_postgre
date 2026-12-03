/// dto/workout.rs — DTO degli allenamenti (libreria di modelli e allenamenti pianificati)
///
/// Il body di `POST`/`PUT /workout-templates` e `PUT /planned-workouts/:id` è `WorkoutInput`
/// (models/workout.rs).
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::models::workout::{PlannedWorkoutRow, WorkoutElement, WorkoutTemplate};

/// Modello di allenamento completo (dettaglio, creazione, sostituzione).
#[derive(Debug, PartialEq, Serialize)]
pub struct WorkoutTemplateDto {
    pub id: i64,
    pub sport: String,
    pub name: String,
    pub description: Option<String>,
    pub steps: Vec<WorkoutElement>,
    pub planned_duration_s: Option<i32>,
    pub duration_is_manual: bool,
    pub planned_distance_m: Option<f64>,
    pub distance_is_manual: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Modello nell'elenco: senza `steps` e `description`.
#[derive(Debug, Serialize)]
pub struct WorkoutTemplateSummaryDto {
    pub id: i64,
    pub sport: String,
    pub name: String,
    pub planned_duration_s: Option<i32>,
    pub duration_is_manual: bool,
    pub planned_distance_m: Option<f64>,
    pub distance_is_manual: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<WorkoutTemplate> for WorkoutTemplateDto {
    fn from(t: WorkoutTemplate) -> Self {
        WorkoutTemplateDto {
            id: t.id,
            sport: t.sport,
            name: t.name,
            description: t.description,
            steps: t.steps.0,
            planned_duration_s: t.planned_duration_s,
            duration_is_manual: t.duration_is_manual,
            planned_distance_m: t.planned_distance_m,
            distance_is_manual: t.distance_is_manual,
            created_at: t.created_at,
            updated_at: t.updated_at,
        }
    }
}

/// Attività svolta collegata a un allenamento pianificato (o nel calendario).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActivitySummaryDto {
    pub id: i64,
    pub sport: String,
    pub name: Option<String>,
    pub start_time: DateTime<Utc>,
    /// Giorno dell'attività nel fuso orario dell'atleta.
    pub local_date: NaiveDate,
    pub elapsed_s: i32,
    pub moving_s: Option<i32>,
    pub distance_m: Option<f64>,
}

/// Allenamento pianificato sul calendario di un atleta.
#[derive(Debug, PartialEq, Serialize)]
pub struct PlannedWorkoutDto {
    pub id: i64,
    pub athlete_id: i64,
    pub date: NaiveDate,
    pub sport: String,
    pub name: String,
    pub description: Option<String>,
    pub steps: Vec<WorkoutElement>,
    pub planned_duration_s: Option<i32>,
    pub duration_is_manual: bool,
    pub planned_distance_m: Option<f64>,
    pub distance_is_manual: bool,
    pub created_by: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub activity: Option<ActivitySummaryDto>,
}

impl PlannedWorkoutDto {
    /// Costruisce il DTO dalla riga e dall'eventuale attività collegata.
    pub fn from_row(row: PlannedWorkoutRow, activity: Option<ActivitySummaryDto>) -> Self {
        PlannedWorkoutDto {
            id: row.id,
            athlete_id: row.athlete_id,
            date: row.date,
            sport: row.sport,
            name: row.name,
            description: row.description,
            steps: row.steps.0,
            planned_duration_s: row.planned_duration_s,
            duration_is_manual: row.duration_is_manual,
            planned_distance_m: row.planned_distance_m,
            distance_is_manual: row.distance_is_manual,
            created_by: row.created_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
            activity,
        }
    }
}

/// Body di `POST /planned-workouts`: da un modello (`template_id`, nessun campo di
/// contenuto ammesso) oppure da zero (`sport` e `name` obbligatori).
#[derive(Debug, Deserialize)]
pub struct CreatePlannedWorkoutRequest {
    pub athlete_id: Option<i64>,
    pub date: NaiveDate,
    pub template_id: Option<i64>,
    pub sport: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub steps: Option<Vec<WorkoutElement>>,
    pub planned_duration_s: Option<i32>,
    pub planned_distance_m: Option<f64>,
}

/// Body di `PATCH /planned-workouts/:id`.
#[derive(Debug, Deserialize)]
pub struct MovePlannedWorkoutRequest {
    pub date: NaiveDate,
}

/// Body di `PUT /planned-workouts/:id/activity`.
#[derive(Debug, Deserialize)]
pub struct LinkActivityRequest {
    pub activity_id: i64,
}

/// Query string di `GET /calendar`: entrambe le date sono obbligatorie (estremi inclusi,
/// giorni nel fuso dell'atleta); se mancano la deserializzazione fallisce con
/// `400 VALIDATION_FAILED`.
#[derive(Debug, Deserialize)]
pub struct CalendarQuery {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Atleta di cui leggere il calendario (solo coach con link attivo)
    pub athlete_id: Option<i64>,
}

/// Calendario di un atleta in un periodo.
#[derive(Debug, Serialize)]
pub struct CalendarDto {
    pub athlete_id: i64,
    pub timezone: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Allenamenti pianificati del periodo, per data, `created_at` e id.
    pub planned_workouts: Vec<PlannedWorkoutDto>,
    /// Attività svolte nel periodo non collegate ad alcun pianificato, per `start_time`.
    pub unplanned_activities: Vec<ActivitySummaryDto>,
}
