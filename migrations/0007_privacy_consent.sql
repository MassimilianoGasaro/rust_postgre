-- migrations/0007_privacy_consent.sql
-- Consensi privacy raccolti alla registrazione (GDPR): servizio e dati cardiaci.
-- Le colonne sono NULL per gli utenti registrati prima di questa migration: nessun consenso
-- registrato, quindi il client li fa riconfermare al primo accesso.

-- Momento in cui l'utente ha accettato l'informativa e il trattamento per erogare il servizio
ALTER TABLE users ADD COLUMN service_consent_at TIMESTAMPTZ;

-- Versione dell'informativa accettata (data di pubblicazione, es. '2026-12-04')
ALTER TABLE users ADD COLUMN privacy_policy_version TEXT;

-- Momento del consenso esplicito al trattamento dei dati cardiaci; NULL = nessun consenso
ALTER TABLE users ADD COLUMN hr_consent_at TIMESTAMPTZ;
