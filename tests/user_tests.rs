mod common;

use axum::http::{Method, StatusCode};
use rust_postgre::dto::user::DeleteMeRequest;
use rust_postgre::repositories::user_repository;
use rust_postgre::services::user_service;
use serde_json::json;
use sqlx::PgPool;

#[sqlx::test]
async fn me_requires_token(pool: PgPool) {
    let app = common::test_app(pool);
    let (status, body) = app.request(Method::GET, "/api/users/me", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "UNAUTHORIZED");
}

#[sqlx::test]
async fn me_returns_default_profile(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, body) = app
        .request(Method::GET, "/api/users/me", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], id);
    assert_eq!(body["email"], "a@example.com");
    assert_eq!(body["username"], "atleta");
    assert_eq!(body["role"], "athlete");
    assert!(body["created_at"].is_string());
    assert!(body.get("password_hash").is_none());
    assert_eq!(body["profile"]["language"], "it");
    assert_eq!(body["profile"]["timezone"], "Europe/Rome");
    assert!(body["profile"]["weight_kg"].is_null());
    assert!(body["profile"]["birth_date"].is_null());
}

#[sqlx::test]
async fn patch_me_updates_profile_fields(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({
                "weight_kg": 70.5,
                "max_hr": 190,
                "birth_date": "1990-05-17",
                "sex": "female",
                "language": "en"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["profile"]["weight_kg"], 70.5);

    let (_, body) = app
        .request(Method::GET, "/api/users/me", Some(&token), None)
        .await;
    assert_eq!(body["profile"]["weight_kg"], 70.5);
    assert_eq!(body["profile"]["max_hr"], 190);
    assert_eq!(body["profile"]["birth_date"], "1990-05-17");
    assert_eq!(body["profile"]["sex"], "female");
    assert_eq!(body["profile"]["language"], "en");
    // i campi non inviati restano invariati
    assert_eq!(body["profile"]["timezone"], "Europe/Rome");
}

#[sqlx::test]
async fn patch_me_null_clears_field_and_absent_keeps_it(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    app.request(
        Method::PATCH,
        "/api/users/me",
        Some(&token),
        Some(json!({"weight_kg": 70.5, "max_hr": 190})),
    )
    .await;

    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({"weight_kg": null})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["profile"]["weight_kg"].is_null());
    assert_eq!(body["profile"]["max_hr"], 190);
}

