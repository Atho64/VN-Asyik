//! Preference commands. Values are validated against the domain enums before
//! they are stored, so a bad string never reaches the UI.

use tauri::State;
use vn_core::model::{NsfwMode, ThemeMode};

use super::{CommandError, CommandResult};
use crate::db::{models::PrefsSnapshot, queries};
use crate::state::AppState;

/// Read all preferences.
#[tauri::command]
pub async fn get_prefs(state: State<'_, AppState>) -> CommandResult<PrefsSnapshot> {
    Ok(queries::load_prefs(state.db().pool()).await?)
}

/// Set the theme mode: `dark`, `light` or `system`.
#[tauri::command]
pub async fn set_theme(state: State<'_, AppState>, value: String) -> CommandResult<PrefsSnapshot> {
    let mode = ThemeMode::parse(&value)
        .map_err(|_| CommandError::new("invalid_theme", format!("unknown theme: {value}")))?;
    queries::set_pref(state.db().pool(), "theme", mode.as_str()).await?;
    Ok(queries::load_prefs(state.db().pool()).await?)
}

/// Set the interface language tag.
#[tauri::command]
pub async fn set_language(
    state: State<'_, AppState>,
    value: String,
) -> CommandResult<PrefsSnapshot> {
    let supported = ["en", "id"];
    if !supported.contains(&value.as_str()) {
        return Err(CommandError::new(
            "invalid_language",
            format!("unsupported language: {value}"),
        ));
    }
    queries::set_pref(state.db().pool(), "language", &value).await?;
    #[cfg(target_os = "android")]
    state.screen_translate().sync_android_config(&state).await;
    Ok(queries::load_prefs(state.db().pool()).await?)
}

/// Set the NSFW art policy: `show`, `blur` or `hide`.
#[tauri::command]
pub async fn set_nsfw_mode(
    state: State<'_, AppState>,
    value: String,
) -> CommandResult<PrefsSnapshot> {
    let mode = NsfwMode::parse(&value)
        .map_err(|_| CommandError::new("invalid_nsfw", format!("unknown mode: {value}")))?;
    queries::set_pref(state.db().pool(), "nsfw", mode.as_str()).await?;
    Ok(queries::load_prefs(state.db().pool()).await?)
}

/// Turn the reduced-effects rendering mode on or off.
#[tauri::command]
pub async fn set_reduce_effects(
    state: State<'_, AppState>,
    value: bool,
) -> CommandResult<PrefsSnapshot> {
    queries::set_pref(
        state.db().pool(),
        "reduce_effects",
        if value { "true" } else { "false" },
    )
    .await?;
    Ok(queries::load_prefs(state.db().pool()).await?)
}
