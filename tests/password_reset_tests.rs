//! Reset della password dimenticata:
//! `POST /api/auth/forgot-password` e `POST /api/auth/reset-password`.
//!
//! Le email finiscono nella casella in memoria dell'app di test (`TestApp::outbox`).

mod common;

use axum::http::{Method, StatusCode};
use serde_json::json;
use sqlx::PgPool;

use common::{TEST_APP_BASE_URL, TEST_PASSWORD, TestApp};

const NEW_PASSWORD: &str = "nuova-password-456";

async fn forgot(app: &TestApp, email: &str) -> (StatusCode, serde_json::Value) {
    app.request(
        Method::POST,
        "/api/auth/forgot-password",
        None,
        Some(json!({ "email": email })),
    )
    .await
}

async fn reset(app: &TestApp, token: &str, password: &str) -> (StatusCode, serde_json::Value) {
    app.request(
        Method::POST,
        "/api/auth/reset-password",
        None,
        Some(json!({ "token": token, "password": password })),
    )
    .await
}

async fn login(app: &TestApp, email: &str, password: &str) -> StatusCode {
    app.request(
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "email": email, "password": password })),
    )
    .await
    .0
}

/// Token contenuto nel link dell'ultima email inviata.
fn last_token(app: &TestApp) -> String {
    let outbox = app.outbox.lock().unwrap();
    let email = outbox.last().expect("nessuna email inviata");
    let prefix = format!("{TEST_APP_BASE_URL}/reset-password?token=");
    let start = email.text.find(&prefix).expect("link di reset assente") + prefix.len();
    email.text[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn sent_count(app: &TestApp) -> usize {
    app.outbox.lock().unwrap().len()
}

/// Sposta indietro nel tempo la creazione dei token (per superare il limite di frequenza).
async fn age_tokens(pool: &PgPool, minutes: i32) {
    sqlx::query(
        "UPDATE password_reset_tokens SET created_at = created_at - make_interval(mins => $1)",
    )
    .bind(minutes)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test]
async fn forgot_password_sends_link_and_reset_changes_password(pool: PgPool) {
    let app = common::test_app(pool);
    app.register("atleta@example.com", "atleta", "athlete")
        .await;

    let (status, body) = forgot(&app, "atleta@example.com").await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    {
        let outbox = app.outbox.lock().unwrap();
        assert_eq!(outbox.len(), 1);
        assert_eq!(outbox[0].to, "atleta@example.com");
        // Lingua di default del profilo: italiano
        assert_eq!(outbox[0].subject, "Reimposta la password");
        assert!(outbox[0].html.contains("/reset-password?token="));
    }

    let token = last_token(&app);
    let (status, body) = reset(&app, &token, NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    assert_eq!(
        login(&app, "atleta@example.com", NEW_PASSWORD).await,
        StatusCode::OK
    );
    assert_eq!(
        login(&app, "atleta@example.com", TEST_PASSWORD).await,
        StatusCode::UNAUTHORIZED
    );
}

/// Anche i coach possono reimpostare la password.
#[sqlx::test]
async fn coach_can_reset_password(pool: PgPool) {
    let app = common::test_app(pool);
    app.register("coach@example.com", "coach", "coach").await;

    forgot(&app, "coach@example.com").await;
    let (status, _) = reset(&app, &last_token(&app), NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        login(&app, "coach@example.com", NEW_PASSWORD).await,
        StatusCode::OK
    );
}

/// Email sconosciuta: stessa risposta di un'email registrata, nessuna email inviata.
#[sqlx::test]
async fn unknown_email_gets_same_response_and_no_email(pool: PgPool) {
    let app = common::test_app(pool);

    let (status, body) = forgot(&app, "nessuno@example.com").await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(sent_count(&app), 0);
}

#[sqlx::test]
async fn malformed_email_is_400(pool: PgPool) {
    let app = common::test_app(pool);

    let (status, body) = forgot(&app, "non-una-email").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "VALIDATION_FAILED");
}

/// Il link si usa una sola volta.
#[sqlx::test]
async fn token_is_single_use(pool: PgPool) {
    let app = common::test_app(pool);
    app.register("atleta@example.com", "atleta", "athlete")
        .await;
    forgot(&app, "atleta@example.com").await;
    let token = last_token(&app);

    assert_eq!(
        reset(&app, &token, NEW_PASSWORD).await.0,
        StatusCode::NO_CONTENT
    );

    let (status, body) = reset(&app, &token, "terza-password-789").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "INVALID_RESET_TOKEN");
}

#[sqlx::test]
async fn expired_token_is_rejected(pool: PgPool) {
    let app = common::test_app(pool.clone());
    app.register("atleta@example.com", "atleta", "athlete")
        .await;
    forgot(&app, "atleta@example.com").await;
    let token = last_token(&app);

    sqlx::query("UPDATE password_reset_tokens SET expires_at = NOW() - INTERVAL '1 second'")
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = reset(&app, &token, NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "INVALID_RESET_TOKEN");
    assert_eq!(
        login(&app, "atleta@example.com", TEST_PASSWORD).await,
        StatusCode::OK
    );
}

/// Il link vale un'ora.
#[sqlx::test]
async fn token_expires_after_one_hour(pool: PgPool) {
    let app = common::test_app(pool.clone());
    app.register("atleta@example.com", "atleta", "athlete")
        .await;
    forgot(&app, "atleta@example.com").await;

    let minutes: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM (expires_at - created_at))::float8 / 60 FROM password_reset_tokens",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((minutes - 60.0).abs() < 0.1, "durata {minutes} minuti");
}

