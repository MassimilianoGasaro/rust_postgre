/// controllers/planned_workout_controller.rs — Handler HTTP degli allenamenti pianificati
///
/// Endpoint protetti da JWT (atleta o coach con link attivo):
///   POST   /planned-workouts      → pianifica un allenamento (201)
///   GET    /planned-workouts/:id  → dettaglio
///   PUT    /planned-workouts/:id  → sostituisce il contenuto
///   PATCH  /planned-workouts/:id  → sposta a un'altra data
///   DELETE /planned-workouts/:id  → elimina (204)
///   PUT    /planned-workouts/:id/activity → collega un'attività svolta
///   DELETE /planned-workouts/:id/activity → scollega l'attività (204)
use axum::{Json, extract::State, http::StatusCode};

use crate::AppState;
use crate::dto::workout::{
    CreatePlannedWorkoutRequest, LinkActivityRequest, MovePlannedWorkoutRequest, PlannedWorkoutDto,
};
use crate::errors::AppError;
use crate::extractors::{AppJson, AppPath};
use crate::middleware::AuthUser;
use crate::models::workout::WorkoutInput;
use crate::services::planned_workout_service;

/// POST /planned-workouts
pub async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    AppJson(req): AppJson<CreatePlannedWorkoutRequest>,
) -> Result<(StatusCode, Json<PlannedWorkoutDto>), AppError> {
    let created = planned_workout_service::create(&state.pool, &auth, req).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

/// GET /planned-workouts/:id
pub async fn get(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
) -> Result<Json<PlannedWorkoutDto>, AppError> {
    Ok(Json(
        planned_workout_service::get(&state.pool, &auth, id).await?,
    ))
}

/// PUT /planned-workouts/:id
pub async fn replace(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
    AppJson(input): AppJson<WorkoutInput>,
) -> Result<Json<PlannedWorkoutDto>, AppError> {
    Ok(Json(
        planned_workout_service::replace(&state.pool, &auth, id, input).await?,
    ))
}

/// PATCH /planned-workouts/:id
pub async fn move_to(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<MovePlannedWorkoutRequest>,
) -> Result<Json<PlannedWorkoutDto>, AppError> {
    Ok(Json(
        planned_workout_service::move_to(&state.pool, &auth, id, req.date).await?,
    ))
}

/// DELETE /planned-workouts/:id
pub async fn delete(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
) -> Result<StatusCode, AppError> {
    planned_workout_service::delete(&state.pool, &auth, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// PUT /planned-workouts/:id/activity
pub async fn link_activity(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
    AppJson(req): AppJson<LinkActivityRequest>,
) -> Result<Json<PlannedWorkoutDto>, AppError> {
    Ok(Json(
        planned_workout_service::link_activity(&state.pool, &auth, id, req.activity_id).await?,
    ))
}

/// DELETE /planned-workouts/:id/activity
pub async fn unlink_activity(
    State(state): State<AppState>,
    auth: AuthUser,
    AppPath(id): AppPath<i64>,
) -> Result<StatusCode, AppError> {
    planned_workout_service::unlink_activity(&state.pool, &auth, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
