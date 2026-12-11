//! Reading checkpoint commands. Journal writes never alter playtime or save files.

use std::collections::HashMap;

use tauri::State;
use vn_core::journal::{JournalDocument, JournalEntryView, JournalFormat, JournalPhoto, PhotoGap};
use vn_core::model::Game;
use vn_core::{EntityId, reading::ReadingEntry};

use super::journey::TimelineCursor;
use super::{CommandError, CommandResult};
use crate::db::{DbError, notes, queries, reading};
use crate::screenshots::{self, ScreenshotRow, ScreenshotStore};
use crate::state::AppState;

#[tauri::command]
pub async fn reading_context(
    state: State<'_, AppState>,
    game_id: String,
    offset: Option<i64>,
) -> CommandResult<reading::ReadingContext> {
    reading::context(
        state.db().pool(),
        EntityId::parse(&game_id)?,
        offset.unwrap_or(0),
    )
    .await
}

#[tauri::command]
pub async fn reading_session_context(
    state: State<'_, AppState>,
    game_id: String,
    session_id: String,
    offset: Option<i64>,
) -> CommandResult<reading::SessionReadingContext> {
    reading::session_context(
        state.db().pool(),
        EntityId::parse(&game_id)?,
        EntityId::parse(&session_id)?,
        offset.unwrap_or(0),
    )
    .await
}

#[tauri::command]
pub async fn reading_save(
    state: State<'_, AppState>,
    mut input: reading::SaveReadingInput,
) -> CommandResult<ReadingEntry> {
    // A new note may only claim the run that is open for its game right now. Edits keep
    // the id the note was created with.
    if input.id.is_none() && input.live_session_id.is_some() {
        let live = state.tracker().live_session_id(input.game_id).await;
        if live != input.live_session_id {
            return Err(CommandError::new(
                "live_session_ended",
                "That session is no longer running.",
            ));
        }
        input.session_id = None;
    }
    reading::save(state.db().pool(), state.device(), input).await
}

#[tauri::command]
pub async fn reading_delete(
    state: State<'_, AppState>,
    game_id: String,
    id: String,
    expected_updated_at: i64,
) -> CommandResult<()> {
    reading::delete(
        state.db().pool(),
        state.device(),
        EntityId::parse(&game_id)?,
        EntityId::parse(&id)?,
        expected_updated_at,
    )
    .await
}

#[tauri::command]
pub async fn global_notes_list(
    state: State<'_, AppState>,
    query: Option<String>,
    game_id: Option<String>,
    global_only: Option<bool>,
) -> CommandResult<Vec<notes::GlobalNoteView>> {
    if let Some(q) = query.as_deref()
        && q.chars().count() > 200
    {
        return Err(CommandError::new("invalid", "search query is too long"));
    }
    let game = game_id.map(|id| EntityId::parse(&id)).transpose()?;
    Ok(notes::list(
        state.db().pool(),
        query.as_deref(),
        game,
        global_only.unwrap_or(false),
    )
    .await?)
}

#[tauri::command]
pub async fn global_note_save(
    state: State<'_, AppState>,
    input: notes::SaveGlobalNoteInput,
) -> CommandResult<notes::GlobalNoteView> {
    notes::save(state.db().pool(), state.device(), input).await
}

#[tauri::command]
pub async fn global_note_set_pinned(
    state: State<'_, AppState>,
    id: String,
    pinned: bool,
) -> CommandResult<notes::GlobalNoteView> {
    notes::set_pinned(
        state.db().pool(),
        state.device(),
        EntityId::parse(&id)?,
        pinned,
    )
    .await
}

#[tauri::command]
pub async fn global_note_delete(
    state: State<'_, AppState>,
    id: String,
    expected_updated_at: Option<i64>,
) -> CommandResult<()> {
    notes::delete(
        state.db().pool(),
        state.device(),
        EntityId::parse(&id)?,
        expected_updated_at,
    )
    .await
}

/// What a journal export wrote.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalExportOutcome {
    /// False when the user cancelled the document picker.
    pub saved: bool,
    /// Suggested file name, also used by the picker.
    pub filename: String,
    /// Checkpoints in the document.
    pub entries: usize,
    /// Pinned photos embedded in the document.
    pub photos: usize,
    /// Pinned photos left out because the content setting conceals them.
    pub concealed: usize,
}

