//! tests/common/mod.rs — Harness condiviso per i test di integrazione
//!
//! Costruisce il Router reale con un pool fornito da `#[sqlx::test]`
//! (database isolato per ogni test, migration già applicate) e permette
//! di inviare richieste senza aprire socket (tramite `tower::ServiceExt::oneshot`).

#![allow(dead_code)] // ogni file di test usa solo una parte degli helper

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use rust_postgre::email::{Email, Mailer};
use rust_postgre::privacy::PRIVACY_POLICY_VERSION;
use rust_postgre::{AppState, build_router};
use sqlx::PgPool;
use tokio::sync::Semaphore;
use tower::ServiceExt;

/// Segreto JWT fisso, usato solo nei test.
pub const TEST_JWT_SECRET: &str = "test-secret-test-secret-test-secret-0123";

/// Boundary fisso dei corpi multipart costruiti nei test.
const MULTIPART_BOUNDARY: &str = "----rust-postgre-test-boundary";

/// Indirizzo del client usato nei link delle email di test.
pub const TEST_APP_BASE_URL: &str = "http://app.test";

/// Password usata da `TestApp::register`.
pub const TEST_PASSWORD: &str = "password123";

/// Applicazione di test: router + risorse che devono restare vive per tutto il test.
pub struct TestApp {
    pub router: Router,
    /// Directory upload temporanea — viene eliminata al drop di `TestApp`.
    pub upload_dir: tempfile::TempDir,
    pub pool: PgPool,
    /// Email "inviate" dall'app (nessun invio reale).
    pub outbox: Arc<Mutex<Vec<Email>>>,
}

/// Import elaborati in parallelo nell'app di test (come il default di `MAX_CONCURRENT_IMPORTS`).
pub const TEST_IMPORT_PERMITS: usize = 2;

/// Costruisce l'app di test sul pool indicato.
pub fn test_app(pool: PgPool) -> TestApp {
    test_app_with_import_permits(pool, TEST_IMPORT_PERMITS)
}

/// Come `test_app`, con `permits` import elaborabili in parallelo
/// (0 → gli import restano `processing` in attesa di un permesso).
pub fn test_app_with_import_permits(pool: PgPool, permits: usize) -> TestApp {
    let upload_dir = tempfile::tempdir().expect("impossibile creare la directory temporanea");
    let outbox = Arc::new(Mutex::new(Vec::new()));

    let state = AppState {
        pool: pool.clone(),
        jwt_secret: TEST_JWT_SECRET.to_string(),
        jwt_expiration_hours: 1,
        upload_dir: upload_dir.path().to_path_buf(),
        max_upload_bytes: 10 * 1024 * 1024,
        // Sopra il limite di default di axum (2 MiB): i test di upload lo superano
        max_file_bytes: 8 * 1024 * 1024,
        cors_origin: None,
        import_permits: Arc::new(Semaphore::new(permits)),
        mailer: Mailer::Memory(outbox.clone()),
        app_base_url: TEST_APP_BASE_URL.to_string(),
    };

    TestApp {
        router: build_router(state),
        upload_dir,
        pool,
        outbox,
    }
}

impl TestApp {
    /// Invia una richiesta JSON al router.
    ///
    /// Ritorna lo status e il corpo JSON; se il corpo è vuoto → `Value::Null`.
    pub async fn request(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, serde_json::Value) {
        let mut builder = Request::builder().method(method).uri(uri);

        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }

        let request = match body {
            Some(json) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string())),
            None => builder.body(Body::empty()),
        }
        .expect("richiesta di test non valida");

        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("il router è infallibile");

        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("lettura del corpo fallita")
            .to_bytes();

        let value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).expect("il corpo non è JSON valido")
        };

        (status, value)
    }

    /// Registra un utente con `TEST_PASSWORD` (con consenso ai dati cardiaci) e ritorna
    /// `(id, token)`.
    pub async fn register(&self, email: &str, username: &str, role: &str) -> (i64, String) {
        self.register_with_consent(email, username, role, true)
            .await
    }

    /// Come `register`, ma senza il consenso ai dati cardiaci.
    pub async fn register_without_hr_consent(
        &self,
        email: &str,
        username: &str,
        role: &str,
    ) -> (i64, String) {
        self.register_with_consent(email, username, role, false)
            .await
    }

    async fn register_with_consent(
        &self,
        email: &str,
        username: &str,
        role: &str,
        hr_consent: bool,
    ) -> (i64, String) {
        let (status, body) = self
            .request(
                Method::POST,
                "/api/auth/register",
                None,
                Some(serde_json::json!({
                    "email": email,
                    "username": username,
                    "password": TEST_PASSWORD,
                    "role": role,
                    "service_consent": true,
                    "hr_consent": hr_consent,
                    "privacy_policy_version": PRIVACY_POLICY_VERSION,
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "registrazione fallita: {body}");

        let id = body["user"]["id"].as_i64().expect("id utente mancante");
        let token = body["token"].as_str().expect("token mancante").to_string();
        (id, token)
    }

    /// `POST /api/imports` con un campo multipart `files` per ogni elemento
    /// `(nome file, contenuto)`; ritorna status e corpo JSON.
    pub async fn upload(
        &self,
        token: &str,
        files: &[(&str, Vec<u8>)],
    ) -> (StatusCode, serde_json::Value) {
        let parts: Vec<(&str, &str, &[u8])> = files
            .iter()
            .map(|(name, bytes)| ("files", *name, bytes.as_slice()))
            .collect();
        self.upload_fields(token, &parts).await
    }

    /// Come `upload`, ma con nomi di campo arbitrari: `(campo, nome file, contenuto)`.
    pub async fn upload_fields(
        &self,
        token: &str,
        fields: &[(&str, &str, &[u8])],
    ) -> (StatusCode, serde_json::Value) {
        let mut body = Vec::new();
        for (field, filename, bytes) in fields {
            body.extend_from_slice(
                format!(
                    "--{MULTIPART_BOUNDARY}\r\nContent-Disposition: form-data; name=\"{field}\"; \
                     filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}--\r\n").as_bytes());

        let request = Request::builder()
            .method(Method::POST)
            .uri("/api/imports")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={MULTIPART_BOUNDARY}"),
            )
            .body(Body::from(body))
            .expect("richiesta di test non valida");

        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("il router è infallibile");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("lettura del corpo fallita")
            .to_bytes();
        let value = serde_json::from_slice(&bytes).expect("il corpo non è JSON valido");
        (status, value)
    }

    /// Attende la fine dell'import (poll ogni 50 ms, max 10 s) e ne ritorna il dettaglio.
    ///
    /// Panica se l'import non arriva a `completed` entro il tempo massimo.
    pub async fn wait_import(&self, token: &str, id: i64) -> serde_json::Value {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let (status, body) = self
                .request(
                    Method::GET,
                    &format!("/api/imports/{id}"),
                    Some(token),
                    None,
                )
                .await;
            assert_eq!(status, StatusCode::OK, "lettura import fallita: {body}");
            if body["status"] == "completed" {
                return body;
            }
            if body["status"] != "processing" || std::time::Instant::now() >= deadline {
                panic!("import {id} non completato: {body}");
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}