#[sqlx::test]
async fn unknown_token_is_rejected(pool: PgPool) {
    let app = common::test_app(pool);

    let (status, body) = reset(&app, "token-inventato", NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "INVALID_RESET_TOKEN");
}

/// Una nuova richiesta invalida i link precedenti.
#[sqlx::test]
async fn new_request_invalidates_previous_link(pool: PgPool) {
    let app = common::test_app(pool.clone());
    app.register("atleta@example.com", "atleta", "athlete")
        .await;

    forgot(&app, "atleta@example.com").await;
    let old_token = last_token(&app);
    age_tokens(&pool, 3).await;
    forgot(&app, "atleta@example.com").await;
    let new_token = last_token(&app);
    assert_ne!(old_token, new_token);

    let (status, body) = reset(&app, &old_token, NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "INVALID_RESET_TOKEN");

    assert_eq!(
        reset(&app, &new_token, NEW_PASSWORD).await.0,
        StatusCode::NO_CONTENT
    );
}

/// Al massimo una email ogni 2 minuti per utente; la risposta non cambia.
#[sqlx::test]
async fn repeated_requests_are_rate_limited(pool: PgPool) {
    let app = common::test_app(pool.clone());
    app.register("atleta@example.com", "atleta", "athlete")
        .await;

    forgot(&app, "atleta@example.com").await;
    let (status, _) = forgot(&app, "atleta@example.com").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(sent_count(&app), 1);

    // Trascorsi i 2 minuti, una nuova richiesta invia un nuovo link
    let token = last_token(&app);
    age_tokens(&pool, 3).await;
    forgot(&app, "atleta@example.com").await;
    assert_eq!(sent_count(&app), 2);
    assert_ne!(last_token(&app), token);
}

/// Password troppo corta: errore di validazione e link ancora utilizzabile.
#[sqlx::test]
async fn short_password_is_rejected_and_token_stays_valid(pool: PgPool) {
    let app = common::test_app(pool);
    app.register("atleta@example.com", "atleta", "athlete")
        .await;
    forgot(&app, "atleta@example.com").await;
    let token = last_token(&app);

    let (status, body) = reset(&app, &token, "corta").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "VALIDATION_FAILED");

    assert_eq!(
        reset(&app, &token, NEW_PASSWORD).await.0,
        StatusCode::NO_CONTENT
    );
}

/// Dopo il reset le sessioni aperte prima non valgono più; un nuovo login sì.
#[sqlx::test]
async fn reset_closes_existing_sessions(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, old_token) = app
        .register("atleta@example.com", "atleta", "athlete")
        .await;

    // I JWT hanno risoluzione al secondo: il reset deve cadere in un secondo successivo
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;

    forgot(&app, "atleta@example.com").await;
    reset(&app, &last_token(&app), NEW_PASSWORD).await;

    let (status, _) = app
        .request(Method::GET, "/api/users/me", Some(&old_token), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = app
        .request(
            Method::POST,
            "/api/auth/login",
            None,
            Some(json!({ "email": "atleta@example.com", "password": NEW_PASSWORD })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let new_token = body["token"].as_str().unwrap();
    let (status, _) = app
        .request(Method::GET, "/api/users/me", Some(new_token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
}

/// L'email è nella lingua del profilo dell'utente.
#[sqlx::test]
async fn email_uses_profile_language(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app
        .register("athlete@example.com", "athlete", "athlete")
        .await;
    let (status, _) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({ "language": "en" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    forgot(&app, "athlete@example.com").await;
    let outbox = app.outbox.lock().unwrap();
    assert_eq!(outbox[0].subject, "Reset your password");
}

/// Un account disattivato non riceve il link.
#[sqlx::test]
async fn inactive_account_gets_no_email(pool: PgPool) {
    let app = common::test_app(pool.clone());
    let (id, _) = app
        .register("atleta@example.com", "atleta", "athlete")
        .await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();

    let (status, _) = forgot(&app, "atleta@example.com").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(sent_count(&app), 0);
}
