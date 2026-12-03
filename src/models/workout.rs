/// models/workout.rs — Contenuto di un allenamento pianificato
///
/// Un allenamento è una lista di elementi: step singoli oppure blocchi di ripetizioni.
/// La lista viene salvata come JSONB (`sqlx::types::Json<Vec<WorkoutElement>>`), quindi
/// la forma serializzata qui è anche il formato scambiato con il client.
/// `validate` applica i limiti e risolve i totali (durata/distanza pianificate).
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::types::Json;

use crate::errors::AppError;
use crate::parsing::Sport;
use crate::services::auth_service::validation_error;

const MAX_NAME_CHARS: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 300;
const MAX_ELEMENTS: usize = 50;
const MIN_REPEAT_TIMES: i32 = 2;
const MAX_REPEAT_TIMES: i32 = 99;
const MAX_REPEAT_STEPS: usize = 20;

/// Tipo di step: riscaldamento, lavoro, recupero, defaticamento.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepType {
    Warmup,
    Active,
    Recovery,
    Cooldown,
}

/// Durata di uno step: secondi, metri oppure fino alla pressione del tasto lap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum StepDuration {
    Time(i32),
    Distance(f64),
    LapButton,
}

/// Obiettivo di uno step: nessuno oppure un intervallo `min..=max` (ritmo in s/km,
/// frequenza cardiaca in bpm, potenza in W, cadenza in passi/giri al minuto).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StepTarget {
    None,
    Pace { min: i32, max: i32 },
    HeartRate { min: i32, max: i32 },
    Power { min: i32, max: i32 },
    Cadence { min: i32, max: i32 },
}

/// Singolo step dell'allenamento.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(rename = "type")]
    pub step_type: StepType,
    pub duration: StepDuration,
    pub target: StepTarget,
}

/// Elemento della lista: uno step oppure un blocco di ripetizioni.
/// Gli elementi del blocco sono `WorkoutElement` perché il client invia `kind` anche
/// all'interno; i blocchi annidati vengono scartati in validazione.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkoutElement {
    Step(Step),
    Repeat {
        times: i32,
        steps: Vec<WorkoutElement>,
    },
}

/// Allenamento così come arriva dal client (non ancora validato).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkoutInput {
    pub sport: String,
    pub name: String,
    pub description: Option<String>,
    #[serde(default)]
    pub steps: Vec<WorkoutElement>,
    pub planned_duration_s: Option<i32>,
    pub planned_distance_m: Option<f64>,
}

/// Allenamento validato, con testi normalizzati e totali risolti.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidWorkout {
    pub sport: String,
    pub name: String,
    pub description: Option<String>,
    pub steps: Vec<WorkoutElement>,
    pub planned_duration_s: Option<i32>,
    pub duration_is_manual: bool,
    pub planned_distance_m: Option<f64>,
    pub distance_is_manual: bool,
}

/// Riga della tabella `workout_templates`.
#[derive(Debug, Clone)]
pub struct WorkoutTemplate {
    pub id: i64,
    pub owner_id: i64,
    pub sport: String,
    pub name: String,
    pub description: Option<String>,
    pub steps: Json<Vec<WorkoutElement>>,
    pub planned_duration_s: Option<i32>,
    pub duration_is_manual: bool,
    pub planned_distance_m: Option<f64>,
    pub distance_is_manual: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Riga della tabella `planned_workouts`.
#[derive(Debug, Clone)]
pub struct PlannedWorkoutRow {
    pub id: i64,
    pub athlete_id: i64,
    pub created_by: Option<i64>,
    pub date: NaiveDate,
    pub sport: String,
    pub name: String,
    pub description: Option<String>,
    pub steps: Json<Vec<WorkoutElement>>,
    pub planned_duration_s: Option<i32>,
    pub duration_is_manual: bool,
    pub planned_distance_m: Option<f64>,
    pub distance_is_manual: bool,
    pub activity_id: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Valida l'input (limiti del calendario) e risolve durata e distanza pianificate:
/// un valore manuale vince su quello calcolato dagli step.
pub fn validate(input: WorkoutInput) -> Result<ValidWorkout, AppError> {
    if Sport::from_str_opt(&input.sport).is_none() {
        return Err(validation_error("sport non valido"));
    }

    let name = input.name.trim().to_string();
    let name_len = name.chars().count();
    if !(1..=MAX_NAME_CHARS).contains(&name_len) {
        return Err(validation_error(format!(
            "name non valido: da 1 a {MAX_NAME_CHARS} caratteri"
        )));
    }

    let description = input
        .description
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty());
    if description
        .as_ref()
        .is_some_and(|d| d.chars().count() > MAX_DESCRIPTION_CHARS)
    {
        return Err(validation_error(format!(
            "description troppo lunga: massimo {MAX_DESCRIPTION_CHARS} caratteri"
        )));
    }

