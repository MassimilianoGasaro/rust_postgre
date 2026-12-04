mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::TestApp;

/// Crea un atleta; ritorna `(id, token)`.
async fn athlete(app: &TestApp) -> (i64, String) {
    app.register("atleta@example.com", "atleta", "athlete")
        .await
}

/// Inserisce direttamente un'attività (l'`n` rende unico lo SHA del file); ritorna l'id.
async fn insert(pool: &PgPool, user_id: i64, sport: &str, start_time: &str, n: u32) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO activities (user_id, sport, sport_raw, start_time, elapsed_s,
                                 file_format, file_path, file_sha256)
         VALUES ($1, $2, $2, $3::timestamptz, 600, 'gpx', $4, $5)
         RETURNING id",
    )
    .bind(user_id)
    .bind(sport)
    .bind(start_time)
    .bind(format!("{user_id}/{n}.gpx"))
    .bind(format!("sha-{n}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Pianifica un allenamento da zero per l'utente autenticato; ritorna il corpo (201).
async fn plan(app: &TestApp, token: &str, sport: &str, date: &str) -> Value {
    let (status, body) = app
        .request(
            Method::POST,
            "/api/planned-workouts",
            Some(token),
            Some(json!({"date": date, "sport": sport, "name": "Allenamento"})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn calendar(app: &TestApp, token: &str, query: &str) -> (StatusCode, Value) {
    app.request(
        Method::GET,
        &format!("/api/calendar?{query}"),
        Some(token),
        None,
    )
    .await
}

#[sqlx::test]
async fn calendar_lists_planned_and_unplanned(pool: PgPool) {
    let app = common::test_app(pool.clone());
    let (athlete_id, token) = athlete(&app).await;

    let run = insert(&pool, athlete_id, "running", "2026-01-10T07:00:00Z", 1).await;
    let ride = insert(&pool, athlete_id, "cycling", "2026-01-08T08:00:00Z", 2).await;
    // Pianificato dopo l'attività: si collega da solo alla corsa
    let linked = plan(&app, &token, "running", "2026-01-10").await;
    assert_eq!(linked["activity"]["id"], run, "{linked}");
    let alone = plan(&app, &token, "running", "2026-01-06").await;
    // Fuori dal periodo
    plan(&app, &token, "running", "2026-01-12").await;

    let (status, body) = calendar(&app, &token, "from=2026-01-05&to=2026-01-11").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["athlete_id"], athlete_id);
    assert_eq!(body["timezone"], "Europe/Rome");
    assert_eq!(body["from"], "2026-01-05");
    assert_eq!(body["to"], "2026-01-11");

    let planned = body["planned_workouts"].as_array().unwrap();
    assert_eq!(planned.len(), 2, "{body}");
    // Ordinati per data
    assert_eq!(planned[0]["id"], alone["id"]);
    assert!(planned[0]["activity"].is_null(), "{body}");
    assert_eq!(planned[1]["id"], linked["id"]);
    assert_eq!(planned[1]["activity"]["id"], run, "{body}");
    assert_eq!(planned[1]["activity"]["local_date"], "2026-01-10");

    // Solo la pedalata: la corsa è già collegata a un pianificato
    let unplanned = body["unplanned_activities"].as_array().unwrap();
    assert_eq!(unplanned.len(), 1, "{body}");
    assert_eq!(unplanned[0]["id"], ride);
    assert_eq!(unplanned[0]["sport"], "cycling");
    assert_eq!(unplanned[0]["local_date"], "2026-01-08");
}

#[sqlx::test]
async fn calendar_uses_athlete_timezone(pool: PgPool) {
    let app = common::test_app(pool.clone());
    let (athlete_id, token) = athlete(&app).await;

    // 23:30Z dell'11 gennaio = 00:30 del 12 a Roma
    let late = insert(&pool, athlete_id, "running", "2026-01-11T23:30:00Z", 1).await;

    let (status, body) = calendar(&app, &token, "from=2026-01-05&to=2026-01-11").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["unplanned_activities"].as_array().unwrap().is_empty(),
        "{body}"
    );

    let (status, body) = calendar(&app, &token, "from=2026-01-12&to=2026-01-12").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let unplanned = body["unplanned_activities"].as_array().unwrap();
    assert_eq!(unplanned.len(), 1, "{body}");
    assert_eq!(unplanned[0]["id"], late);
    assert_eq!(unplanned[0]["local_date"], "2026-01-12");
}

#[sqlx::test]
async fn coach_reads_athlete_calendar(pool: PgPool) {
    let app = common::test_app(pool.clone());
    let (athlete_id, athlete_token) = athlete(&app).await;
    let (_, coach_token) = app
        .register("coach@example.com", "allenatore", "coach")
        .await;
    let (_, stranger_token) = app
        .register("coach2@example.com", "estraneo", "coach")
        .await;

    let (status, body) = app
        .request(
            Method::POST,
            "/api/coach-links",
            Some(&athlete_token),
            Some(json!({ "coach": "allenatore" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = app
        .request(
            Method::POST,
            &format!("/api/coach-links/{}/accept", body["id"]),
            Some(&coach_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    plan(&app, &athlete_token, "running", "2026-01-06").await;

    let query = format!("from=2026-01-05&to=2026-01-11&athlete_id={athlete_id}");
    let (status, body) = calendar(&app, &coach_token, &query).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["athlete_id"], athlete_id);
    assert_eq!(body["planned_workouts"].as_array().unwrap().len(), 1);

    let (status, body) = calendar(&app, &stranger_token, &query).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "ATHLETE_ACCESS_DENIED", "{body}");
}

#[sqlx::test]
async fn calendar_validation(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;

    for query in [
        "from=2026-01-05",
        "to=2026-01-11",
        "from=2026-01-11&to=2026-01-05",
        // 63 giorni
        "from=2026-01-01&to=2026-03-04",
        "from=1800-01-01&to=1800-01-07",
        "from=2026-01-01&to=2300-01-07",
        "from=non-una-data&to=2026-01-07",
    ] {
        let (status, body) = calendar(&app, &token, query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {body}");
        assert_eq!(body["code"], "VALIDATION_FAILED", "{query}: {body}");
    }

    // 62 giorni: il massimo
    let (status, body) = calendar(&app, &token, "from=2026-01-01&to=2026-03-03").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test]
async fn calendar_requires_authentication(pool: PgPool) {
    let app = common::test_app(pool);
    let (status, body) = app
        .request(
            Method::GET,
            "/api/calendar?from=2026-01-05&to=2026-01-11",
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
}

#[sqlx::test]
async fn coach_sees_athlete_timezone_not_own(pool: PgPool) {
    let app = common::test_app(pool.clone());
    let (athlete_id, athlete_token) = athlete(&app).await;
    let (_, coach_token) = app
        .register("coach@example.com", "allenatore", "coach")
        .await;

    let (status, body) = app
        .request(
            Method::POST,
            "/api/coach-links",
            Some(&athlete_token),
            Some(json!({ "coach": "allenatore" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = app
        .request(
            Method::POST,
            &format!("/api/coach-links/{}/accept", body["id"]),
            Some(&coach_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Il coach ha un fuso diverso (a New York sarebbe ancora il 10 gennaio)
    let (status, body) = app
        .request(
            Method::PATCH,
            "/api/users/me",
            Some(&coach_token),
            Some(json!({"timezone": "America/New_York"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 23:30Z del 10 gennaio = 00:30 dell'11 a Roma (fuso dell'atleta)
    let id = insert(&pool, athlete_id, "running", "2026-01-10T23:30:00Z", 1).await;

    let query = format!("athlete_id={athlete_id}&from=2026-01-11&to=2026-01-11");
    let (status, body) = calendar(&app, &coach_token, &query).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["timezone"], "Europe/Rome", "{body}");
    let unplanned = body["unplanned_activities"].as_array().unwrap();
    assert_eq!(unplanned.len(), 1, "{body}");
    assert_eq!(unplanned[0]["id"], id);
    assert_eq!(unplanned[0]["local_date"], "2026-01-11");

    let query = format!("athlete_id={athlete_id}&from=2026-01-10&to=2026-01-10");
    let (status, body) = calendar(&app, &coach_token, &query).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["unplanned_activities"].as_array().unwrap().is_empty(),
        "{body}"
    );
}
