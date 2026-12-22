//! `JSON` backup export and import with schema versioning.

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::State;
use vn_core::clock::Timestamp;
use vn_core::migration::{BACKUP_FORMAT, BackupHeader, MAX_READABLE_SCHEMA, MigrationError};
use vn_core::model::{NsfwMode, ThemeMode};

use super::{CommandError, CommandResult};
use crate::db::{DbError, models::PrefsSnapshot, queries};
use crate::state::AppState;

/// The full contents of a backup file.
#[derive(Debug, Serialize, Deserialize)]
pub struct BackupFile {
    /// Format and schema declaration. Validated before any rows are used.
    pub header: BackupHeader,
    /// Every live game.
    pub games: Vec<vn_core::model::Game>,
    /// Every live route (`default` allows importing backups created before routes existed, leaving `route_id = NULL`).
    #[serde(default)]
    pub routes: Vec<vn_core::model::Route>,
    /// Every live chapter.
    pub chapters: Vec<vn_core::model::Chapter>,
    /// Every live session.
    pub sessions: Vec<vn_core::model::PlaySession>,
    /// Every live ending.
    pub endings: Vec<vn_core::model::Ending>,
    /// Reading checkpoints, including tombstones so deleted notes stay deleted.
    #[serde(default)]
    pub reading_entries: Vec<vn_core::reading::ReadingEntry>,
    /// Global and cross-game notes, including tombstones.
    #[serde(default)]
    pub global_notes: Vec<vn_core::reading::GlobalNote>,
    /// Custom reading goals, including tombstones.
    #[serde(default)]
    pub reading_goals: Vec<vn_core::goals::ReadingGoal>,
    /// Achievement unlocks (monotonic). Absent in pre-achievement backups.
    #[serde(default)]
    pub achievement_unlocks: Vec<vn_core::achievements::AchievementUnlock>,
    /// User-curated collections, including tombstones. Absent in older backups.
    #[serde(default)]
    pub collections: Vec<vn_core::collections::Collection>,
    /// Collection membership, including tombstones. Absent in older backups.
    #[serde(default)]
    pub collection_items: Vec<vn_core::collections::CollectionItem>,
    /// Preferences at export time.
    pub prefs: PrefsSnapshot,
    /// Appearance at export time (accent, theme, wallpaper path, tint).
    /// Absent in older backups, which restores as the default appearance.
    /// The wallpaper itself is a file path, never bytes: a device without
    /// that file restores everything except the background image.
    #[serde(default)]
    pub appearance: super::appearance::Stored,
}