/// Export one game's journal as Markdown or HTML, resolving pinned photos from the local cache only (`AGENTS.md` §2.6 offline rule).
///
/// # Errors
/// `not_found` for an unknown game, `invalid` for an unknown format, or document write errors.
#[tauri::command]
pub async fn journal_export_file(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    format: String,
) -> CommandResult<JournalExportOutcome> {
    let format = JournalFormat::parse(&format).map_err(|err| CommandError::new("invalid", err))?;
    let pool = state.db().pool();
    let game_id = EntityId::parse(&game_id)?;
    let game = queries::get_game(pool, game_id)
        .await?
        .ok_or_else(|| CommandError::new("not_found", "game not found"))?;

    let rows = reading::list_for_export(pool, game_id).await?;

    // One read of the game's local captures/media rather than querying per checkpoint.
    let shots: HashMap<String, ScreenshotRow> = screenshots::list(pool, &game_id.to_string())
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?
        .into_iter()
        .map(|row| (row.id.clone(), row))
        .collect();
    let store = ScreenshotStore::new(state.data_dir());

    let mut entries = Vec::with_capacity(rows.len());
    let mut photos = 0_usize;
    let concealed = 0_usize;
    for row in rows {
        let photo = if row.entry.photo_image_id.is_empty() {
            None
        } else {
            let resolved = resolve_photo(&shots, &store, &row.entry.photo_image_id).await;
            if matches!(&resolved, JournalPhoto::Embedded { .. }) {
                photos += 1;
            }
            Some(resolved)
        };
        entries.push(JournalEntryView {
            date: row.date,
            time: row.time,
            played_date: row.played_date,
            note: row.entry.note,
            save_slot: row.entry.save_slot,
            route_name: row.entry.route_name,
            chapter_name: row.entry.chapter_name,
            photo,
        });
    }

    let document = JournalDocument {
        title: game.title,
        title_original: game.title_original,
        vndb_id: game.vndb_id,
        exported_on: local_today(pool).await?,
        entries,
    };
    let filename = document.file_name(format);
    let contents = document.render(format);
    let saved = crate::platform::storage::save_document_as(
        app,
        filename.clone(),
        contents,
        format.mime(),
        format.extension(),
    )
    .await?;
    Ok(JournalExportOutcome {
        saved,
        filename,
        entries: document.entries.len(),
        photos,
        concealed,
    })
}

/// One journal search hit: the checkpoint and its live parent game.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalSearchResult {
    pub entry: ReadingEntry,
    pub game: Game,
}

/// A bounded page of journal search results, newest first.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalSearchPage {
    pub results: Vec<JournalSearchResult>,
    pub has_more: bool,
}

/// Search journal checkpoints across the library, or within one game.
///
/// An empty query is an empty page, not an error: the search box clears back to
/// the feed and must not flash a failure on the way. The query is capped so a
/// paste of the whole novel cannot become a table scan with a 4 KB pattern.
///
/// # Errors
/// `invalid` for an over-long query or a bad game id, `db_error` on failure.
#[tauri::command]
pub async fn journal_search(
    state: State<'_, AppState>,
    query: String,
    game_id: Option<String>,
    before: Option<TimelineCursor>,
) -> CommandResult<JournalSearchPage> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(JournalSearchPage {
            results: Vec::new(),
            has_more: false,
        });
    }
    if query.chars().count() > 200 {
        return Err(CommandError::new("invalid", "search query is too long"));
    }
    let game = game_id.map(|id| EntityId::parse(&id)).transpose()?;
    let pool = state.db().pool();
    let before = before.map(|cursor| (cursor.ts, cursor.id.to_string()));
    let (entries, has_more) = reading::search(
        pool,
        query,
        game,
        before.as_ref().map(|(ts, id)| (*ts, id.as_str())),
    )
    .await?;
    let ids: Vec<String> = entries
        .iter()
        .map(|entry| entry.game_id.to_string())
        .collect();
    let games = queries::journey::games_by_ids(pool, &ids).await?;
    let mut results = Vec::with_capacity(entries.len());
    for entry in entries {
        // The search joins live games, so a miss is only the delete-between-queries
        // race; dropping the row is the honest read of it, as on the timeline.
        let Some(game) = games.get(&entry.game_id.to_string()) else {
            continue;
        };
        results.push(JournalSearchResult {
            entry,
            game: game.clone(),
        });
    }
    Ok(JournalSearchPage { results, has_more })
}

/// The reader's local date, from the same calendar authority the queries use.
async fn local_today(pool: &sqlx::SqlitePool) -> CommandResult<String> {
    let (today,): (String,) = sqlx::query_as("SELECT strftime('%Y-%m-%d', 'now', 'localtime')")
        .fetch_one(pool)
        .await
        .map_err(DbError::from)?;
    Ok(today)
}

