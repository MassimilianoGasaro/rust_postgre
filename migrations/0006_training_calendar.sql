-- migrations/0006_training_calendar.sql
-- Calendario degli allenamenti: libreria di modelli personali e allenamenti pianificati.

-- Libreria personale di modelli di allenamento. Gli step sono una lista JSON di elementi
-- (step singoli o blocchi di ripetizioni), validata dall'applicazione.
CREATE TABLE workout_templates (
    id                 BIGSERIAL        PRIMARY KEY,
    owner_id           BIGINT           NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    sport              TEXT             NOT NULL,
    name               TEXT             NOT NULL,
    description        TEXT,
    steps              JSONB            NOT NULL DEFAULT '[]',
    -- Durata/distanza totali: calcolate dagli step o inserite a mano (`*_is_manual`)
    planned_duration_s INTEGER,
    duration_is_manual BOOLEAN          NOT NULL DEFAULT FALSE,
    planned_distance_m DOUBLE PRECISION,
    distance_is_manual BOOLEAN          NOT NULL DEFAULT FALSE,
    created_at         TIMESTAMPTZ      NOT NULL DEFAULT NOW(),
    updated_at         TIMESTAMPTZ      NOT NULL DEFAULT NOW()
);

CREATE INDEX workout_templates_owner_idx ON workout_templates(owner_id);

-- Allenamenti pianificati sul calendario di un atleta (dall'atleta stesso o dal suo coach).
-- Il contenuto è una copia: modificare o eliminare un modello non li cambia.
CREATE TABLE planned_workouts (
    id                 BIGSERIAL        PRIMARY KEY,
    athlete_id         BIGINT           NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_by         BIGINT           REFERENCES users(id) ON DELETE SET NULL,
    date               DATE             NOT NULL,
    sport              TEXT             NOT NULL,
    name               TEXT             NOT NULL,
    description        TEXT,
    steps              JSONB            NOT NULL DEFAULT '[]',
    planned_duration_s INTEGER,
    duration_is_manual BOOLEAN          NOT NULL DEFAULT FALSE,
    planned_distance_m DOUBLE PRECISION,
    distance_is_manual BOOLEAN          NOT NULL DEFAULT FALSE,
    -- Attività svolta collegata all'allenamento (se eliminata, il collegamento si scioglie)
    activity_id        BIGINT           REFERENCES activities(id) ON DELETE SET NULL,
    created_at         TIMESTAMPTZ      NOT NULL DEFAULT NOW(),
    updated_at         TIMESTAMPTZ      NOT NULL DEFAULT NOW()
);

CREATE INDEX planned_workouts_athlete_date_idx ON planned_workouts(athlete_id, date);

-- Un'attività è collegata al massimo a un allenamento pianificato
CREATE UNIQUE INDEX planned_workouts_activity_unique ON planned_workouts(activity_id) WHERE activity_id IS NOT NULL;
