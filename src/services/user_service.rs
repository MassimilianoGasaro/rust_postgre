/// services/user_service.rs — Logica di business per l'utente autenticato
///
/// Questo service orchestra le operazioni su `/users/me`:
/// - Lettura di account + profilo
/// - Aggiornamento parziale (con validazioni e re-hash della password)
/// - Eliminazione dell'account e dei file dell'utente
/// - Consenso ai dati cardiaci (concessione e revoca)
///
/// Principio: il service è l'unico posto dove si prende la "decisione".
/// Il repository esegue solo SQL, il controller gestisce solo HTTP.
use std::path::Path;

use axum::http::StatusCode;
use sqlx::PgPool;

use crate::dto::user::{DeleteMeRequest, MeResponse, ProfileDto, UpdateMeRequest};
use crate::errors::AppError;
use crate::models::user::{ProfileUpdate, Role, User};
use crate::repositories::{activity_repository, user_repository};
use crate::services::activity_service;
use crate::services::auth_service::{
    hash_password, invalid_credentials, validate_email, validate_password, validate_username,
    validation_error, verify_password,
};

/// Lingue supportate.
const LANGUAGES: [&str; 2] = ["it", "en"];
/// Valori ammessi per `sex` (vincolo CHECK nel DB).
const SEXES: [&str; 3] = ["male", "female", "other"];

/// Carica l'utente del token. Se non esiste più (account eliminato) il token
/// è inutilizzabile → 401.
async fn load_user(pool: &PgPool, user_id: i64) -> Result<User, AppError> {
    user_repository::find_by_id(pool, user_id)
        .await?
        .ok_or_else(|| AppError::Unauthorized("Utente non trovato".to_string()))
}

/// Compone la risposta `MeResponse` rileggendo utente e profilo dal DB.
async fn build_me(pool: &PgPool, user_id: i64) -> Result<MeResponse, AppError> {
    let user = load_user(pool, user_id).await?;
    let profile = user_repository::find_profile(pool, user_id).await?;
    let role = Role::parse(&user.role)
        .ok_or_else(|| AppError::Internal(format!("Ruolo non valido nel DB: {}", user.role)))?;

    Ok(MeResponse {
        id: user.id,
        email: user.email,
        username: user.username,
        role,
        created_at: user.created_at,
        hr_consent: user.hr_consent_at.is_some(),
        privacy_policy_version: user.privacy_policy_version,
        profile: ProfileDto::from(profile),
    })
}

/// Restituisce account e profilo dell'utente autenticato.
pub async fn get_me(pool: &PgPool, user_id: i64) -> Result<MeResponse, AppError> {
    build_me(pool, user_id).await
}

/// Verifica la password attuale dell'utente: assente → `400 VALIDATION_FAILED`,
/// errata → `401 INVALID_CREDENTIALS`.
async fn check_current_password(user: &User, current: Option<String>) -> Result<(), AppError> {
    let current = current.ok_or_else(|| validation_error("current_password è obbligatoria"))?;
    if verify_password(current, user.password_hash.clone()).await? {
        Ok(())
    } else {
        Err(invalid_credentials())
    }
}

/// Un valore numerico del profilo, se presente, deve essere positivo.
fn check_positive<T: PartialOrd + Default>(
    field: &str,
    value: &Option<Option<T>>,
) -> Result<(), AppError> {
    if let Some(Some(v)) = value
        && *v <= T::default()
    {
        return Err(validation_error(format!("{field} deve essere positivo")));
    }
    Ok(())
}

/// Errore 400 per i dati cardiaci impostati senza consenso.
fn hr_consent_required() -> AppError {
    AppError::coded(
        StatusCode::BAD_REQUEST,
        "HR_CONSENT_REQUIRED",
        "Per impostare i dati di frequenza cardiaca serve il consenso al trattamento",
    )
}

