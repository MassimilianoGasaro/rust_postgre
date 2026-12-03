mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::TestApp;

/// Gli step di esempio della specifica: riscaldamento a tempo + 15 × (400 m + recupero 400 m).
fn spec_steps() -> Value {
    json!([
        {"kind":"step","type":"warmup","duration":{"type":"time","value":300},"target":{"type":"none"}},
        {"kind":"repeat","times":15,"steps":[
            {"kind":"step","type":"active","duration":{"type":"distance","value":400.0},"target":{"type":"pace","min":200,"max":210}},
            {"kind":"step","type":"recovery","duration":{"type":"distance","value":400.0},"target":{"type":"none"}}
        ]}
    ])
}

/// Step solo a tempo: 300 + 3600 + 300 secondi.
fn timed_steps() -> Value {
    json!([
        {"kind":"step","type":"warmup","duration":{"type":"time","value":300},"target":{"type":"none"}},
        {"kind":"step","type":"active","duration":{"type":"time","value":3600},"target":{"type":"none"}},
        {"kind":"step","type":"cooldown","duration":{"type":"time","value":300},"target":{"type":"none"}}
    ])
}

fn template_body(name: &str, steps: Value) -> Value {
    json!({ "sport": "running", "name": name, "steps": steps })
}

async fn create(app: &TestApp, token: &str, body: Value) -> (StatusCode, Value) {
    app.request(
        Method::POST,
        "/api/workout-templates",
        Some(token),
        Some(body),
    )
    .await
}

fn url(id: i64) -> String {
    format!("/api/workout-templates/{id}")
}

fn assert_not_found(status: StatusCode, body: &Value) {
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["code"], "WORKOUT_TEMPLATE_NOT_FOUND", "{body}");
}

#[sqlx::test]
async fn create_get_list_template(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;

    let (status, created) = create(&app, &token, template_body("15x400", spec_steps())).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_i64().unwrap();
    assert_eq!(created["sport"], "running");
    assert_eq!(created["name"], "15x400");
    assert!(created["planned_distance_m"].is_null());
    assert_eq!(created["steps"], spec_steps());
    assert!(created["created_at"].is_string());

    let (status, fetched) = app.request(Method::GET, &url(id), Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    assert_eq!(fetched, created);

    let (status, list) = app
        .request(Method::GET, "/api/workout-templates", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let items = list.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], id);
    assert_eq!(items[0]["name"], "15x400");
    assert!(items[0].get("steps").is_none());
    assert!(items[0].get("description").is_none());
}

#[sqlx::test]
async fn list_is_ordered_by_name(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;
    for name in ["Zeta", "Alfa", "Beta"] {
        let (status, body) = create(&app, &token, template_body(name, json!([]))).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let (_, list) = app
        .request(Method::GET, "/api/workout-templates", Some(&token), None)
        .await;
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Alfa", "Beta", "Zeta"]);
}

#[sqlx::test]
async fn computed_and_manual_totals(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;

    let (status, created) = create(&app, &token, template_body("Lungo", timed_steps())).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["planned_duration_s"], 4200);
    assert_eq!(created["duration_is_manual"], false);
    let id = created["id"].as_i64().unwrap();

    let mut body = template_body("Lungo", timed_steps());
    body["planned_duration_s"] = json!(3000);
    let (status, replaced) = app
        .request(Method::PUT, &url(id), Some(&token), Some(body))
        .await;
    assert_eq!(status, StatusCode::OK, "{replaced}");
    assert_eq!(replaced["planned_duration_s"], 3000);
    assert_eq!(replaced["duration_is_manual"], true);
}

