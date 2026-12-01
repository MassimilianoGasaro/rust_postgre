/// repositories/password_reset_repository.rs — Query SQL per i token di reset della password
///
/// Nel DB c'è solo l'hash SHA-256 del token (`token_hash`), mai il token inviato per email.
use sqlx::{PgConnection, PgPool};

use crate::errors::AppError;

/// `true` se l'utente ha richiesto un reset negli ultimi `minutes` minuti.
pub async fn requested_within(pool: &PgPool, user_id: i64, minutes: i32) -> Result<bool, AppError> {
    let found = sqlx::query_scalar!(
        r#"
        SELECT 1 AS "found!" FROM password_reset_tokens
        WHERE user_id = $1 AND created_at > NOW() - make_interval(mins => $2)
        LIMIT 1
        "#,
        user_id,
        minutes
    )
    .fetch_optional(pool)
    .await?;

    Ok(found.is_some())
}

/// Elimina tutti i token dell'utente (dentro la transazione del chiamante).
pub async fn delete_for_user(conn: &mut PgConnection, user_id: i64) -> Result<(), AppError> {
    sqlx::query!(
        "DELETE FROM password_reset_tokens WHERE user_id = $1",
        user_id
    )
    .execute(conn)
    .await?;

    Ok(())
}

/// Salva un nuovo token valido per `valid_minutes` minuti (dentro la transazione del chiamante).
pub async fn insert(
    conn: &mut PgConnection,
    user_id: i64,
    token_hash: &str,
    valid_minutes: i32,
) -> Result<(), AppError> {
    sqlx::query!(
        r#"
        INSERT INTO password_reset_tokens (token_hash, user_id, expires_at)
        VALUES ($1, $2, NOW() + make_interval(mins => $3))
        "#,
        token_hash,
        user_id,
        valid_minutes
    )
    .execute(conn)
    .await?;

    Ok(())
}

/// Consuma un token non scaduto: lo elimina e restituisce l'utente a cui appartiene.
/// `None` se il token non esiste o è scaduto. Essendo un'unica `DELETE`, due richieste
/// simultanee con lo stesso token non possono usarlo entrambe.
pub async fn consume(conn: &mut PgConnection, token_hash: &str) -> Result<Option<i64>, AppError> {
    let user_id = sqlx::query_scalar!(
        r#"
        DELETE FROM password_reset_tokens
        WHERE token_hash = $1 AND expires_at > NOW()
        RETURNING user_id
        "#,
        token_hash
    )
    .fetch_optional(conn)
    .await?;

    Ok(user_id)
}
