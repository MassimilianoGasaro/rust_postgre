/// dto/workout.rs — DTO degli allenamenti (libreria di modelli)
///
/// Il body di `POST`/`PUT /workout-templates` è `WorkoutInput` (models/workout.rs).
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::models::workout::{WorkoutElement, WorkoutTemplate};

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
