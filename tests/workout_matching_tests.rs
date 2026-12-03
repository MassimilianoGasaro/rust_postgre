mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::TestApp;

const RUN_GPX: &[u8] = include_bytes!("fixtures/run.gpx");

/// Crea un atleta; ritorna `(id, token)`.
async fn athlete(app: &TestApp) -> (i64, String) {
    app.register("atleta@example.com", "atleta", "athlete")
        .await
}

/// Crea un coach e lo collega (link `active`) all'atleta; ritorna `(id, token)` del coach.
async fn linked_coach(app: &TestApp, athlete_token: &str) -> (i64, String) {
    let (coach_id, coach_token) = app
        .register("coach@example.com", "allenatore", "coach")
        .await;
    let (status, body) = app
        .request(
            Method::POST,
            "/api/coach-links",
            Some(athlete_token),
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
    (coach_id, coach_token)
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

/// Importa `run.gpx` (corsa del 2026-01-10 alle 07:00Z) e ritorna l'id dell'attività.
async fn import_run(app: &TestApp, token: &str) -> i64 {
    let (status, body) = app.upload(token, &[("run.gpx", RUN_GPX.to_vec())]).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let result = app.wait_import(token, body["id"].as_i64().unwrap()).await;
    result["items"][0]["activity_id"]
        .as_i64()
        .expect("attività non importata")
}

/// Pianifica un allenamento da zero; ritorna il corpo della risposta (201).
async fn plan(
    app: &TestApp,
    token: &str,
    athlete_id: Option<i64>,
    sport: &str,
    date: &str,
) -> Value {
    let mut body = json!({"date": date, "sport": sport, "name": "Allenamento"});
    if let Some(id) = athlete_id {
        body["athlete_id"] = json!(id);
    }
    let (status, body) = app
        .request(
            Method::POST,
            "/api/planned-workouts",
            Some(token),
            Some(body),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

fn url(id: &Value) -> String {
    format!("/api/planned-workouts/{}", id.as_i64().unwrap())
}

async fn get(app: &TestApp, token: &str, planned: &Value) -> Value {
    let (status, body) = app
        .request(Method::GET, &url(&planned["id"]), Some(token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn move_to(app: &TestApp, token: &str, planned: &Value, date: &str) -> Value {
    let (status, body) = app
        .request(
            Method::PATCH,
            &url(&planned["id"]),
            Some(token),
            Some(json!({ "date": date })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn link(
    app: &TestApp,
    token: &str,
    planned: &Value,
    activity_id: i64,
) -> (StatusCode, Value) {
    app.request(
        Method::PUT,
        &format!("{}/activity", url(&planned["id"])),
        Some(token),
        Some(json!({ "activity_id": activity_id })),
    )
    .await
}

#[sqlx::test]
async fn import_links_same_day_same_sport(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;
    let planned = plan(&app, &token, None, "running", "2026-01-10").await;
    assert!(planned["activity"].is_null());

    let activity_id = import_run(&app, &token).await;

    let body = get(&app, &token, &planned).await;
    assert_eq!(body["activity"]["id"], activity_id, "{body}");
    assert_eq!(body["activity"]["local_date"], "2026-01-10");
    assert_eq!(body["activity"]["sport"], "running");
    assert_eq!(body["activity"]["start_time"], "2026-01-10T07:00:00Z");
    assert!(body["activity"]["elapsed_s"].as_i64().unwrap() > 0);
}

#[sqlx::test]
async fn import_ignores_other_sport_and_day(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;
    let cycling = plan(&app, &token, None, "cycling", "2026-01-10").await;
    let next_day = plan(&app, &token, None, "running", "2026-01-11").await;

    import_run(&app, &token).await;

    assert!(get(&app, &token, &cycling).await["activity"].is_null());
    assert!(get(&app, &token, &next_day).await["activity"].is_null());
}

#[sqlx::test]
async fn first_unlinked_planned_wins(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;
    let first = plan(&app, &token, None, "running", "2026-01-10").await;
    let second = plan(&app, &token, None, "running", "2026-01-10").await;

    let activity_id = import_run(&app, &token).await;

    assert_eq!(
        get(&app, &token, &first).await["activity"]["id"],
        activity_id
    );
    assert!(get(&app, &token, &second).await["activity"].is_null());
}

#[sqlx::test]
async fn create_links_existing_activity(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let activity_id = insert(&app.pool, id, "running", "2026-01-10T07:00:00Z", 1).await;

    let first = plan(&app, &token, None, "running", "2026-01-10").await;
    assert_eq!(first["activity"]["id"], activity_id, "{first}");
    assert_eq!(first["activity"]["local_date"], "2026-01-10");

    // L'attività è già presa dal primo
    let second = plan(&app, &token, None, "running", "2026-01-10").await;
    assert!(second["activity"].is_null(), "{second}");
}

#[sqlx::test]
async fn midnight_uses_athlete_timezone(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    // 2026-01-11 00:30 a Roma (fuso di default)
    let activity_id = insert(&app.pool, id, "running", "2026-01-10T23:30:00Z", 1).await;

    let same_utc_day = plan(&app, &token, None, "running", "2026-01-10").await;
    assert!(same_utc_day["activity"].is_null(), "{same_utc_day}");

    let local_day = plan(&app, &token, None, "running", "2026-01-11").await;
    assert_eq!(local_day["activity"]["id"], activity_id, "{local_day}");
    assert_eq!(local_day["activity"]["local_date"], "2026-01-11");
}

#[sqlx::test]
async fn move_drops_link_and_relinks(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let first_run = insert(&app.pool, id, "running", "2026-01-10T07:00:00Z", 1).await;
    let other_run = insert(&app.pool, id, "running", "2026-01-12T07:00:00Z", 2).await;

    let planned = plan(&app, &token, None, "running", "2026-01-10").await;
    assert_eq!(planned["activity"]["id"], first_run);

    let moved = move_to(&app, &token, &planned, "2026-01-12").await;
    assert_eq!(moved["activity"]["id"], other_run, "{moved}");

    let moved = move_to(&app, &token, &planned, "2026-01-13").await;
    assert!(moved["activity"].is_null(), "{moved}");
    assert!(get(&app, &token, &planned).await["activity"].is_null());
}

#[sqlx::test]
async fn move_to_same_date_keeps_link(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let run = insert(&app.pool, id, "running", "2026-01-10T07:00:00Z", 1).await;
    let planned = plan(&app, &token, None, "running", "2026-01-10").await;
    assert_eq!(planned["activity"]["id"], run);

    let moved = move_to(&app, &token, &planned, "2026-01-10").await;
    assert_eq!(moved["activity"]["id"], run, "{moved}");
}

#[sqlx::test]
async fn manual_link_moves_activity(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let run = insert(&app.pool, id, "running", "2026-01-10T07:00:00Z", 1).await;
    let a = plan(&app, &token, None, "running", "2026-01-10").await;
    assert_eq!(a["activity"]["id"], run);
    let b = plan(&app, &token, None, "cycling", "2026-01-10").await;
    assert!(b["activity"].is_null());

    let (status, body) = link(&app, &token, &b, run).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], b["id"]);
    assert_eq!(body["activity"]["id"], run);

    assert_eq!(get(&app, &token, &b).await["activity"]["id"], run);
    assert!(get(&app, &token, &a).await["activity"].is_null());
}

#[sqlx::test]
async fn manual_link_rejects_other_day_and_foreign_activity(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let planned = plan(&app, &token, None, "running", "2026-01-10").await;

    let next_day = insert(&app.pool, id, "running", "2026-01-11T07:00:00Z", 1).await;
    let (status, body) = link(&app, &token, &planned, next_day).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "VALIDATION_FAILED", "{body}");

    let (other_id, _) = app.register("b@example.com", "atleta-b", "athlete").await;
    let foreign = insert(&app.pool, other_id, "running", "2026-01-10T07:00:00Z", 2).await;
    let (status, body) = link(&app, &token, &planned, foreign).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "ACTIVITY_NOT_FOUND", "{body}");

    let (status, body) = link(&app, &token, &planned, 999_999).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "ACTIVITY_NOT_FOUND", "{body}");

    assert!(get(&app, &token, &planned).await["activity"].is_null());
}

#[sqlx::test]
async fn unlink(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let run = insert(&app.pool, id, "running", "2026-01-10T07:00:00Z", 1).await;
    let planned = plan(&app, &token, None, "running", "2026-01-10").await;
    assert_eq!(planned["activity"]["id"], run);

    let (status, body) = app
        .request(
            Method::DELETE,
            &format!("{}/activity", url(&planned["id"])),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(get(&app, &token, &planned).await["activity"].is_null());

    // Un estraneo riceve 404
    let (_, other) = app.register("b@example.com", "atleta-b", "athlete").await;
    let (status, body) = app
        .request(
            Method::DELETE,
            &format!("{}/activity", url(&planned["id"])),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "PLANNED_WORKOUT_NOT_FOUND", "{body}");
}

#[sqlx::test]
async fn coach_can_link_for_athlete(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let (_, coach_token) = linked_coach(&app, &token).await;
    let planned = plan(&app, &coach_token, Some(id), "cycling", "2026-01-10").await;
    let run = insert(&app.pool, id, "running", "2026-01-10T07:00:00Z", 1).await;

    let (status, body) = link(&app, &coach_token, &planned, run).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["activity"]["id"], run);
    assert_eq!(body["activity"]["local_date"], "2026-01-10");
}

#[sqlx::test]
async fn deleting_activity_keeps_planned(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let run = insert(&app.pool, id, "running", "2026-01-10T07:00:00Z", 1).await;
    let planned = plan(&app, &token, None, "running", "2026-01-10").await;
    assert_eq!(planned["activity"]["id"], run);

    let (status, body) = app
        .request(
            Method::DELETE,
            &format!("/api/activities/{run}"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    let body = get(&app, &token, &planned).await;
    assert!(body["activity"].is_null(), "{body}");
}

#[sqlx::test]
async fn replace_keeps_link_and_returns_activity(pool: PgPool) {
    let app = common::test_app(pool);
    let (id, token) = athlete(&app).await;
    let run = insert(&app.pool, id, "running", "2026-01-10T07:00:00Z", 1).await;
    let planned = plan(&app, &token, None, "running", "2026-01-10").await;

    let (status, body) = app
        .request(
            Method::PUT,
            &url(&planned["id"]),
            Some(&token),
            Some(json!({"sport":"cycling","name":"Bici"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["activity"]["id"], run, "{body}");
}