/// Aggiorna account e profilo dell'utente autenticato (PATCH).
///
/// Flusso:
/// 1. Valida i campi inviati (senza toccare il DB, tranne il fuso orario);
///    se cambiano email o password verifica `current_password`
/// 2. Se la password cambia, la re-hasha
/// 3. In una transazione aggiorna account e profilo
///    (email/username duplicati → 409 dal vincolo UNIQUE)
/// 4. Restituisce lo stato aggiornato
pub async fn update_me(
    pool: &PgPool,
    user_id: i64,
    req: UpdateMeRequest,
) -> Result<MeResponse, AppError> {
    let user = load_user(pool, user_id).await?;

    // 1. Validazione
    if let Some(email) = &req.email {
        validate_email(email)?;
    }
    if let Some(username) = &req.username {
        validate_username(username)?;
    }
    if let Some(password) = &req.password {
        validate_password(password)?;
    }
    if let Some(language) = &req.language
        && !LANGUAGES.contains(&language.as_str())
    {
        return Err(validation_error(
            "language non valida: valori ammessi 'it', 'en'",
        ));
    }
    if let Some(Some(sex)) = &req.sex
        && !SEXES.contains(&sex.as_str())
    {
        return Err(validation_error(
            "sex non valido: valori ammessi 'male', 'female', 'other'",
        ));
    }
    check_positive("weight_kg", &req.weight_kg)?;
    check_positive("max_hr", &req.max_hr)?;
    check_positive("resting_hr", &req.resting_hr)?;
    // I dati cardiaci si possono impostare solo con il consenso; azzerarli e' sempre permesso.
    let sets_hr = matches!(req.max_hr, Some(Some(_))) || matches!(req.resting_hr, Some(Some(_)));
    if sets_hr && user.hr_consent_at.is_none() {
        return Err(hr_consent_required());
    }
    check_positive("ftp_watts", &req.ftp_watts)?;
    check_positive("threshold_pace_s_per_km", &req.threshold_pace_s_per_km)?;

    if let Some(timezone) = &req.timezone
        && !user_repository::timezone_exists(pool, timezone).await?
    {
        return Err(AppError::coded(
            StatusCode::BAD_REQUEST,
            "INVALID_TIMEZONE",
            format!("Fuso orario '{timezone}' sconosciuto"),
        ));
    }
    // Dopo le validazioni: bcrypt è costoso e un input non valido è comunque 400
    if req.email.is_some() || req.password.is_some() {
        check_current_password(&user, req.current_password).await?;
    }

    // 2. Re-hash della password, se cambia
    let new_password_hash = match req.password {
        Some(password) => Some(hash_password(password).await?),
        None => None,
    };

    // 3. Account e profilo cambiano insieme o per niente
    let account_changes =
        req.email.is_some() || req.username.is_some() || new_password_hash.is_some();
    let profile_update = ProfileUpdate {
        language: req.language,
        timezone: req.timezone,
        birth_date: req.birth_date,
        sex: req.sex,
        weight_kg: req.weight_kg,
        max_hr: req.max_hr,
        resting_hr: req.resting_hr,
        ftp_watts: req.ftp_watts,
        threshold_pace_s_per_km: req.threshold_pace_s_per_km,
    };

    let mut tx = pool.begin().await?;
    if sets_hr {
        // Il controllo iniziale e' fatto fuori transazione e senza lock: una revoca
        // del consenso committata nel frattempo verrebbe sovrascritta da questa
        // scrittura (FC nel profilo senza consenso). Si prende quindi lo stesso lock
        // per utente della revoca e si rilegge il consenso: o la revoca e' gia'
        // visibile qui (400), o parte dopo di noi e azzera i valori appena scritti.
        // I PATCH senza valori cardiaci restano senza lock.
        activity_repository::lock_user_for_import(&mut *tx, user_id).await?;
        if !user_repository::hr_consent_of(&mut tx, user_id).await? {
            return Err(hr_consent_required());
        }
    }
    if account_changes {
        user_repository::update_account(
            &mut tx,
            user_id,
            req.email.as_deref(),
            req.username.as_deref(),
            new_password_hash.as_deref(),
        )
        .await?;
    }
    user_repository::update_profile(&mut tx, user_id, &profile_update).await?;
    tx.commit().await?;

    // 4. Stato aggiornato
    build_me(pool, user_id).await
}

/// Elimina l'account dell'utente autenticato, verificata la password attuale.
///
/// Prima la riga nel DB (profilo e dati collegati vanno in cascata), poi la
/// cartella `upload_dir/{user_id}` con i suoi file: se non esiste va bene.
///
/// Un account già eliminato (es. richiesta concorrente) non è un errore: il
/// risultato voluto è raggiunto. Un errore di I/O sui file viene loggato con
/// i dettagli; la risposta resta generica (nessun percorso esposto).
pub async fn delete_me(
    pool: &PgPool,
    upload_dir: &Path,
    user_id: i64,
    req: DeleteMeRequest,
) -> Result<(), AppError> {
    let Some(user) = user_repository::find_by_id(pool, user_id).await? else {
        return Ok(());
    };
    check_current_password(&user, Some(req.current_password)).await?;

    // 0 righe: eliminato nel frattempo da un'altra richiesta, che ne rimuove i file
    if user_repository::delete(pool, user_id).await? == 0 {
        return Ok(());
    }

    match tokio::fs::remove_dir_all(upload_dir.join(user_id.to_string())).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => {
            tracing::error!(user_id, "eliminazione dei file dell'utente fallita: {e}");
            Err(AppError::Internal("Errore interno del server".to_string()))
        }
    }
}

/// Dà (`true`) o revoca (`false`) il consenso ai dati cardiaci.
///
/// La revoca elimina i dati cardiaci già salvati: FC del profilo, FC delle
/// attività e file originali. Ripetere la stessa operazione non dà errore.
pub async fn set_hr_consent(
    pool: &PgPool,
    upload_dir: &Path,
    user_id: i64,
    consent: bool,
) -> Result<MeResponse, AppError> {
    let mut tx = pool.begin().await?;
    if consent {
        user_repository::set_hr_consent_granted(&mut tx, user_id).await?;
        tx.commit().await?;
    } else {
        // Primo statement della transazione: lo stesso lock per utente (advisory lock,
        // non un lock di riga) preso dall'import. Import e revoca sono così mutuamente
        // esclusivi: un import in corso o termina prima, o parte dopo la revoca e
        // vede già il consenso tolto.
        activity_repository::lock_user_for_import(&mut *tx, user_id).await?;
        let paths = user_repository::revoke_hr_consent(&mut tx, user_id).await?;
        tx.commit().await?;

        // Dopo il commit: un errore sul file lascia al più un orfano su disco,
        // non deve far fallire la revoca (i dati nel DB sono già stati azzerati).
        // Si elimina solo se nessuna attività referenzia ancora il file.
        for path in paths {
            activity_service::remove_file_if_unreferenced(pool, upload_dir, &path).await;
        }
    }
    build_me(pool, user_id).await
}
