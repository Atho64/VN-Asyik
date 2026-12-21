//! Tauri command layer for Terjemah Layar. Rules and persistence live in
//! `crate::screen_translate`; this shell validates inputs and emits snapshots.

use serde::Serialize;
use tauri::{AppHandle, State};
use vn_core::screen_translate::CropRect;

use super::{CommandError, CommandResult};
use crate::db::queries;
use crate::screen_translate::anki::{AnkiCardInput, AnkiStatus};
use crate::screen_translate::overlay::HitRegion;
use crate::screen_translate::{self, Settings, Snapshot, TranslateResult};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTestResult {
    pub latency_ms: u64,
}

fn validate_game_id(game_id: &str) -> CommandResult<String> {
    let trimmed = game_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(CommandError::new(
            "screen_translate_invalid_game",
            "That game identifier is not valid.",
        ));
    }
    Ok(trimmed.to_owned())
}

fn has_key(settings: &Settings) -> bool {
    settings
        .active_profile()
        .is_some_and(|profile| crate::secrets::load_screen_translate_key(&profile.id).is_ok())
}

fn require_profile(settings: &Settings, profile_id: &str) -> CommandResult<()> {
    if settings
        .profiles
        .iter()
        .any(|profile| profile.id == profile_id)
    {
        Ok(())
    } else {
        Err(CommandError::new(
            "screen_translate_profile_invalid",
            "That provider profile no longer exists. Reload the settings and try again.",
        ))
    }
}

fn maybe_spawn_model_download(app: &AppHandle, state: &AppState, settings: &Settings) {
    if settings.enabled
        && screen_translate::platform_supported()
        && has_key(settings)
        && !state.screen_translate().model_status().0
    {
        state.screen_translate().spawn_model_download(app.clone());
    }
}

