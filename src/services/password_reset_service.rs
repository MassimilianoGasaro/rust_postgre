/// services/password_reset_service.rs — Reset della password dimenticata
///
/// Flusso:
/// 1. `request_reset`: l'utente indica la sua email; se l'account esiste ed è attivo riceve un
///    link `<APP_BASE_URL>/reset-password?token=...` valido `TOKEN_VALIDITY_MINUTES` minuti.
///    La risposta è sempre la stessa, così il modulo non rivela quali email sono registrate.
/// 2. `reset_password`: con il token del link l'utente sceglie la nuova password; il token si
///    consuma, gli altri dell'utente vengono eliminati e le sessioni aperte smettono di valere.
use axum::http::StatusCode;
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::email::{Email, Mailer};
use crate::errors::AppError;
use crate::repositories::{password_reset_repository, user_repository};
use crate::services::auth_service::{hash_password, validate_email, validate_password};

/// Durata del link di reset.
pub const TOKEN_VALIDITY_MINUTES: i32 = 60;

/// Intervallo minimo tra due email di reset allo stesso utente.
pub const MIN_REQUEST_INTERVAL_MINUTES: i32 = 2;

/// Token non valido, scaduto o già usato: `400 INVALID_RESET_TOKEN`.
fn invalid_reset_token() -> AppError {
    AppError::coded(
        StatusCode::BAD_REQUEST,
        "INVALID_RESET_TOKEN",
        "Link di reset non valido o scaduto",
    )
}

/// Token casuale di 32 byte (256 bit) in esadecimale, dal generatore crittografico del sistema.
fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Hash SHA-256 del token: è l'unica forma salvata nel database.
fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Richiesta di reset per `email`. Restituisce `Ok(())` anche se l'email non è registrata,
/// se l'account è disattivato o se un link è stato inviato da meno di
/// `MIN_REQUEST_INTERVAL_MINUTES` minuti: in quei casi non parte nessuna email.
pub async fn request_reset(
    pool: &PgPool,
    mailer: &Mailer,
    app_base_url: &str,
    email: &str,
) -> Result<(), AppError> {
    validate_email(email)?;

    let Some(user) = user_repository::find_by_email(pool, email).await? else {
        return Ok(());
    };
    if !user.is_active {
        return Ok(());
    }
    if password_reset_repository::requested_within(pool, user.id, MIN_REQUEST_INTERVAL_MINUTES)
        .await?
    {
        return Ok(());
    }

    // Un solo link valido per utente: il nuovo sostituisce i precedenti
    let token = generate_token();
    let mut tx = pool.begin().await?;
    password_reset_repository::delete_for_user(&mut tx, user.id).await?;
    password_reset_repository::insert(
        &mut tx,
        user.id,
        &hash_token(&token),
        TOKEN_VALIDITY_MINUTES,
    )
    .await?;
    tx.commit().await?;

    let language = user_repository::language_of(pool, user.id).await?;
    let link = format!(
        "{}/reset-password?token={}",
        app_base_url.trim_end_matches('/'),
        token
    );
    mailer.send(reset_email(&user.email, &user.username, &language, &link));

    Ok(())
}

/// Imposta la nuova password usando il token del link.
pub async fn reset_password(pool: &PgPool, token: &str, password: String) -> Result<(), AppError> {
    // Validazione prima di consumare il token: con una password non valida il link resta usabile
    validate_password(&password)?;
    let password_hash = hash_password(password).await?;

    let mut tx = pool.begin().await?;
    let user_id = password_reset_repository::consume(&mut tx, &hash_token(token))
        .await?
        .ok_or_else(invalid_reset_token)?;
    user_repository::set_password_after_reset(&mut tx, user_id, &password_hash).await?;
    password_reset_repository::delete_for_user(&mut tx, user_id).await?;
    tx.commit().await?;

    Ok(())
}

/// Email con il link di reset, nella lingua del profilo (`en`, altrimenti italiano).
fn reset_email(to: &str, username: &str, language: &str, link: &str) -> Email {
    let validity_hours = TOKEN_VALIDITY_MINUTES / 60;
    let (subject, greeting, body, action, footer) = if language == "en" {
        (
            "Reset your password",
            format!("Hi {username},"),
            "we received a request to reset the password of your vo2maxxy account. \
             Use the link below to choose a new one.",
            "Reset password",
            format!(
                "The link is valid for {validity_hours} hour and can be used only once. \
                 If you didn't request it, ignore this email: your password won't change."
            ),
        )
    } else {
        (
            "Reimposta la password",
            format!("Ciao {username},"),
            "abbiamo ricevuto una richiesta di reimpostare la password del tuo account vo2maxxy. \
             Usa il link qui sotto per sceglierne una nuova.",
            "Reimposta la password",
            format!(
                "Il link vale {validity_hours} ora e si può usare una sola volta. \
                 Se non hai fatto tu la richiesta, ignora questa email: la password non cambia."
            ),
        )
    };

    let text = format!("{greeting}\n\n{body}\n\n{link}\n\n{footer}\n");
    // username: 3-50 caratteri tra lettere, cifre, '_', '.', '-' (nessun carattere HTML);
    // link: URL di configurazione + token esadecimale
    let html = format!(
        r#"<!doctype html>
<html>
  <body style="font-family: Arial, sans-serif; color: #1f2933; line-height: 1.5;">
    <p>{greeting}</p>
    <p>{body}</p>
    <p><a href="{link}" style="display: inline-block; padding: 10px 18px; background: #1565c0; color: #ffffff; text-decoration: none; border-radius: 4px;">{action}</a></p>
    <p style="font-size: 13px; color: #52606d;">{link}</p>
    <p style="font-size: 13px; color: #52606d;">{footer}</p>
  </body>
</html>
"#
    );

    Email {
        to: to.to_string(),
        subject: subject.to_string(),
        text,
        html,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_random_hex_and_hash_differs() {
        let a = generate_token();
        let b = generate_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
        assert_ne!(hash_token(&a), a);
        assert_eq!(hash_token(&a), hash_token(&a));
    }

    #[test]
    fn email_language_falls_back_to_italian() {
        let link = "https://app.example/reset-password?token=abc";
        assert_eq!(
            reset_email("a@b.c", "atleta", "en", link).subject,
            "Reset your password"
        );
        let it = reset_email("a@b.c", "atleta", "de", link);
        assert_eq!(it.subject, "Reimposta la password");
        assert!(it.text.contains(link) && it.html.contains(link));
    }
}
