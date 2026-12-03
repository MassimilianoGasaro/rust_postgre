mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::TestApp;

fn steps() -> Value {
    json!([
        {"kind":"step","type":"warmup","duration":{"type":"time","value":600},"target":{"type":"none"}},
        {"kind":"step","type":"active","duration":{"type":"time","value":3000},"target":{"type":"none"}}
    ])
}

/// Crea un atleta; ritorna `(id, token)`.
async fn athlete(app: &TestApp) -> (i64, String) {
    app.register("atleta@example.com", "atleta", "athlete")
        .await
}

/// Crea un coach e lo collega (link `active`) all'atleta; ritorna `(coach_id, token, link_id)`.
async fn linked_coach(app: &TestApp, athlete_token: &str) -> (i64, String, i64) {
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
    let link_id = body["id"].as_i64().unwrap();
    let (status, body) = app
        .request(
            Method::POST,
            &format!("/api/coach-links/{link_id}/accept"),
            Some(&coach_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    (coach_id, coach_token, link_id)
}

async fn create(app: &TestApp, token: &str, body: Value) -> (StatusCode, Value) {
    app.request(
        Method::POST,
        "/api/planned-workouts",
        Some(token),
        Some(body),
    )
    .await
}

async fn create_template(app: &TestApp, token: &str) -> i64 {
    let (status, body) = app
        .request(
            Method::POST,
            "/api/workout-templates",
            Some(token),
            Some(json!({"sport":"running","name":"Modello","description":"desc","steps":steps()})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_i64().unwrap()
}

fn url(id: i64) -> String {
    format!("/api/planned-workouts/{id}")
}

fn assert_not_found(status: StatusCode, body: &Value) {
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "PLANNED_WORKOUT_NOT_FOUND", "{body}");
}

#[sqlx::test]
async fn athlete_creates_from_scratch(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, token) = athlete(&app).await;

    let (status, body) = create(
        &app,
        &token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo","steps":steps()}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["athlete_id"], athlete_id);
    assert_eq!(body["created_by"], athlete_id);
    assert_eq!(body["date"], "2026-12-07");
    assert_eq!(body["name"], "Lungo");
    assert_eq!(body["planned_duration_s"], 3600);
    assert_eq!(body["duration_is_manual"], false);
    assert!(body["activity"].is_null(), "{body}");
}

#[sqlx::test]
async fn coach_creates_for_athlete_from_template(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, athlete_token) = athlete(&app).await;
    let (coach_id, coach_token, _) = linked_coach(&app, &athlete_token).await;
    let template_id = create_template(&app, &coach_token).await;

    let (status, body) = create(
        &app,
        &coach_token,
        json!({"athlete_id":athlete_id,"date":"2026-12-07","template_id":template_id}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["athlete_id"], athlete_id);
    assert_eq!(body["created_by"], coach_id);
    assert_eq!(body["name"], "Modello");
    assert_eq!(body["description"], "desc");
    assert_eq!(body["steps"], steps());

    let id = body["id"].as_i64().unwrap();
    let (status, got) = app
        .request(Method::GET, &url(id), Some(&athlete_token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["name"], "Modello");
    assert_eq!(got["created_by"], coach_id);
}

#[sqlx::test]
async fn template_copy_is_independent(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, athlete_token) = athlete(&app).await;
    let (_, coach_token, _) = linked_coach(&app, &athlete_token).await;
    let template_id = create_template(&app, &coach_token).await;
    let (_, planned) = create(
        &app,
        &coach_token,
        json!({"athlete_id":athlete_id,"date":"2026-12-07","template_id":template_id}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();

    // Il coach modifica il modello: il pianificato non cambia
    let tpl_url = format!("/api/workout-templates/{template_id}");
    let (status, _) = app
        .request(
            Method::PUT,
            &tpl_url,
            Some(&coach_token),
            Some(json!({"sport":"cycling","name":"Cambiato","steps":[]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, got) = app
        .request(Method::GET, &url(id), Some(&coach_token), None)
        .await;
    assert_eq!(got["name"], "Modello");
    assert_eq!(got["sport"], "running");
    assert_eq!(got["steps"], steps());

    // ...e poi lo elimina: il pianificato resta
    let (status, _) = app
        .request(Method::DELETE, &tpl_url, Some(&coach_token), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, got) = app
        .request(Method::GET, &url(id), Some(&coach_token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["name"], "Modello");

    // PUT sul pianificato non tocca il modello
    let template_id = create_template(&app, &coach_token).await;
    let (status, _) = app
        .request(
            Method::PUT,
            &url(id),
            Some(&coach_token),
            Some(json!({"sport":"swimming","name":"Nuovo","steps":[]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, tpl) = app
        .request(
            Method::GET,
            &format!("/api/workout-templates/{template_id}"),
            Some(&coach_token),
            None,
        )
        .await;
    assert_eq!(tpl["name"], "Modello");
}

#[sqlx::test]
async fn template_of_someone_else_is_404(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, athlete_token) = athlete(&app).await;
    let (_, coach_token, _) = linked_coach(&app, &athlete_token).await;
    let template_id = create_template(&app, &coach_token).await;

    let (status, body) = create(
        &app,
        &athlete_token,
        json!({"date":"2026-12-07","template_id":template_id}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "WORKOUT_TEMPLATE_NOT_FOUND");
}

#[sqlx::test]
async fn template_and_content_together_is_400(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;
    let template_id = create_template(&app, &token).await;

    for extra in [
        json!({"name":"X"}),
        json!({"sport":"running"}),
        json!({"description":"x"}),
        json!({"steps":[]}),
        json!({"planned_duration_s":60}),
        json!({"planned_distance_m":100.0}),
    ] {
        let mut body = json!({"date":"2026-12-07","template_id":template_id});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let (status, resp) = create(&app, &token, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{resp}");
        assert_eq!(resp["code"], "VALIDATION_FAILED");
    }
}

#[sqlx::test]
async fn missing_name_without_template_is_400(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;

    for body in [
        json!({"date":"2026-12-07","sport":"running"}),
        json!({"date":"2026-12-07","name":"Lungo"}),
        json!({"date":"2026-12-07"}),
    ] {
        let (status, resp) = create(&app, &token, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{resp}");
        assert_eq!(resp["code"], "VALIDATION_FAILED");
    }
}

#[sqlx::test]
async fn date_year_out_of_range_is_400(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;

    let (status, resp) = create(
        &app,
        &token,
        json!({"date":"1800-01-01","sport":"running","name":"Lungo"}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{resp}");
    assert_eq!(resp["code"], "VALIDATION_FAILED");

    let (_, planned) = create(
        &app,
        &token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let (status, resp) = app
        .request(
            Method::PATCH,
            &url(planned["id"].as_i64().unwrap()),
            Some(&token),
            Some(json!({"date":"1800-01-01"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{resp}");
    assert_eq!(resp["code"], "VALIDATION_FAILED");
}

#[sqlx::test]
async fn move_changes_date(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;
    let (_, planned) = create(
        &app,
        &token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();

    let (status, body) = app
        .request(
            Method::PATCH,
            &url(id),
            Some(&token),
            Some(json!({"date":"2026-12-09"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["date"], "2026-12-09");
    assert_eq!(body["name"], "Lungo");
}

#[sqlx::test]
async fn move_clears_link_only_when_date_changes(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, token) = athlete(&app).await;
    let (_, planned) = create(
        &app,
        &token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();
    let activity_id: i64 = sqlx::query_scalar(
        "INSERT INTO activities (user_id, sport, sport_raw, start_time, elapsed_s,
                                 file_format, file_path, file_sha256)
         VALUES ($1, 'running', 'running', '2026-12-07T07:00:00Z'::timestamptz, 600,
                 'gpx', 'x/1.gpx', 'sha-1')
         RETURNING id",
    )
    .bind(athlete_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE planned_workouts SET activity_id = $1 WHERE id = $2")
        .bind(activity_id)
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();

    async fn linked(pool: &PgPool, id: i64) -> Option<i64> {
        sqlx::query_scalar("SELECT activity_id FROM planned_workouts WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    // Stessa data: il collegamento resta
    let (status, _) = app
        .request(
            Method::PATCH,
            &url(id),
            Some(&token),
            Some(json!({"date":"2026-12-07"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(linked(&app.pool, id).await, Some(activity_id));

    // Data diversa: il collegamento si scioglie
    let (status, _) = app
        .request(
            Method::PATCH,
            &url(id),
            Some(&token),
            Some(json!({"date":"2026-12-08"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(linked(&app.pool, id).await, None);
}

#[sqlx::test]
async fn stranger_gets_404_or_403(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, token) = athlete(&app).await;
    let (_, planned) = create(
        &app,
        &token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();
    let (_, other_token) = app.register("altro@example.com", "altro", "athlete").await;

    for (method, body) in [
        (Method::GET, None),
        (
            Method::PUT,
            Some(json!({"sport":"running","name":"X","steps":[]})),
        ),
        (Method::PATCH, Some(json!({"date":"2026-12-09"}))),
        (Method::DELETE, None),
    ] {
        let (status, resp) = app
            .request(method, &url(id), Some(&other_token), body)
            .await;
        assert_not_found(status, &resp);
    }

    // Inesistente: stesso errore
    let (status, resp) = app
        .request(Method::GET, &url(999_999), Some(&other_token), None)
        .await;
    assert_not_found(status, &resp);

    // Il pianificato è intatto
    let (status, got) = app.request(Method::GET, &url(id), Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["name"], "Lungo");
    assert_eq!(got["date"], "2026-12-07");

    // Pianificare sul calendario altrui: 403
    let (status, resp) = create(
        &app,
        &other_token,
        json!({"athlete_id":athlete_id,"date":"2026-12-07","sport":"running","name":"X"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{resp}");
    assert_eq!(resp["code"], "ATHLETE_ACCESS_DENIED");
}

#[sqlx::test]
async fn revoked_coach_loses_access_but_workouts_stay(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, athlete_token) = athlete(&app).await;
    let (coach_id, coach_token, link_id) = linked_coach(&app, &athlete_token).await;
    let (_, planned) = create(
        &app,
        &coach_token,
        json!({"athlete_id":athlete_id,"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();

    let (status, body) = app
        .request(
            Method::POST,
            &format!("/api/coach-links/{link_id}/revoke"),
            Some(&athlete_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = app
        .request(Method::GET, &url(id), Some(&coach_token), None)
        .await;
    assert_not_found(status, &body);

    let (status, body) = app
        .request(Method::GET, &url(id), Some(&athlete_token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created_by"], coach_id);
}

#[sqlx::test]
async fn delete_planned_workout(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;
    let (_, planned) = create(
        &app,
        &token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();

    let (status, _) = app
        .request(Method::DELETE, &url(id), Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = app.request(Method::GET, &url(id), Some(&token), None).await;
    assert_not_found(status, &body);
}

#[sqlx::test]
async fn replace_changes_content_not_date(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = athlete(&app).await;
    let (_, planned) = create(
        &app,
        &token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();

    let (status, body) = app
        .request(
            Method::PUT,
            &url(id),
            Some(&token),
            Some(json!({"sport":"cycling","name":"Giro","steps":steps()})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["sport"], "cycling");
    assert_eq!(body["name"], "Giro");
    assert_eq!(body["date"], "2026-12-07");
    assert_eq!(body["planned_duration_s"], 3600);

    let (status, body) = app
        .request(
            Method::PUT,
            &url(id),
            Some(&token),
            Some(json!({"sport":"cycling","name":"  ","steps":[]})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[sqlx::test]
async fn linked_coach_can_put_patch_delete(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, athlete_token) = athlete(&app).await;
    let (_, coach_token, _) = linked_coach(&app, &athlete_token).await;
    let (status, planned) = create(
        &app,
        &coach_token,
        json!({"athlete_id":athlete_id,"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{planned}");
    let id = planned["id"].as_i64().unwrap();

    // PUT: il coach sostituisce il contenuto, l'atleta lo vede
    let (status, body) = app
        .request(
            Method::PUT,
            &url(id),
            Some(&coach_token),
            Some(json!({"sport":"cycling","name":"Giro","steps":steps()})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, got) = app
        .request(Method::GET, &url(id), Some(&athlete_token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["name"], "Giro");
    assert_eq!(got["sport"], "cycling");

    // PATCH: il coach sposta la data, l'atleta la vede
    let (status, body) = app
        .request(
            Method::PATCH,
            &url(id),
            Some(&coach_token),
            Some(json!({"date":"2026-12-09"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, got) = app
        .request(Method::GET, &url(id), Some(&athlete_token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["date"], "2026-12-09");

    // DELETE: il coach elimina, l'atleta non lo trova più
    let (status, _) = app
        .request(Method::DELETE, &url(id), Some(&coach_token), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = app
        .request(Method::GET, &url(id), Some(&athlete_token), None)
        .await;
    assert_not_found(status, &body);
}

/// Richieste mutanti di un coach senza accesso: POST con `athlete_id` 403, il resto 404.
async fn assert_coach_without_access(app: &TestApp, athlete_id: i64, coach_token: &str, id: i64) {
    let (status, resp) = create(
        app,
        coach_token,
        json!({"athlete_id":athlete_id,"date":"2026-12-07","sport":"running","name":"X"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{resp}");
    assert_eq!(resp["code"], "ATHLETE_ACCESS_DENIED", "{resp}");

    for (method, body) in [
        (Method::GET, None),
        (
            Method::PUT,
            Some(json!({"sport":"running","name":"X","steps":[]})),
        ),
        (Method::PATCH, Some(json!({"date":"2026-12-09"}))),
        (Method::DELETE, None),
    ] {
        let (status, resp) = app.request(method, &url(id), Some(coach_token), body).await;
        assert_not_found(status, &resp);
    }
}

#[sqlx::test]
async fn coach_without_link_is_denied(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, athlete_token) = athlete(&app).await;
    let (_, coach_token) = app
        .register("coach@example.com", "allenatore", "coach")
        .await;
    let (_, planned) = create(
        &app,
        &athlete_token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();

    assert_coach_without_access(&app, athlete_id, &coach_token, id).await;

    // Il pianificato è intatto
    let (status, got) = app
        .request(Method::GET, &url(id), Some(&athlete_token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["name"], "Lungo");
    assert_eq!(got["date"], "2026-12-07");
}

#[sqlx::test]
async fn revoked_coach_cannot_mutate(pool: PgPool) {
    let app = common::test_app(pool);
    let (athlete_id, athlete_token) = athlete(&app).await;
    let (_, coach_token, link_id) = linked_coach(&app, &athlete_token).await;
    let (_, planned) = create(
        &app,
        &athlete_token,
        json!({"date":"2026-12-07","sport":"running","name":"Lungo"}),
    )
    .await;
    let id = planned["id"].as_i64().unwrap();

    let (status, body) = app
        .request(
            Method::POST,
            &format!("/api/coach-links/{link_id}/revoke"),
            Some(&athlete_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    assert_coach_without_access(&app, athlete_id, &coach_token, id).await;

    let (status, got) = app
        .request(Method::GET, &url(id), Some(&athlete_token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    assert_eq!(got["name"], "Lungo");
    assert_eq!(got["date"], "2026-12-07");
}
