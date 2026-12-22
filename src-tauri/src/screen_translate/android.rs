//! Android overlay and continuous `MediaProjection` bridge.
//!
//! Kotlin owns the floating button, the screen overlay canvas and panel, and
//! the session-long `MediaProjection` service. Rust only asks for frames and
//! pushes results; no capture frame is ever sent to the AI provider.

#[cfg(target_os = "android")]
use std::sync::OnceLock;

#[cfg(target_os = "android")]
use base64::Engine as _;
#[cfg(target_os = "android")]
use serde::Deserialize;
#[cfg(target_os = "android")]
use tauri::plugin::PluginHandle;

use super::AndroidSessionStatus;
use super::anki::AnkiCardInput;
use crate::commands::{CommandError, CommandResult};
use vn_core::screen_translate::{CropRect, FuriganaMode, TranslationPosition};

/// Crop edit staged by the Android overlay's text area editor.
#[derive(Debug, Default)]
pub struct OverlayCropUpdate {
    pub game_id: Option<String>,
    pub crop: Option<CropRect>,
}

/// One trigger poll result: an optional OCR trigger plus optional crop or
/// auto-mode edits staged by the Android overlay.
#[derive(Debug, Default)]
pub struct TriggerEvent {
    pub triggered: bool,
    /// True for an Auto Mode visual-settle trigger; false for a manual
    /// bubble/panel tap, which always runs one full analysis.
    pub auto: bool,
    pub crop_update: Option<OverlayCropUpdate>,
    pub auto_mode_update: Option<bool>,
}

#[cfg(target_os = "android")]
mod platform_impl {
    use super::*;
    use crate::db::queries;
    use std::time::Duration;
    use tauri::{AppHandle, Emitter, Manager};

    static HANDLE: OnceLock<PluginHandle<tauri::Wry>> = OnceLock::new();