#[sqlx::test]
async fn replace_and_delete(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;

    let (_, created) = create(&app, &token, template_body("Vecchio", spec_steps())).await;
    let id = created["id"].as_i64().unwrap();

    let (status, replaced) = app
        .request(
            Method::PUT,
            &url(id),
            Some(&token),
            Some(json!({
                "sport": "cycling",
                "name": "Nuovo",
                "description": "Solo tempo",
                "steps": timed_steps(),
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{replaced}");
    assert_eq!(replaced["id"], id);
    assert_eq!(replaced["sport"], "cycling");
    assert_eq!(replaced["name"], "Nuovo");
    assert_eq!(replaced["description"], "Solo tempo");
    assert_eq!(replaced["steps"], timed_steps());
    assert_eq!(replaced["created_at"], created["created_at"]);

    let (status, fetched) = app.request(Method::GET, &url(id), Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    assert_eq!(fetched, replaced);

    let (status, body) = app
        .request(Method::DELETE, &url(id), Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    let (status, body) = app.request(Method::GET, &url(id), Some(&token), None).await;
    assert_not_found(status, &body);
}

#[sqlx::test]
async fn templates_are_private(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, athlete) = app.register("a@example.com", "atleta", "athlete").await;
    let (_, coach) = app.register("c@example.com", "allenatore", "coach").await;
    let (_, other) = app.register("o@example.com", "altro", "athlete").await;

    // Il coach è collegato all'atleta: il modello resta comunque privato
    let (status, link) = app
        .request(
            Method::POST,
            "/api/coach-links",
            Some(&athlete),
            Some(json!({ "coach": "allenatore" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{link}");
    let (status, body) = app
        .request(
            Method::POST,
            &format!("/api/coach-links/{}/accept", link["id"]),
            Some(&coach),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, created) = create(&app, &athlete, template_body("Mio", spec_steps())).await;
    let id = created["id"].as_i64().unwrap();

    for token in [&coach, &other] {
        let (status, body) = app.request(Method::GET, &url(id), Some(token), None).await;
        assert_not_found(status, &body);
        let (status, body) = app
            .request(
                Method::PUT,
                &url(id),
                Some(token),
                Some(template_body("Rubato", json!([]))),
            )
            .await;
        assert_not_found(status, &body);
        let (status, body) = app
            .request(Method::DELETE, &url(id), Some(token), None)
            .await;
        assert_not_found(status, &body);

        let (status, list) = app
            .request(Method::GET, "/api/workout-templates", Some(token), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list, json!([]));
    }

    // Il modello dell'atleta è rimasto intatto
    let (status, fetched) = app
        .request(Method::GET, &url(id), Some(&athlete), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    assert_eq!(fetched["name"], "Mio");
}

#[sqlx::test]
async fn invalid_template_is_400(pool: PgPool) {
    let app = common::test_app(pool);
    let (_, token) = app.register("a@example.com", "atleta", "athlete").await;

    let step = json!({"kind":"step","type":"active","duration":{"type":"time","value":60},"target":{"type":"none"}});
    let bad_bodies = [
        json!({"sport":"rowing","name":"x","steps":[]}),
        json!({"sport":"running","name":"x","steps":[{"kind":"loop","times":2,"steps":[]}]}),
        json!({"sport":"running","name":"x","steps":[
            {"kind":"step","type":"active","duration":{"type":"calories","value":60},"target":{"type":"none"}}
        ]}),
        json!({"sport":"running","name":"x","steps":[
            {"kind":"repeat","times":2,"steps":[{"kind":"repeat","times":2,"steps":[step]}]}
        ]}),
    ];
    for body in bad_bodies {
        let (status, response) = create(&app, &token, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body} → {response}");
        assert_eq!(response["code"], "VALIDATION_FAILED", "{body} → {response}");
    }

    // Anche la sostituzione valida il contenuto
    let (_, created) = create(&app, &token, template_body("Ok", json!([]))).await;
    let id = created["id"].as_i64().unwrap();
    let (status, response) = app
        .request(
            Method::PUT,
            &url(id),
            Some(&token),
            Some(json!({"sport":"rowing","name":"x","steps":[]})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
    assert_eq!(response["code"], "VALIDATION_FAILED");
}

#[sqlx::test]
async fn requires_auth(pool: PgPool) {
    let app = common::test_app(pool);
    let (status, _) = app
        .request(Method::GET, "/api/workout-templates", None, None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
