//! email.rs — Invio delle email transazionali (es. reset della password)
//!
//! Tre modalità, scelte all'avvio:
//! - `Resend`: invio reale tramite l'API HTTP di Resend (serve `RESEND_API_KEY`);
//! - `Log`: nessun invio, il contenuto finisce nel log del server (sviluppo, o chiave assente);
//! - `Memory`: le email restano in una lista in memoria (test di integrazione).
//!
//! `send` non attende l'invio reale: la risposta HTTP non deve dipendere dai tempi (o dagli
//! errori) del servizio esterno, né rivelare con la sua durata se un'email è stata spedita.

use std::sync::{Arc, Mutex};

/// Un'email da inviare, con versione testuale e HTML.
#[derive(Debug, Clone)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: String,
}

/// Endpoint dell'API di Resend.
const RESEND_URL: &str = "https://api.resend.com/emails";

#[derive(Clone)]
pub enum Mailer {
    /// Scrive l'email nel log invece di inviarla.
    Log,
    /// Accumula le email in memoria (test).
    Memory(Arc<Mutex<Vec<Email>>>),
    /// Invio tramite Resend.
    Resend {
        client: reqwest::Client,
        api_key: String,
        /// Mittente, es. `vo2maxxy <noreply@vo2maxxy.com>` (dominio verificato su Resend).
        from: String,
    },
}

impl Mailer {
    /// `Resend` se c'è la chiave API, altrimenti `Log`.
    pub fn from_config(resend_api_key: Option<String>, from: String) -> Self {
        match resend_api_key {
            Some(api_key) => Mailer::Resend {
                client: reqwest::Client::new(),
                api_key,
                from,
            },
            None => Mailer::Log,
        }
    }

    /// Accoda l'invio dell'email. Gli errori di invio finiscono nel log.
    pub fn send(&self, email: Email) {
        match self {
            Mailer::Log => {
                tracing::warn!(
                    to = %email.to,
                    subject = %email.subject,
                    "RESEND_API_KEY non impostata: email non inviata, contenuto:\n{}",
                    email.text
                );
            }
            Mailer::Memory(outbox) => {
                outbox.lock().expect("outbox avvelenata").push(email);
            }
            Mailer::Resend {
                client,
                api_key,
                from,
            } => {
                let request =
                    client
                        .post(RESEND_URL)
                        .bearer_auth(api_key)
                        .json(&serde_json::json!({
                            "from": from,
                            "to": [email.to],
                            "subject": email.subject,
                            "text": email.text,
                            "html": email.html,
                        }));
                tokio::spawn(async move {
                    match request.send().await {
                        Ok(response) if response.status().is_success() => {
                            tracing::info!(subject = %email.subject, "Email inviata");
                        }
                        Ok(response) => {
                            let status = response.status();
                            let body = response.text().await.unwrap_or_default();
                            tracing::error!(%status, %body, "Invio email rifiutato da Resend");
                        }
                        Err(e) => tracing::error!(error = %e, "Invio email fallito"),
                    }
                });
            }
        }
    }
}
