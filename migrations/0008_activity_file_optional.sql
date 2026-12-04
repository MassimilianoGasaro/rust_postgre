-- migrations/0008_activity_file_optional.sql
-- Il file originale di un'attività è opzionale: senza il consenso ai dati cardiaci
-- il file (FIT/GPX/TCX, che può contenere la frequenza cardiaca) non viene conservato.
-- `file_format` resta NOT NULL: il formato non contiene dati cardiaci.

ALTER TABLE activities ALTER COLUMN file_path DROP NOT NULL;
