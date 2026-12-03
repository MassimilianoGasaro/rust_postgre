/// controllers/workout_template_controller.rs — Handler HTTP della libreria di modelli
///
/// Endpoint protetti da JWT (modelli privati del proprietario):
///   GET    /workout-templates      → elenco (senza steps né description)
///   POST   /workout-templates      → crea un modello (201)
///   GET    /workout-templates/:id  → dettaglio
///   PUT    /workout-templates/:id  → sostituisce il contenuto
///   DELETE /workout-templates/:id  → elimina (204)
use axum::{Json, extract::State, http::StatusCode};

use crate::AppState;
use crate::dto::workout::{WorkoutTemplateDto, WorkoutTemplateSummaryDto};
use crate::errors::AppError;
use crate::extractors::{AppJson, AppPath};
use crate::middleware::AuthUser;
use crate::models::workout::WorkoutInput;
use crate::services::workout_template_service;

/// GET /workout-templates
pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Vec<WorkoutTemplateSummaryDto>>, AppError> {
    Ok(Json(
        workout_template_service::list(&state.pool, &auth).await?,
    ))
}

/// POST /workout-templates
pub async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    AppJson(input): AppJson<WorkoutInput>,
) -> Result<(StatusCode, Json<WorkoutTemplateDto>), AppError> {
    let created = workout_template_service::create(&state.pool, &auth, input).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// GET /workout-templates/:id
pub async fn get(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
) -> Result<Json<WorkoutTemplateDto>, AppError> {
    Ok(Json(
        workout_template_service::get(&state.pool, &auth, id).await?,
    ))
}

/// PUT /workout-templates/:id
pub async fn replace(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
    AppJson(input): AppJson<WorkoutInput>,
) -> Result<Json<WorkoutTemplateDto>, AppError> {
    Ok(Json(
        workout_template_service::replace(&state.pool, &auth, id, input).await?,
    ))
}

/// DELETE /workout-templates/:id
pub async fn delete(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
) -> Result<StatusCode, AppError> {
    workout_template_service::delete(&state.pool, &auth, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