#[sqlx::test]
async fn patch_me_updates_account_fields_and_password(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({
                "username": "nuovo.nome",
                "password": "nuovapassword1",
                "current_password": common::TEST_PASSWORD,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["username"], "nuovo.nome");

    let (status, _) = app
        .request(
            Method::POST,
            "/api/auth/login",
            None,
            Some(json!({"email": "a@example.com", "password": "nuovapassword1"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

/// Cambiare password o email richiede la password attuale.
#[sqlx::test]
async fn patch_me_sensitive_fields_require_current_password(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;

    for change in [
        json!({"password": "nuovapassword1"}),
        json!({"email": "b@example.com"}),
    ] {
        // Assente → 400
        let (status, body) = app
            .request(
                Method::PATCH,
                "/api/users/me",
                Some(&token),
                Some(change.clone()),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{change}");
        assert_eq!(body["code"], "VALIDATION_FAILED", "{change}");

        // Errata → 401
        let mut wrong = change.clone();
        wrong["current_password"] = json!("sbagliata123");
        let (status, body) = app
            .request(Method::PATCH, "/api/users/me", Some(&token), Some(wrong))
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{change}");
        assert_eq!(body["code"], "INVALID_CREDENTIALS", "{change}");
    }

    // Nessuna modifica applicata: email e password sono quelle iniziali
    let (status, body) = app
        .request(Method::GET, "/api/users/me", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["email"], "a@example.com");
    let (status, _) = app
        .request(
            Method::POST,
            "/api/auth/login",
            None,
            Some(json!({"email": "a@example.com", "password": common::TEST_PASSWORD})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // Con la password attuale corretta l'email cambia
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({"email": "b@example.com", "current_password": common::TEST_PASSWORD})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["email"], "b@example.com");
}

#[sqlx::test]
async fn patch_me_conflicting_username_is_409(pool: PgPool) {
    let app = common::test_app(pool);
    app.register("b@example.com", "occupato", "athlete").await;
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({"username": "occupato"})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "USERNAME_TAKEN");
}

#[sqlx::test]
async fn patch_me_invalid_timezone_is_400(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({"timezone": "Mars/Base"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "INVALID_TIMEZONE");
}

#[sqlx::test]
async fn patch_me_valid_timezone_is_stored_and_readable_by_timezone_of(pool: PgPool) {
    let app = common::test_app(pool.clone());
    let (id, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({"timezone": "America/New_York"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["profile"]["timezone"], "America/New_York");
    assert_eq!(
        user_repository::timezone_of(&pool, id).await.unwrap(),
        "America/New_York"
    );
}

#[sqlx::test]
async fn patch_me_validation_errors_are_400(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    for bad in [
        json!({"language": "fr"}),
        json!({"password": "corta"}),
        json!({"sex": "robot"}),
        json!({"max_hr": "tanti"}),
        json!({"weight_kg": -3.0}),
    ] {
        let (status, body) = app
            .request(
                Method::PATCH,
                "/api/users/me",
                Some(&token),
                Some(bad.clone()),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(body["code"], "VALIDATION_FAILED", "{bad}");
    }
}

#[sqlx::test]
async fn old_users_routes_are_gone(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, _) = app
        .request(Method::GET, &format!("/api/users/{id}"), Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app
        .request(Method::GET, "/api/users", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn delete_me_then_login_fails(pool: PgPool) {
    let app = common::test_app(pool.clone());
    let (id, token) = app.register("a@example.com", "atleta", "athlete").await;

    // cartella upload dell'utente: deve sparire insieme all'account
    let user_dir = app.upload_dir.path().join(id.to_string());
    std::fs::create_dir_all(&user_dir).unwrap();
    std::fs::write(user_dir.join("file.fit"), b"dati").unwrap();

    let (status, _) = app
        .request(
            Method::DELETE,
            "/api/users/me",
            Some(&token),
            Some(json!({"current_password": common::TEST_PASSWORD})),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!user_dir.exists());

    let (status, _) = app
        .request(
            Method::POST,
            "/api/auth/login",
            None,
            Some(json!({"email": "a@example.com", "password": common::TEST_PASSWORD})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // il profilo è stato eliminato in cascata
    let n = sqlx::query_scalar!("SELECT COUNT(*) FROM user_profiles WHERE user_id = $1", id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, Some(0));
}

#[sqlx::test]
async fn delete_me_without_upload_dir_is_204(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, _) = app
        .request(
            Method::DELETE,
            "/api/users/me",
            Some(&token),
            Some(json!({"current_password": common::TEST_PASSWORD})),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// Senza consenso cardiaco nessun file è stato salvato: l'eliminazione dell'account riesce.
#[sqlx::test]
async fn delete_me_without_stored_files_succeeds(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = app
        .register_without_hr_consent("a@example.com", "atleta", "athlete")
        .await;
    let (status, body) = app
        .upload(
            &token,
            &[("run.gpx", include_bytes!("fixtures/run.gpx").to_vec())],
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    app.wait_import(&token, body["id"].as_i64().unwrap()).await;
    assert!(!app.upload_dir.path().join(id.to_string()).exists());

    let (status, body) = app
        .request(
            Method::DELETE,
            "/api/users/me",
            Some(&token),
            Some(json!({"current_password": common::TEST_PASSWORD})),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

/// L'eliminazione dell'account richiede la password attuale.
#[sqlx::test]
async fn delete_me_requires_current_password(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;

    for body in [None, Some(json!({})), Some(json!({"current_password": 5}))] {
        let (status, resp) = app
            .request(Method::DELETE, "/api/users/me", Some(&token), body.clone())
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body:?}");
        assert_eq!(resp["code"], "VALIDATION_FAILED", "{body:?}");
    }

    let (status, resp) = app
        .request(
            Method::DELETE,
            "/api/users/me",
            Some(&token),
            Some(json!({"current_password": "sbagliata123"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(resp["code"], "INVALID_CREDENTIALS");

    // L'account esiste ancora
    let (status, _) = app
        .request(Method::GET, "/api/users/me", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
}

/// Account già eliminato (es. due richieste concorrenti): l'eliminazione riesce comunque.
#[sqlx::test]
async fn delete_me_of_already_deleted_account_succeeds(pool: PgPool) {
    let app = common::test_app(pool.clone());
    let req = DeleteMeRequest {
        current_password: common::TEST_PASSWORD.to_string(),
    };
    user_service::delete_me(&pool, app.upload_dir.path(), 999_999, req)
        .await
        .expect("account già eliminato: nessun errore");
}

/// Un errore di I/O sui file dell'utente non espone dettagli (percorsi) nella risposta.
#[sqlx::test]
async fn delete_me_io_error_is_generic_500(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = app.register("a@example.com", "atleta", "athlete").await;
    // Un file al posto della cartella dell'utente: la rimozione fallisce
    std::fs::write(app.upload_dir.path().join(id.to_string()), b"x").unwrap();

    let (status, body) = app
        .request(
            Method::DELETE,
            "/api/users/me",
            Some(&token),
            Some(json!({"current_password": common::TEST_PASSWORD})),
        )
        .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["code"], "INTERNAL");
    assert_eq!(body["error"], "Errore interno del server");
}

#[sqlx::test]
async fn patch_me_hr_without_consent_is_rejected(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app
        .register_without_hr_consent("a@example.com", "atleta", "athlete")
        .await;

    for payload in [json!({"max_hr": 190}), json!({"resting_hr": 50})] {
        let (status, body) = app
            .request(Method::PATCH, "/api/users/me", Some(&token), Some(payload))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "HR_CONSENT_REQUIRED");
    }

    // Il profilo resta invariato.
    let (_, body) = app
        .request(Method::GET, "/api/users/me", Some(&token), None)
        .await;
    assert!(body["profile"]["max_hr"].is_null());
    assert!(body["profile"]["resting_hr"].is_null());
}

#[sqlx::test]
async fn patch_me_clearing_hr_without_consent_is_allowed(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app
        .register_without_hr_consent("a@example.com", "atleta", "athlete")
        .await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({"max_hr": null, "resting_hr": null})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test]
async fn patch_me_other_fields_without_hr_consent_work(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app
        .register_without_hr_consent("a@example.com", "atleta", "athlete")
        .await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({"weight_kg": 70})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["profile"]["weight_kg"], 70.0);
}

// ── Consenso ai dati cardiaci ────────────────────────────────────────────

/// FIT sintetico con FC media 132 e massima 155.
const RIDE_FIT: &[u8] = include_bytes!("fixtures/ride.fit");

/// `PUT /api/users/me/hr-consent` con il valore indicato.
async fn put_hr_consent(
    app: &common::TestApp,
    token: &str,
    consent: bool,
) -> (StatusCode, serde_json::Value) {
    app.request(
        Method::PUT,
        "/api/users/me/hr-consent",
        Some(token),
        Some(json!({ "consent": consent })),
    )
    .await
}

/// Importa `ride.fit` e ritorna l'id dell'attività.
async fn import_ride(app: &common::TestApp, token: &str) -> i64 {
    let (status, body) = app.upload(token, &[("ride.fit", RIDE_FIT.to_vec())]).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let result = app.wait_import(token, body["id"].as_i64().unwrap()).await;
    assert_eq!(result["items"][0]["status"], "imported", "{result}");
    result["items"][0]["activity_id"].as_i64().unwrap()
}

#[sqlx::test]
async fn revoke_hr_consent_deletes_hr_data_and_files(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({ "max_hr": 190, "resting_hr": 50 })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let activity_id = import_ride(&app, &token).await;

    let file_path: String = sqlx::query_scalar("SELECT file_path FROM activities WHERE id = $1")
        .bind(activity_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let file = app.upload_dir.path().join(&file_path);
    assert!(file.exists(), "il file originale dovrebbe esistere");

    let (status, body) = put_hr_consent(&app, &token, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hr_consent"], false);
    assert!(body["profile"]["max_hr"].is_null(), "{body}");
    assert!(body["profile"]["resting_hr"].is_null(), "{body}");

    let (_, me) = app
        .request(Method::GET, "/api/users/me", Some(&token), None)
        .await;
    assert_eq!(me["hr_consent"], false);
    assert!(me["profile"]["max_hr"].is_null());
    assert!(me["profile"]["resting_hr"].is_null());

    let (_, list) = app
        .request(Method::GET, "/api/activities", Some(&token), None)
        .await;
    let activity = &list["items"][0];
    assert_eq!(activity["id"].as_i64(), Some(activity_id));
    assert!(activity["avg_hr"].is_null(), "{activity}");
    assert!(activity["max_hr"].is_null(), "{activity}");
    // Le altre metriche restano
    assert_eq!(activity["avg_power_w"], 205);

    let stored: Option<String> =
        sqlx::query_scalar("SELECT file_path FROM activities WHERE id = $1")
            .bind(activity_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(stored, None);
    assert!(!file.exists(), "il file originale doveva essere eliminato");
}

#[sqlx::test]
async fn revoke_hr_consent_twice_is_ok(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;

    let (status, body) = put_hr_consent(&app, &token, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hr_consent"], false);
    let (status, body) = put_hr_consent(&app, &token, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hr_consent"], false);
}

#[sqlx::test]
async fn grant_hr_consent_enables_hr_on_next_import(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app
        .register_without_hr_consent("a@example.com", "atleta", "athlete")
        .await;

    let (status, body) = put_hr_consent(&app, &token, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hr_consent"], true);

    let activity_id = import_ride(&app, &token).await;
    let (_, list) = app
        .request(Method::GET, "/api/activities", Some(&token), None)
        .await;
    assert_eq!(list["items"][0]["avg_hr"], 132, "{list}");
    assert_eq!(list["items"][0]["max_hr"], 155, "{list}");

    let file_path: Option<String> =
        sqlx::query_scalar("SELECT file_path FROM activities WHERE id = $1")
            .bind(activity_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    let file_path = file_path.expect("file_path atteso dopo il consenso");
    assert!(app.upload_dir.path().join(file_path).exists());
}

#[sqlx::test]
async fn coach_sees_no_hr_after_athlete_revokes(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, athlete_token) = app.register("a@example.com", "atleta", "athlete").await;
    let (_, coach_token) = app.register("c@example.com", "allenatore", "coach").await;
    let (status, link) = app
        .request(
            Method::POST,
            "/api/coach-links",
            Some(&athlete_token),
            Some(json!({ "coach": "allenatore" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{link}");
    let (status, body) = app
        .request(
            Method::POST,
            &format!("/api/coach-links/{}/accept", link["id"]),
            Some(&coach_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    import_ride(&app, &athlete_token).await;

    let uri = format!("/api/activities?athlete_id={athlete_id}");
    let (_, before) = app
        .request(Method::GET, &uri, Some(&coach_token), None)
        .await;
    assert_eq!(before["items"][0]["avg_hr"], 132, "{before}");

    let (status, body) = put_hr_consent(&app, &athlete_token, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, after) = app
        .request(Method::GET, &uri, Some(&coach_token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert!(after["items"][0]["avg_hr"].is_null(), "{after}");
    assert!(after["items"][0]["max_hr"].is_null(), "{after}");
}

#[sqlx::test]
async fn patch_me_hr_after_revoke_is_rejected(pool: PgPool) {
    let app = common::test_app(pool);
    let (user_id, token) = app.register("a@example.com", "atleta", "athlete").await;
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&token),
            Some(json!({ "max_hr": 190 })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = put_hr_consent(&app, &token, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    for payload in [json!({"max_hr": 185}), json!({"resting_hr": 55})] {
        let (status, body) = app
            .request(Method::PATCH, "/api/users/me", Some(&token), Some(payload))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "HR_CONSENT_REQUIRED");
    }

    // Il profilo resta senza dati cardiaci (nel DB, non solo nella risposta).
    let (max_hr, resting_hr): (Option<i32>, Option<i32>) =
        sqlx::query_as("SELECT max_hr, resting_hr FROM user_profiles WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!((max_hr, resting_hr), (None, None));
}

#[sqlx::test]
async fn grant_hr_consent_twice_keeps_first_timestamp(pool: PgPool) {
    let app = common::test_app(pool);
    let (user_id, token) = app
        .register_without_hr_consent("a@example.com", "atleta", "athlete")
        .await;
    let read_consent = || async {
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT hr_consent_at FROM users WHERE id = $1",
        )
        .bind(user_id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
    };

    let (status, body) = put_hr_consent(&app, &token, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first = read_consent().await.expect("consenso registrato");

    let (status, body) = put_hr_consent(&app, &token, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(read_consent().await, Some(first));
}

#[sqlx::test]
async fn legacy_user_me_has_no_consent(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    // Utente precedente all'introduzione dei consensi
    sqlx::query(
        "UPDATE users SET service_consent_at = NULL, privacy_policy_version = NULL, hr_consent_at = NULL",
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let (status, body) = app
        .request(Method::GET, "/api/users/me", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hr_consent"], false);
    assert!(body["privacy_policy_version"].is_null(), "{body}");
}

#[sqlx::test]
async fn revoke_leaves_other_users_untouched(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token_a) = app.register("a@example.com", "atleta", "athlete").await;
    let (_, token_b) = app.register("b@example.com", "atleta2", "athlete").await;
    import_ride(&app, &token_a).await;
    let activity_b = import_ride(&app, &token_b).await;

    let (status, body) = put_hr_consent(&app, &token_a, false).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Il secondo utente conserva FC, riferimento al file e file su disco.
    let (_, list) = app
        .request(Method::GET, "/api/activities", Some(&token_b), None)
        .await;
    assert_eq!(list["items"][0]["avg_hr"], 132, "{list}");
    let file_path: Option<String> =
        sqlx::query_scalar("SELECT file_path FROM activities WHERE id = $1")
            .bind(activity_b)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    let file_path = file_path.expect("file_path del secondo utente intatto");
    assert!(app.upload_dir.path().join(file_path).exists());
}

#[sqlx::test]
async fn hr_consent_requires_auth(pool: PgPool) {
    let app = common::test_app(pool);
    let (status, body) = app
        .request(
            Method::PUT,
            "/api/users/me/hr-consent",
            None,
            Some(json!({ "consent": false })),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
}
