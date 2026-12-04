/// controllers/calendar_controller.rs — Handler HTTP del calendario
///
/// Endpoint protetto da JWT (atleta, o coach con link attivo tramite `athlete_id`):
///   GET /calendar?from=&to=&athlete_id= → pianificati e attività non pianificate del periodo
use axum::{Json, extract::State};

use crate::AppState;
use crate::dto::workout::{CalendarDto, CalendarQuery};
use crate::errors::AppError;
use crate::extractors::AppQuery;
use crate::middleware::AuthUser;
use crate::services::calendar_service;

/// GET /calendar?from=&to=&athlete_id=
pub async fn get(
    State(state): State<AppState>,
    auth: AuthUser,
    AppQuery(query): AppQuery<CalendarQuery>,
) -> Result<Json<CalendarDto>, AppError> {
    Ok(Json(
        calendar_service::get(&state.pool, &auth, query).await?,
    ))
}
