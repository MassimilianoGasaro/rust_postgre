//! privacy.rs — Costanti dell'informativa privacy

/// Versione corrente dell'informativa (data di pubblicazione).
/// Alla registrazione il client deve inviare esattamente questo valore,
/// altrimenti risponde `400 PRIVACY_POLICY_OUTDATED`.
pub const PRIVACY_POLICY_VERSION: &str = "2026-12-04";