/// Read the complete snapshot for the settings panel and desktop overlay.
#[tauri::command]
pub async fn screen_translate_snapshot(state: State<'_, AppState>) -> CommandResult<Snapshot> {
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Save provider, language, crop, and display settings.
#[tauri::command]
pub async fn screen_translate_save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> CommandResult<Snapshot> {
    let settings = settings.validated()?;
    let previous = state.screen_translate().settings();
    queries::screen_translate::save_screen_translate_settings(state.db().pool(), &settings).await?;
    for removed in previous
        .profiles
        .iter()
        .filter(|profile| !settings.profiles.iter().any(|next| next.id == profile.id))
    {
        let _ = crate::secrets::clear_screen_translate_key(&removed.id);
    }
    state.screen_translate().replace_settings(settings.clone());
    if previous.enabled && !settings.enabled {
        state.screen_translate().clear_session();
        state.screen_translate().set_android_active(false);
        #[cfg(target_os = "android")]
        let _ = screen_translate::android::stop_session().await;
    }
    screen_translate::overlay::sync_hotkey(&app, settings.enabled);
    maybe_spawn_model_download(&app, &state, &settings);
    state.screen_translate().sync_android_config(&state).await;
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Turn the feature on or off. Off clears the in-memory session and removes
/// the hotkey; no network call happens while disabled.
#[tauri::command]
pub async fn screen_translate_set_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> CommandResult<Snapshot> {
    let mut settings = state.screen_translate().settings();
    settings.enabled = enabled;
    queries::screen_translate::save_screen_translate_settings(state.db().pool(), &settings).await?;
    state.screen_translate().replace_settings(settings.clone());
    if !enabled {
        state.screen_translate().clear_session();
        state.screen_translate().set_android_active(false);
        #[cfg(target_os = "android")]
        let _ = screen_translate::android::stop_session().await;
    }
    screen_translate::overlay::sync_hotkey(&app, enabled);
    maybe_spawn_model_download(&app, &state, &settings);
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Store one provider profile's key in the OS credential store (Keystore on Android).
#[tauri::command]
pub async fn screen_translate_save_api_key(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
    key: String,
) -> CommandResult<Snapshot> {
    let settings = state.screen_translate().settings();
    require_profile(&settings, &profile_id)?;
    let parsed = crate::secrets::ScreenTranslateApiKey::parse(&key)
        .map_err(|err| CommandError::new("invalid_api_key", err))?;
    crate::secrets::store_screen_translate_key(&profile_id, &parsed)
        .map_err(|err| CommandError::new("secret_error", err.to_string()))?;
    maybe_spawn_model_download(&app, &state, &settings);
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Remove one provider profile's stored key.
#[tauri::command]
pub async fn screen_translate_clear_api_key(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
) -> CommandResult<Snapshot> {
    let settings = state.screen_translate().settings();
    require_profile(&settings, &profile_id)?;
    let _ = crate::secrets::clear_screen_translate_key(&profile_id);
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Save the overlay's furigana, translation, and grammar visibility toggles.
#[tauri::command]
pub async fn screen_translate_save_display(
    app: AppHandle,
    state: State<'_, AppState>,
    show_furigana: bool,
    show_translation: bool,
    show_grammar: Option<bool>,
) -> CommandResult<Snapshot> {
    let mut settings = state.screen_translate().settings();
    settings.show_furigana = show_furigana;
    settings.show_translation = show_translation;
    if let Some(grammar) = show_grammar {
        settings.show_grammar = grammar;
    }
    let settings = settings.validated()?;
    queries::screen_translate::save_screen_translate_settings(state.db().pool(), &settings).await?;
    state.screen_translate().replace_settings(settings);
    state.screen_translate().sync_android_config(&state).await;
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Run one tiny provider request to validate URL, key, and model.
#[tauri::command]
pub async fn screen_translate_test_provider(
    state: State<'_, AppState>,
) -> CommandResult<ProviderTestResult> {
    let latency_ms = state.screen_translate().test_provider().await?;
    Ok(ProviderTestResult { latency_ms })
}

/// Fetch the active profile's available model ids from the provider's
/// OpenAI-compatible `/models` endpoint.
#[tauri::command]
pub async fn screen_translate_list_provider_models(
    state: State<'_, AppState>,
) -> CommandResult<Vec<String>> {
    state.screen_translate().list_provider_models().await
}

/// Download and checksum-verify the OCR models. Works with or without a
/// provider API key so offline dictionary + local OCR features work standalone.
#[tauri::command]
pub async fn screen_translate_download_models(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Snapshot> {
    let settings = state.screen_translate().settings();
    if !settings.enabled {
        return Err(CommandError::new(
            "screen_translate_disabled",
            "Turn on Screen Translate in Settings first.",
        ));
    }
    if !screen_translate::platform_supported() {
        return Err(CommandError::new(
            "screen_translate_unsupported",
            "Screen Translate is not supported on this platform yet.",
        ));
    }
    state
        .screen_translate()
        .ensure_models()
        .await
        .map_err(CommandError::from)?;
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Download and checksum-verify the offline `JMdict` + Kanjium pitch datasets.
#[tauri::command]
pub async fn screen_translate_download_local_data(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Snapshot> {
    let settings = state.screen_translate().settings();
    if !settings.enabled {
        return Err(CommandError::new(
            "screen_translate_disabled",
            "Turn on Screen Translate in Settings first.",
        ));
    }
    if !screen_translate::platform_supported() {
        return Err(CommandError::new(
            "screen_translate_unsupported",
            "Screen Translate is not supported on this platform yet.",
        ));
    }
    state
        .screen_translate()
        .ensure_local_data()
        .await
        .map_err(CommandError::from)?;
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Pause or resume Auto Mode for the current session.
#[tauri::command]
pub async fn screen_translate_set_auto_paused(
    app: AppHandle,
    state: State<'_, AppState>,
    paused: bool,
) -> CommandResult<Snapshot> {
    state.screen_translate().set_auto_paused(paused);
    state.screen_translate().sync_android_config(&state).await;
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Speak Japanese text locally using the OS speech engine (SAPI / Android TTS).
#[tauri::command]
pub async fn screen_translate_speak(state: State<'_, AppState>, text: String) -> CommandResult<()> {
    if !state.screen_translate().enabled() {
        return Err(CommandError::new(
            "screen_translate_disabled",
            "Turn on Screen Translate in Settings first.",
        ));
    }
    screen_translate::tts::speak(&text).await
}

/// Inspect `AnkiConnect` (desktop) or `AnkiDroid` (Android) availability.
#[tauri::command]
pub async fn screen_translate_anki_status(state: State<'_, AppState>) -> CommandResult<AnkiStatus> {
    Ok(state.screen_translate().anki_status().await)
}

/// Export one vocabulary card to Anki (`AnkiConnect` on desktop, Share Intent on Android).
#[tauri::command]
pub async fn screen_translate_anki_add(
    state: State<'_, AppState>,
    card: AnkiCardInput,
) -> CommandResult<()> {
    if !state.screen_translate().enabled() {
        return Err(CommandError::new(
            "screen_translate_disabled",
            "Turn on Screen Translate in Settings first.",
        ));
    }
    state.screen_translate().anki_add(card).await
}

/// Capture, OCR, and analyse the tracked game once.
#[tauri::command]
pub async fn screen_translate_analyze(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<TranslateResult> {
    let service = state.screen_translate().clone();
    service.analyze(app, &state).await
}

/// Capture the tracked window once and return a bounded raw preview plus the
/// crop test rectangle. Local only.
#[tauri::command]
pub async fn screen_translate_capture_preview(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<screen_translate::CapturePreview> {
    let service = state.screen_translate().clone();
    service.capture_preview(&app, &state).await
}

/// Save a crop override for one game, or validate the default crop shape.
#[tauri::command]
pub async fn screen_translate_set_game_crop(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    crop: CropRect,
) -> CommandResult<Snapshot> {
    let game_id = validate_game_id(&game_id)?;
    let crop = crop.validated().map_err(|_| {
        CommandError::new(
            "screen_translate_crop_invalid",
            "That crop area is invalid.",
        )
    })?;
    queries::screen_translate::save_screen_translate_crop(state.db().pool(), &game_id, &crop)
        .await?;
    state.screen_translate().sync_android_config(&state).await;
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Remove a game's crop override so it follows the global crop again.
#[tauri::command]
pub async fn screen_translate_clear_game_crop(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> CommandResult<Snapshot> {
    let game_id = validate_game_id(&game_id)?;
    queries::screen_translate::clear_screen_translate_crop(state.db().pool(), &game_id).await?;
    state.screen_translate().sync_android_config(&state).await;
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Update the desktop overlay's partial click-through regions.
#[tauri::command]
pub fn screen_translate_set_hit_regions(
    window: tauri::WebviewWindow,
    regions: Vec<HitRegion>,
) -> CommandResult<()> {
    window
        .clone()
        .run_on_main_thread(move || {
            screen_translate::overlay::set_hit_regions(&window, &regions);
        })
        .map_err(|err| CommandError::new("screen_translate_overlay", err.to_string()))
}

/// Start Android's continuous `MediaProjection` and overlay session.
#[tauri::command]
pub async fn screen_translate_android_start(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Snapshot> {
    if !state.screen_translate().enabled() {
        return Err(CommandError::new(
            "screen_translate_disabled",
            "Turn on Screen Translate in Settings first.",
        ));
    }
    // Push the app language and config before the service starts so its first
    // notification and overlay labels are localized correctly.
    state.screen_translate().sync_android_config(&state).await;
    let status = screen_translate::android::start_session().await?;
    state.screen_translate().set_android_active(status.running);
    if status.running {
        state.screen_translate().clear_session();
        state.screen_translate().sync_android_config(&state).await;
    }
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}

/// Stop Android's overlay and `MediaProjection` session.
#[tauri::command]
pub async fn screen_translate_android_stop(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Snapshot> {
    let _ = screen_translate::android::stop_session().await;
    state.screen_translate().set_android_active(false);
    state.screen_translate().clear_session();
    state.screen_translate().emit_snapshot(&app).await;
    Ok(state.screen_translate().snapshot(&state).await)
}