    validate_elements(&input.steps)?;

    if input.planned_duration_s.is_some_and(|s| s <= 0) {
        return Err(validation_error(
            "planned_duration_s deve essere maggiore di 0",
        ));
    }
    if input
        .planned_distance_m
        .is_some_and(|m| !m.is_finite() || m <= 0.0)
    {
        return Err(validation_error(
            "planned_distance_m deve essere maggiore di 0",
        ));
    }

    let (computed_duration, computed_distance) = computed_totals(&input.steps);
    Ok(ValidWorkout {
        sport: input.sport,
        name,
        description,
        planned_duration_s: input.planned_duration_s.or(computed_duration),
        duration_is_manual: input.planned_duration_s.is_some(),
        planned_distance_m: input.planned_distance_m.or(computed_distance),
        distance_is_manual: input.planned_distance_m.is_some(),
        steps: input.steps,
    })
}

/// Durata (s) e distanza (m) totali ricavate dagli step, con i blocchi moltiplicati per
/// le ripetizioni. Ciascun totale esiste solo se `steps` non è vuoto e ogni step foglia
/// è del tipo corrispondente (tutti `Time` per la durata, tutti `Distance` per la distanza).
pub fn computed_totals(steps: &[WorkoutElement]) -> (Option<i32>, Option<f64>) {
    let duration = total(steps, &|d| match d {
        StepDuration::Time(s) => Some(f64::from(*s)),
        _ => None,
    })
    .filter(|s| *s <= f64::from(i32::MAX))
    .map(|s| s as i32);
    let distance = total(steps, &|d| match d {
        StepDuration::Distance(m) => Some(*m),
        _ => None,
    })
    .filter(|m| m.is_finite());
    (duration, distance)
}

/// Somma `pick` su tutti gli step foglia; `None` se la lista è vuota o uno step non
/// ha la durata richiesta.
fn total(elements: &[WorkoutElement], pick: &dyn Fn(&StepDuration) -> Option<f64>) -> Option<f64> {
    if elements.is_empty() {
        return None;
    }
    let mut sum = 0.0;
    for element in elements {
        sum += match element {
            WorkoutElement::Step(step) => pick(&step.duration)?,
            WorkoutElement::Repeat { times, steps } => total(steps, pick)? * f64::from(*times),
        };
    }
    Some(sum)
}

fn validate_elements(elements: &[WorkoutElement]) -> Result<(), AppError> {
    if elements.len() > MAX_ELEMENTS {
        return Err(validation_error(format!(
            "steps troppo numerosi: massimo {MAX_ELEMENTS} elementi"
        )));
    }
    for element in elements {
        match element {
            WorkoutElement::Step(step) => validate_step(step)?,
            WorkoutElement::Repeat { times, steps } => {
                if !(MIN_REPEAT_TIMES..=MAX_REPEAT_TIMES).contains(times) {
                    return Err(validation_error(format!(
                        "times non valido: da {MIN_REPEAT_TIMES} a {MAX_REPEAT_TIMES} ripetizioni"
                    )));
                }
                if !(1..=MAX_REPEAT_STEPS).contains(&steps.len()) {
                    return Err(validation_error(format!(
                        "steps del blocco non validi: da 1 a {MAX_REPEAT_STEPS} step"
                    )));
                }
                for inner in steps {
                    match inner {
                        WorkoutElement::Step(step) => validate_step(step)?,
                        WorkoutElement::Repeat { .. } => {
                            return Err(validation_error(
                                "steps non validi: i blocchi di ripetizioni non si possono annidare",
                            ));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn validate_step(step: &Step) -> Result<(), AppError> {
    match step.duration {
        StepDuration::Time(s) if s <= 0 => {
            return Err(validation_error(
                "duration non valida: i secondi devono essere maggiori di 0",
            ));
        }
        StepDuration::Distance(m) if !m.is_finite() || m <= 0.0 => {
            return Err(validation_error(
                "duration non valida: i metri devono essere maggiori di 0",
            ));
        }
        _ => {}
    }
    match step.target {
        StepTarget::None => Ok(()),
        StepTarget::Pace { min, max }
        | StepTarget::HeartRate { min, max }
        | StepTarget::Power { min, max }
        | StepTarget::Cadence { min, max } => {
            if min <= 0 || max <= 0 || min > max {
                Err(validation_error(
                    "target non valido: min e max devono essere maggiori di 0 e min non può superare max",
                ))
            } else {
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::AppError;
    use serde_json::json;

    fn step(step_type: StepType, duration: StepDuration) -> WorkoutElement {
        WorkoutElement::Step(Step {
            step_type,
            duration,
            target: StepTarget::None,
        })
    }

    fn time(s: i32) -> WorkoutElement {
        step(StepType::Active, StepDuration::Time(s))
    }

    fn dist(m: f64) -> WorkoutElement {
        step(StepType::Active, StepDuration::Distance(m))
    }

    fn repeat(times: i32, steps: Vec<WorkoutElement>) -> WorkoutElement {
        WorkoutElement::Repeat { times, steps }
    }

    fn input(steps: Vec<WorkoutElement>) -> WorkoutInput {
        WorkoutInput {
            sport: "running".into(),
            name: "Ripetute".into(),
            description: None,
            steps,
            planned_duration_s: None,
            planned_distance_m: None,
        }
    }

    fn code_of(err: AppError) -> &'static str {
        match err {
            AppError::Coded { code, .. } => code,
            other => panic!("errore non codificato: {other:?}"),
        }
    }

    #[test]
    fn parses_spec_json() {
        let value = json!([
            {"kind":"step","type":"warmup","duration":{"type":"time","value":300},"target":{"type":"none"}},
            {"kind":"repeat","times":15,"steps":[
                {"kind":"step","type":"active","duration":{"type":"distance","value":400.0},"target":{"type":"pace","min":200,"max":210}},
                {"kind":"step","type":"recovery","duration":{"type":"distance","value":400.0},"target":{"type":"none"}}
            ]}
        ]);
        let parsed: Vec<WorkoutElement> = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&parsed).unwrap(), value);
    }

    #[test]
    fn serializes_lap_button_without_value() {
        let d = serde_json::to_value(StepDuration::LapButton).unwrap();
        assert_eq!(d, json!({"type":"lap_button"}));
    }

    #[test]
    fn computed_duration_multiplies_repeats() {
        let steps = vec![time(300), repeat(3, vec![time(60), time(30)]), time(300)];
        assert_eq!(computed_totals(&steps), (Some(870), None));
    }

    #[test]
    fn computed_distance_only_when_all_distance() {
        let both = vec![repeat(15, vec![dist(400.0), dist(400.0)])];
        assert_eq!(computed_totals(&both), (None, Some(12000.0)));

        let mixed = vec![time(300), dist(400.0)];
        assert_eq!(computed_totals(&mixed), (None, None));

        let lap = vec![time(300), step(StepType::Active, StepDuration::LapButton)];
        assert_eq!(computed_totals(&lap), (None, None));

        assert_eq!(computed_totals(&[]), (None, None));
    }

    #[test]
    fn manual_totals_win() {
        let mut i = input(vec![time(300), time(600)]);
        i.planned_duration_s = Some(3600);
        let v = validate(i).unwrap();
        assert_eq!(v.planned_duration_s, Some(3600));
        assert!(v.duration_is_manual);
        assert_eq!(v.planned_distance_m, None);
        assert!(!v.distance_is_manual);
    }

    #[test]
    fn computed_distance_overflow_is_none() {
        // 99 x 1e307 m supera f64::MAX: il totale diventerebbe infinito
        let steps = [repeat(99, vec![dist(1e307)])];
        assert_eq!(computed_totals(&steps), (None, None));
    }

    #[test]
    fn computed_totals_used_when_not_manual() {
        let v = validate(input(vec![time(300), time(600)])).unwrap();
        assert_eq!(v.planned_duration_s, Some(900));
        assert!(!v.duration_is_manual);
    }

    #[test]
    fn trims_name_and_empty_description_becomes_none() {
        let mut i = input(vec![]);
        i.name = "  Corto  ".into();
        i.description = Some("   ".into());
        let v = validate(i).unwrap();
        assert_eq!(v.name, "Corto");
        assert_eq!(v.description, None);
    }

    #[test]
    fn rejects_invalid() {
        let pace = |min, max| {
            WorkoutElement::Step(Step {
                step_type: StepType::Active,
                duration: StepDuration::Time(60),
                target: StepTarget::Pace { min, max },
            })
        };
        let cases: Vec<(&str, WorkoutInput)> = vec![
            (
                "sport",
                WorkoutInput {
                    sport: "rowing".into(),
                    ..input(vec![])
                },
            ),
            (
                "nome vuoto",
                WorkoutInput {
                    name: "   ".into(),
                    ..input(vec![])
                },
            ),
            (
                "nome lungo",
                WorkoutInput {
                    name: "a".repeat(101),
                    ..input(vec![])
                },
            ),
            (
                "descrizione lunga",
                WorkoutInput {
                    description: Some("a".repeat(301)),
                    ..input(vec![])
                },
            ),
            ("51 step", input((0..51).map(|_| time(60)).collect())),
            ("repeat 1", input(vec![repeat(1, vec![time(60)])])),
            ("repeat 100", input(vec![repeat(100, vec![time(60)])])),
            ("repeat 0 step", input(vec![repeat(5, vec![])])),
            (
                "repeat 21 step",
                input(vec![repeat(5, (0..21).map(|_| time(60)).collect())]),
            ),
            (
                "repeat annidato",
                input(vec![repeat(5, vec![repeat(5, vec![time(60)])])]),
            ),
            ("time 0", input(vec![time(0)])),
            ("distance negativa", input(vec![dist(-1.0)])),
            ("distance NaN", input(vec![dist(f64::NAN)])),
            ("distance infinita", input(vec![dist(f64::INFINITY)])),
            ("pace min > max", input(vec![pace(300, 200)])),
            ("target min 0", input(vec![pace(0, 200)])),
            (
                "durata manuale 0",
                WorkoutInput {
                    planned_duration_s: Some(0),
                    ..input(vec![])
                },
            ),
            (
                "distanza manuale 0",
                WorkoutInput {
                    planned_distance_m: Some(0.0),
                    ..input(vec![])
                },
            ),
        ];
        for (label, case) in cases {
            let err = validate(case).expect_err(label);
            assert_eq!(code_of(err), "VALIDATION_FAILED", "{label}");
        }
    }

    #[test]
    fn accepts_limits() {
        let mut i = input((0..50).map(|_| time(60)).collect());
        i.name = "à".repeat(100);
        i.description = Some("à".repeat(300));
        assert!(validate(i).is_ok());

        let big = repeat(99, (0..20).map(|_| time(60)).collect());
        assert!(validate(input(vec![big])).is_ok());
    }
}
