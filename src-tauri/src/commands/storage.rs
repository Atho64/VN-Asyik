//! Tauri commands for local storage breakdown and safe cache cleanup.

use tauri::{AppHandle, Manager, State};
use vn_core::clock::Timestamp;

use crate::commands::{CommandError, CommandResult};
use crate::state::AppState;
use crate::storage::{self, StorageCleanupResult, StorageUsageSummary};

fn now_ms() -> CommandResult<i64> {
    Timestamp::now()
        .map(Timestamp::as_millis)
        .map_err(|err| CommandError::new("clock", err.to_string()))
}

#[tauri::command]
pub async fn storage_usage_summary(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<StorageUsageSummary> {
    let cache_dir = app.path().app_cache_dir().ok();
    Ok(storage::summarize(
        state.db().pool(),
        state.data_dir(),
        cache_dir.as_deref(),
        now_ms()?,
    )
    .await)
}

#[tauri::command]
pub async fn storage_clear_vndb_cache(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<StorageCleanupResult> {
    let (freed_bytes, removed_files) =
        storage::clear_vndb_cache(state.db().pool(), state.data_dir()).await?;
    let cache_dir = app.path().app_cache_dir().ok();
    let summary = storage::summarize(
        state.db().pool(),
        state.data_dir(),
        cache_dir.as_deref(),
        now_ms()?,
    )
    .await;
    Ok(StorageCleanupResult {
        freed_bytes,
        removed_files,
        summary,
    })
}

#[tauri::command]
pub async fn storage_clear_screen_translate(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<StorageCleanupResult> {
    let (freed_bytes, removed_files) = storage::clear_screen_translate_data(state.data_dir()).await;
    let cache_dir = app.path().app_cache_dir().ok();
    let summary = storage::summarize(
        state.db().pool(),
        state.data_dir(),
        cache_dir.as_deref(),
        now_ms()?,
    )
    .await;
    Ok(StorageCleanupResult {
        freed_bytes,
        removed_files,
        summary,
    })
}

#[tauri::command]
pub async fn storage_clear_legacy_ai(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<StorageCleanupResult> {
    let (freed_bytes, removed_files) =
        storage::clear_legacy_ai_data(state.db().pool(), state.data_dir()).await?;
    let cache_dir = app.path().app_cache_dir().ok();
    let summary = storage::summarize(
        state.db().pool(),
        state.data_dir(),
        cache_dir.as_deref(),
        now_ms()?,
    )
    .await;
    Ok(StorageCleanupResult {
        freed_bytes,
        removed_files,
        summary,
    })
}

#[tauri::command]
pub async fn storage_vacuum_database(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<StorageCleanupResult> {
    let freed_bytes = storage::vacuum_database(state.db().pool(), state.data_dir()).await?;
    let cache_dir = app.path().app_cache_dir().ok();
    let summary = storage::summarize(
        state.db().pool(),
        state.data_dir(),
        cache_dir.as_deref(),
        now_ms()?,
    )
    .await;
    Ok(StorageCleanupResult {
        freed_bytes,
        removed_files: 0,
        summary,
    })
}

#[tauri::command]
pub async fn storage_clear_temp_cache(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<StorageCleanupResult> {
    let cache_dir = app.path().app_cache_dir().ok();
    let (freed_bytes, removed_files) = storage::clear_temp_cache(cache_dir.as_deref()).await;
    let summary = storage::summarize(
        state.db().pool(),
        state.data_dir(),
        cache_dir.as_deref(),
        now_ms()?,
    )
    .await;
    Ok(StorageCleanupResult {
        freed_bytes,
        removed_files,
        summary,
    })
}