/// Resolve a pinned local screenshot or video ID from the reader's `game_screenshots` store.
/// Videos are reported honestly rather than base64-inlined into Markdown/HTML documents.
async fn resolve_photo(
    shots: &HashMap<String, ScreenshotRow>,
    store: &ScreenshotStore,
    shot_id: &str,
) -> JournalPhoto {
    let Some(row) = shots.get(shot_id) else {
        return JournalPhoto::Missing(PhotoGap::Missing);
    };
    if row.source == "imported_video" {
        return JournalPhoto::Missing(PhotoGap::Video);
    }
    let mime = screenshots::mime_for_relative_path(&row.relative_path);
    if mime.starts_with("video/") {
        return JournalPhoto::Missing(PhotoGap::Video);
    }
    match store.read(&row.relative_path).await {
        Ok(bytes) => JournalPhoto::Embedded {
            data_url: super::vndb::to_data_url(&bytes, mime),
            concealed: false,
        },
        Err(_) => JournalPhoto::Missing(PhotoGap::Missing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temp store with local captures on disk.
    struct Fixture {
        store: ScreenshotStore,
        root: std::path::PathBuf,
    }

    impl Fixture {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "vn-asyik-journal-photo-{tag}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            let store = ScreenshotStore::new(&root);
            Self { store, root }
        }

        async fn write_image(&self, id: &str, bytes: &[u8]) -> ScreenshotRow {
            let relative_path = self.store.write("game-1", id, bytes).await.expect("write");
            ScreenshotRow {
                id: id.to_owned(),
                game_id: "game-1".to_owned(),
                relative_path,
                width: 1280,
                height: 720,
                captured_at: 1_700_000_000_000,
                source: "windows_window".to_owned(),
                caption: String::new(),
            }
        }

        async fn write_video(&self, id: &str, bytes: &[u8]) -> ScreenshotRow {
            let relative_path = self
                .store
                .write_with_ext("game-1", id, "mp4", bytes)
                .await
                .expect("write video");
            ScreenshotRow {
                id: id.to_owned(),
                game_id: "game-1".to_owned(),
                relative_path,
                width: 1280,
                height: 720,
                captured_at: 1_700_000_000_000,
                source: "imported_video".to_owned(),
                caption: String::new(),
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn embedded(photo: &JournalPhoto) -> (&str, bool) {
        match photo {
            JournalPhoto::Embedded {
                data_url,
                concealed,
            } => (data_url.as_str(), *concealed),
            other @ JournalPhoto::Missing(_) => {
                panic!("expected an embedded photo, got {other:?}")
            }
        }
    }

    #[tokio::test]
    async fn embeds_local_screenshot_bytes() {
        let fixture = Fixture::new("local-img");
        let row = fixture.write_image("shot-1", b"sharp").await;
        let shots = HashMap::from([(row.id.clone(), row)]);
        let photo = resolve_photo(&shots, &fixture.store, "shot-1").await;
        let (url, concealed) = embedded(&photo);
        assert!(url.starts_with("data:image/jpeg;base64,"));
        // base64("sharp")
        assert!(url.ends_with("c2hhcnA="), "image bytes: {url}");
        assert!(!concealed);
    }

    #[tokio::test]
    async fn reports_pinned_video_without_embedding() {
        let fixture = Fixture::new("local-vid");
        let row = fixture.write_video("vid-1", b"ftypmp42").await;
        let shots = HashMap::from([(row.id.clone(), row)]);
        let photo = resolve_photo(&shots, &fixture.store, "vid-1").await;
        assert_eq!(photo, JournalPhoto::Missing(PhotoGap::Video));
    }

    #[tokio::test]
    async fn an_unknown_or_missing_local_screenshot_is_reported_not_invented() {
        let fixture = Fixture::new("unknown");
        let row = fixture.write_image("shot-1", b"sharp").await;
        let relative = row.relative_path.clone();
        let shots = HashMap::from([(row.id.clone(), row)]);

        let photo = resolve_photo(&shots, &fixture.store, "shot-404").await;
        assert_eq!(photo, JournalPhoto::Missing(PhotoGap::Missing));

        fixture.store.remove(&relative).await;
        let photo = resolve_photo(&shots, &fixture.store, "shot-1").await;
        assert_eq!(photo, JournalPhoto::Missing(PhotoGap::Missing));
    }
}