    pub fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
        tauri::plugin::Builder::<tauri::Wry, ()>::new("screen-translate")
            .setup(|_app, api| {
                let handle =
                    api.register_android_plugin("com.atho.vnasyik", "ScreenTranslatePlugin")?;
                let _ = HANDLE.set(handle);
                Ok(())
            })
            .build()
    }

    fn handle() -> Result<&'static PluginHandle<tauri::Wry>, CommandError> {
        HANDLE.get().ok_or_else(|| {
            CommandError::new(
                "screen_translate_android_not_ready",
                "Android Screen Translate bridge is not ready.",
            )
        })
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct StatusReply {
        running: bool,
        overlay_permission: bool,
        notifications: bool,
        error: Option<String>,
    }

    impl From<StatusReply> for AndroidSessionStatus {
        fn from(reply: StatusReply) -> Self {
            Self {
                running: reply.running,
                overlay_permission: reply.overlay_permission,
                notifications: reply.notifications,
                error: reply.error,
            }
        }
    }

    fn map_status(reply: StatusReply) -> AndroidSessionStatus {
        AndroidSessionStatus::from(reply)
    }

    pub fn status() -> Result<AndroidSessionStatus, CommandError> {
        let reply: StatusReply = handle()?
            .run_mobile_plugin("status", ())
            .map_err(|err| CommandError::new("screen_translate_android_failed", err.to_string()))?;
        Ok(map_status(reply))
    }

    fn session_error(error: Option<&str>) -> Option<CommandError> {
        let error = error?;
        let code = match error {
            "consent_cancelled" => "screen_translate_android_consent_cancelled",
            "notifications" => "screen_translate_android_notifications",
            "permission" => "screen_translate_android_permission",
            "unsupported" => "screen_translate_unsupported",
            _ => "screen_translate_android_failed",
        };
        Some(CommandError::new(code, error))
    }

    pub async fn start_session() -> CommandResult<AndroidSessionStatus> {
        let reply: StatusReply = handle()?
            .run_mobile_plugin_async("startSession", ())
            .await
            .map_err(|err| CommandError::new("screen_translate_android_failed", err.to_string()))?;
        if let Some(error) = reply.error.as_deref()
            && !reply.running
        {
            return Err(session_error(Some(error)).unwrap_or_else(|| {
                CommandError::new("screen_translate_android_failed", error.to_owned())
            }));
        }
        Ok(map_status(reply))
    }

    pub async fn stop_session() -> CommandResult<AndroidSessionStatus> {
        let reply: StatusReply = handle()?
            .run_mobile_plugin_async("stopSession", ())
            .await
            .map_err(|err| CommandError::new("screen_translate_android_failed", err.to_string()))?;
        Ok(map_status(reply))
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct CaptureReply {
        data_url: Option<String>,
        error: Option<String>,
    }

    pub async fn capture_frame() -> CommandResult<Vec<u8>> {
        let reply: CaptureReply = handle()?
            .run_mobile_plugin_async("captureFrame", ())
            .await
            .map_err(|err| {
                CommandError::new("screen_translate_capture_unavailable", err.to_string())
            })?;
        if let Some(error) = reply.error {
            let code = match error.as_str() {
                "not_running" => "screen_translate_android_not_running",
                "content_hidden" => "screen_translate_capture_unavailable",
                "timeout" => "screen_translate_capture_timeout",
                _ => "screen_translate_capture_unavailable",
            };
            return Err(CommandError::new(code, error));
        }
        let data_url = reply.data_url.ok_or_else(|| {
            CommandError::new(
                "screen_translate_capture_unavailable",
                "Android capture returned no frame.",
            )
        })?;
        let encoded = data_url
            .strip_prefix("data:image/jpeg;base64,")
            .ok_or_else(|| {
                CommandError::new(
                    "screen_translate_capture_unavailable",
                    "Android capture returned an unexpected image format.",
                )
            })?;
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| {
                CommandError::new(
                    "screen_translate_capture_unavailable",
                    "Android capture image data was invalid.",
                )
            })
    }

    pub async fn show_result(payload: &str) -> CommandResult<()> {
        handle()?
            .run_mobile_plugin_async::<serde_json::Value>(
                "showResult",
                serde_json::json!({ "payload": payload }),
            )
            .await
            .map_err(|err| CommandError::new("screen_translate_android_failed", err.to_string()))?;
        Ok(())
    }

    pub async fn show_error(code: &str, message: &str) -> CommandResult<()> {
        handle()?
            .run_mobile_plugin_async::<serde_json::Value>(
                "showError",
                serde_json::json!({ "code": code, "message": message }),
            )
            .await
            .map_err(|err| CommandError::new("screen_translate_android_failed", err.to_string()))?;
        Ok(())
    }

    pub async fn set_busy(busy: bool) -> CommandResult<()> {
        handle()?
            .run_mobile_plugin_async::<serde_json::Value>(
                "setBusy",
                serde_json::json!({ "busy": busy }),
            )
            .await
            .map_err(|err| CommandError::new("screen_translate_android_failed", err.to_string()))?;
        Ok(())
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct CropUpdateReply {
        game_id: Option<String>,
        crop: Option<CropRect>,
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct TriggerReply {
        triggered: bool,
        auto: bool,
        crop_update: Option<CropUpdateReply>,
        auto_mode_update: Option<bool>,
    }

    pub fn consume_trigger() -> TriggerEvent {
        let Ok(reply) = handle().and_then(|handle| {
            handle
                .run_mobile_plugin::<TriggerReply>("consumeTrigger", ())
                .map_err(|err| {
                    CommandError::new("screen_translate_android_failed", err.to_string())
                })
        }) else {
            return TriggerEvent::default();
        };
        TriggerEvent {
            triggered: reply.triggered,
            auto: reply.auto,
            crop_update: reply.crop_update.map(|update| OverlayCropUpdate {
                game_id: update.game_id,
                crop: update.crop,
            }),
            auto_mode_update: reply.auto_mode_update,
        }
    }

    #[derive(Debug, Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct ActionReply {
        ok: bool,
        available: bool,
        error: Option<String>,
    }

    pub async fn speak(text: &str) -> CommandResult<()> {
        let reply: ActionReply = handle()?
            .run_mobile_plugin_async("speak", serde_json::json!({ "text": text }))
            .await
            .map_err(|err| CommandError::new("screen_translate_tts_failed", err.to_string()))?;
        if !reply.ok {
            let err = reply.error.as_deref().unwrap_or("tts_failed");
            let code = match err {
                "no_voice" | "network_only" => "screen_translate_tts_no_voice",
                "unsupported" => "screen_translate_tts_unsupported",
                "empty" => "screen_translate_tts_empty",
                _ => "screen_translate_tts_failed",
            };
            return Err(CommandError::new(code, err));
        }
        Ok(())
    }

    pub fn anki_available() -> bool {
        handle()
            .and_then(|h| {
                h.run_mobile_plugin::<ActionReply>("ankiAvailable", ())
                    .map_err(|err| {
                        CommandError::new("screen_translate_anki_error", err.to_string())
                    })
            })
            .map(|reply| reply.available)
            .unwrap_or(false)
    }

    pub async fn anki_share(card: &AnkiCardInput) -> CommandResult<()> {
        let reply: ActionReply = handle()?
            .run_mobile_plugin_async("ankiShare", serde_json::json!(card))
            .await
            .map_err(|err| CommandError::new("screen_translate_anki_error", err.to_string()))?;
        if !reply.ok {
            let err = reply.error.as_deref().unwrap_or("anki_unavailable");
            let code = if err == "not_installed" {
                "screen_translate_anki_android_missing"
            } else {
                "screen_translate_anki_error"
            };
            return Err(CommandError::new(code, err));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn sync_config(
        crop: CropRect,
        furigana_mode: FuriganaMode,
        translation_position: TranslationPosition,
        show_grammar: bool,
        auto_mode: bool,
        auto_paused: bool,
        auto_interval_ms: u32,
        auto_settle_ms: u32,
        language: &str,
        game_id: Option<&str>,
        game_title: Option<&str>,
    ) -> CommandResult<()> {
        let _ = handle()?
            .run_mobile_plugin_async::<serde_json::Value>(
                "syncConfig",
                serde_json::json!({
                    "crop": crop,
                    "furiganaMode": furigana_mode,
                    "translationPosition": translation_position,
                    "showGrammar": show_grammar,
                    "autoMode": auto_mode,
                    "autoPaused": auto_paused,
                    "autoIntervalMs": auto_interval_ms,
                    "autoSettleMs": auto_settle_ms,
                    "language": language,
                    "gameId": game_id.unwrap_or(""),
                    "gameTitle": game_title.unwrap_or(""),
                }),
            )
            .await;
        Ok(())
    }

    /// Poll the native floating button while the overlay session is active.
    /// The trigger runs entirely in Rust once the button is tapped, so the
    /// analysis still works while the main WebView is in the background.
    pub fn spawn_trigger_loop(app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(350)).await;
                let Some(state) = app.try_state::<crate::state::AppState>() else {
                    continue;
                };
                let service = state.screen_translate().clone();
                if !service.enabled() || !service.android_active() {
                    continue;
                }
                let event = tauri::async_runtime::spawn_blocking(consume_trigger)
                    .await
                    .unwrap_or_default();
                if let Some(update) = event.crop_update
                    && let Some(game_id) = update.game_id
                    && let Some(crop) = update.crop
                {
                    let game_id = game_id.trim();
                    let valid_game = !game_id.is_empty()
                        && game_id.len() <= 128
                        && !game_id.chars().any(char::is_control);
                    if valid_game
                        && let Ok(crop) = crop.validated()
                        && queries::screen_translate::save_screen_translate_crop(
                            state.db().pool(),
                            game_id,
                            &crop,
                        )
                        .await
                        .is_ok()
                    {
                        service.sync_android_config(&state).await;
                        service.emit_snapshot(&app).await;
                    }
                }
                if let Some(enabled) = event.auto_mode_update {
                    let mut next = service.settings();
                    if next.auto_mode != enabled {
                        next.auto_mode = enabled;
                        if queries::screen_translate::save_screen_translate_settings(
                            state.db().pool(),
                            &next,
                        )
                        .await
                        .is_ok()
                        {
                            service.replace_settings(next);
                        }
                    }
                    if enabled && service.auto_paused() {
                        service.set_auto_paused(false);
                    }
                    service.sync_android_config(&state).await;
                    service.emit_snapshot(&app).await;
                }
                if !event.triggered {
                    continue;
                }
                let auto = event.auto;
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let Some(state) = app.try_state::<crate::state::AppState>() else {
                        return;
                    };
                    let service = state.screen_translate().clone();
                    // Manual taps always read once and show errors/results even
                    // for text Auto Mode already saw; auto triggers dedupe.
                    let outcome = if auto {
                        service.auto_analyze_android(app.clone(), &state).await
                    } else {
                        service.analyze(app.clone(), &state).await.map(|_result| ())
                    };
                    if let Err(error) = outcome {
                        let _ = app.emit_to(
                            "main",
                            super::super::EVENT_NOTICE,
                            super::super::notice_payload(&error),
                        );
                    }
                });
            }
        });
    }
}