/// Build the backup payload without touching the filesystem.
///
/// The frontend owns file placement via a save dialog, so this stays a pure
/// data command that is trivially testable.
#[tauri::command]
pub async fn export_backup(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<BackupFile> {
    let payload = collect_backup(state.db().pool()).await?;
    // Producing the payload is the backend seam for "a backup was made"; the
    // picker-based export marks only after a successful save instead.
    crate::commands::achievements::note_backup_made(state.db().pool()).await?;
    crate::commands::achievements::refresh_quietly(&app, state.db().pool(), state.device()).await;
    Ok(payload)
}

/// Read every live row into a backup payload (no marker side effects).
async fn collect_backup(pool: &SqlitePool) -> CommandResult<BackupFile> {
    let (
        games,
        routes,
        chapters,
        sessions,
        endings,
        reading_entries,
        global_notes,
        reading_goals,
        achievement_unlocks,
        collections,
        collection_items,
        prefs,
    ) = tokio::try_join!(
        queries::list_games(pool),
        queries::list_all_live_routes(pool),
        queries::list_all_live_chapters(pool),
        queries::list_all_live_sessions(pool),
        queries::list_all_live_endings(pool),
        crate::db::reading::list_all_for_live_games(pool),
        crate::db::notes::list_all_including_deleted(pool),
        crate::db::goals::list_all_including_deleted(pool),
        crate::db::achievements::list_all_including_deleted(pool),
        crate::db::collections::list_all_including_deleted(pool),
        crate::db::collections::list_items_including_deleted(pool),
        queries::load_prefs(pool),
    )?;

    let created_at = Timestamp::now()?;
    Ok(BackupFile {
        header: BackupHeader {
            format: BACKUP_FORMAT,
            schema_version: vn_core::migration::SCHEMA_VERSION,
            created_at_ms: created_at.as_millis(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
        },
        games,
        routes,
        chapters,
        sessions,
        endings,
        reading_entries,
        global_notes,
        reading_goals,
        achievement_unlocks,
        collections,
        collection_items,
        prefs,
        appearance: super::appearance::load(pool).await,
    })
}

/// Result of an import.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ImportSummary {
    /// Games written.
    pub games: usize,
    /// Routes written.
    pub routes: usize,
    /// Chapters written.
    pub chapters: usize,
    /// Sessions written (new ids only).
    pub sessions: usize,
    /// Endings written.
    pub endings: usize,
    pub reading_entries: usize,
    pub global_notes: usize,
    pub reading_goals: usize,
    pub achievement_unlocks: usize,
    pub collections: usize,
    pub collection_items: usize,
    /// Sessions skipped because their id already existed (append-only rule).
    pub sessions_skipped: usize,
}

/// Save a backup through the platform document picker, including Android content URIs.
#[tauri::command]
pub async fn export_backup_file(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<bool> {
    let payload = collect_backup(state.db().pool()).await?;
    let filename = format!("vn-asyik-backup-{}.json", payload.header.created_at_ms);
    let contents = serde_json::to_string_pretty(&payload)
        .map_err(|err| CommandError::new("backup", err.to_string()))?;
    let saved = crate::platform::storage::save_document(app.clone(), filename, contents).await?;
    // A cancelled picker is not a backup; mark only a successful save.
    if saved {
        crate::commands::achievements::note_backup_made(state.db().pool()).await?;
        crate::commands::achievements::refresh_quietly(&app, state.db().pool(), state.device())
            .await;
    }
    Ok(saved)
}

/// Read a user-selected backup; cancellation leaves the library untouched.
#[tauri::command]
pub async fn import_backup_file(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Option<ImportSummary>> {
    let Some(contents) = crate::platform::storage::open_document(app.clone()).await? else {
        return Ok(None);
    };
    let payload = serde_json::from_str(&contents)
        .map_err(|_| CommandError::new("invalid_backup", "Choose a VN Asyik backup JSON file"))?;
    import_backup(app, state, payload).await.map(Some)
}

/// Import a backup payload.
///
/// Existing rows are upserted by id; sessions are append-only, so duplicates are
/// skipped rather than overwritten. A newer schema is refused outright.
#[tauri::command]
pub async fn import_backup(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    payload: BackupFile,
) -> CommandResult<ImportSummary> {
    let summary = import_payload(state.db().pool(), &payload).await?;
    // Imported history can earn achievements retroactively.
    crate::commands::achievements::refresh_quietly(&app, state.db().pool(), state.device()).await;
    Ok(summary)
}

/// Restore one backup atomically, including its preferences.
///
/// Validation or storage failure rolls back every row, including earlier
/// overwrites. Runtime tracking state, credentials and device identity stay local.
pub async fn import_payload(
    pool: &SqlitePool,
    payload: &BackupFile,
) -> CommandResult<ImportSummary> {
    payload.header.validate().map_err(|err| match err {
        MigrationError::BackupTooNew { found, max } => CommandError::new(
            "backup_too_new",
            format!("backup schema {found} is newer than this app supports ({max})"),
        ),
        other => CommandError::new("invalid_backup", other.to_string()),
    })?;

    if payload.header.schema_version > MAX_READABLE_SCHEMA {
        return Err(CommandError::new(
            "backup_too_new",
            "backup was written by a newer version",
        ));
    }

    let theme = ThemeMode::parse(&payload.prefs.theme)
        .map_err(|_| CommandError::new("invalid_theme", "unknown theme"))?;
    let nsfw = NsfwMode::parse(&payload.prefs.nsfw)
        .map_err(|_| CommandError::new("invalid_nsfw", "unknown nsfw mode"))?;
    if !["en", "id"].contains(&payload.prefs.language.as_str()) {
        return Err(CommandError::new(
            "invalid_language",
            "unsupported language",
        ));
    }
    if payload.sessions.iter().any(|session| session.afk_ms < 0) {
        return Err(CommandError::new(
            "invalid_backup",
            "session idle time cannot be negative",
        ));
    }
    super::appearance::validate_backup(&payload.appearance)?;

    let mut tx = pool.begin().await.map_err(DbError::from)?;
    let mut summary = ImportSummary {
        games: 0,
        routes: 0,
        chapters: 0,
        sessions: 0,
        endings: 0,
        reading_entries: 0,
        global_notes: 0,
        reading_goals: 0,
        achievement_unlocks: 0,
        collections: 0,
        collection_items: 0,
        sessions_skipped: 0,
    };

    for game in &payload.games {
        queries::upsert_game(&mut *tx, game).await?;
        summary.games += 1;
    }
    // Routes before the children that reference them, or a chapter could name a
    // route row that does not exist yet.
    for route in &payload.routes {
        queries::upsert_route(&mut *tx, route).await?;
        summary.routes += 1;
    }
    for chapter in &payload.chapters {
        queries::upsert_chapter(&mut *tx, chapter).await?;
        summary.chapters += 1;
    }
    for ending in &payload.endings {
        queries::upsert_ending(&mut *tx, ending).await?;
        summary.endings += 1;
    }
    for session in &payload.sessions {
        // Sessions are append-only and deduplicate by UUID (`Ok(false)`), keeping corrupt-row errors separate.
        match queries::insert_session(&mut *tx, session).await {
            Ok(true) => summary.sessions += 1,
            Ok(false) => summary.sessions_skipped += 1,
            Err(other) => return Err(other.into()),
        }
    }

    import_journal_and_extras(&mut tx, payload, &mut summary).await?;

    queries::set_pref(&mut *tx, "theme", theme.as_str()).await?;
    queries::set_pref(&mut *tx, "nsfw", nsfw.as_str()).await?;
    queries::set_pref(&mut *tx, "language", &payload.prefs.language).await?;
    queries::set_pref(
        &mut *tx,
        "reduce_effects",
        if payload.prefs.reduce_effects {
            "true"
        } else {
            "false"
        },
    )
    .await?;
    super::appearance::store_tx(&mut tx, &payload.appearance).await?;
    tx.commit().await.map_err(DbError::from)?;

    Ok(summary)
}

/// Write the journal, notes, goals and achievement rows of a backup.
async fn import_journal_and_extras(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    payload: &BackupFile,
    summary: &mut ImportSummary,
) -> CommandResult<()> {
    for entry in &payload.reading_entries {
        crate::db::reading::upsert(&mut **tx, entry).await?;
        summary.reading_entries += 1;
    }
    for note in &payload.global_notes {
        crate::db::notes::upsert(&mut **tx, note).await?;
        summary.global_notes += 1;
    }
    for goal in &payload.reading_goals {
        crate::db::goals::upsert(&mut **tx, goal).await?;
        summary.reading_goals += 1;
    }
    for unlock in &payload.achievement_unlocks {
        unlock
            .validate()
            .map_err(|err| CommandError::new("invalid_backup", err))?;
        crate::db::achievements::upsert(&mut **tx, unlock).await?;
        summary.achievement_unlocks += 1;
    }
    for collection in &payload.collections {
        let mut normalized = collection.clone();
        normalized
            .validate()
            .map_err(|err| CommandError::new("invalid_backup", err))?;
        crate::db::collections::upsert(&mut **tx, &normalized).await?;
        summary.collections += 1;
    }
    for item in &payload.collection_items {
        crate::db::collections::upsert_item(&mut **tx, item).await?;
        summary.collection_items += 1;
    }
    Ok(())
}