#[cfg(target_os = "android")]
pub use platform_impl::*;

/// Inert plugin for non-Android targets so the builder chain is identical.
#[cfg(not(target_os = "android"))]
pub fn init() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::<tauri::Wry, ()>::new("screen-translate").build()
}

#[cfg(not(target_os = "android"))]
pub fn status() -> Result<AndroidSessionStatus, CommandError> {
    Err(CommandError::new(
        "screen_translate_unsupported",
        "Android Screen Translate bridge is not available here.",
    ))
}

#[cfg(not(target_os = "android"))]
pub async fn start_session() -> CommandResult<AndroidSessionStatus> {
    Err(CommandError::new(
        "screen_translate_unsupported",
        "Android Screen Translate bridge is not available here.",
    ))
}

#[cfg(not(target_os = "android"))]
pub async fn stop_session() -> CommandResult<AndroidSessionStatus> {
    Ok(AndroidSessionStatus::default())
}

#[cfg(not(target_os = "android"))]
pub async fn capture_frame() -> CommandResult<Vec<u8>> {
    Err(CommandError::new(
        "screen_translate_unsupported",
        "Android Screen Translate bridge is not available here.",
    ))
}

#[cfg(not(target_os = "android"))]
pub async fn show_result(_payload: &str) -> CommandResult<()> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub async fn show_error(_code: &str, _message: &str) -> CommandResult<()> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub async fn set_busy(_busy: bool) -> CommandResult<()> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub fn consume_trigger() -> TriggerEvent {
    TriggerEvent::default()
}

#[cfg(not(target_os = "android"))]
pub fn spawn_trigger_loop(_app: tauri::AppHandle) {}

#[cfg(not(target_os = "android"))]
pub async fn speak(_text: &str) -> CommandResult<()> {
    Err(CommandError::new(
        "screen_translate_tts_unsupported",
        "Android TTS is not available here.",
    ))
}

#[cfg(not(target_os = "android"))]
pub fn anki_available() -> bool {
    false
}

#[cfg(not(target_os = "android"))]
pub async fn anki_share(_card: &AnkiCardInput) -> CommandResult<()> {
    Err(CommandError::new(
        "screen_translate_anki_unsupported",
        "AnkiDroid Share Intent is only available on Android.",
    ))
}

#[cfg(not(target_os = "android"))]
#[allow(clippy::too_many_arguments)]
pub async fn sync_config(
    _crop: CropRect,
    _furigana_mode: FuriganaMode,
    _translation_position: TranslationPosition,
    _show_grammar: bool,
    _auto_mode: bool,
    _auto_paused: bool,
    _auto_interval_ms: u32,
    _auto_settle_ms: u32,
    _language: &str,
    _game_id: Option<&str>,
    _game_title: Option<&str>,
) -> CommandResult<()> {
    Ok(())
}
