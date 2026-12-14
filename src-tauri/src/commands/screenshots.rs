//! Reader-captured screenshots: capture, list, view, delete.
//!
//! The capture itself is platform-specific and lives in `crate::screenshots`.
//! This layer only decides *what* to capture (the tracked game), turns the frame
//! into a stored file, and answers the UI.

use serde::Serialize;
use tauri::State;

use super::{CommandError, CommandResult};
use crate::screenshots::{self, ScreenshotRow, ScreenshotStore};
use crate::state::AppState;

/// One capture, as the library lists it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotCard {
    pub id: String,
    pub game_id: String,
    pub width: i64,
    pub height: i64,
    pub captured_at: i64,
    /// `windows_window` or `android_screen`.
    pub source: String,
    pub caption: String,
}

impl From<ScreenshotRow> for ScreenshotCard {
    fn from(row: ScreenshotRow) -> Self {
        Self {
            id: row.id,
            game_id: row.game_id,
            width: row.width,
            height: row.height,
            captured_at: row.captured_at,
            source: row.source,
            caption: row.caption,
        }
    }
}

/// Capture availability and platform-specific reason when unavailable (Android projection vs Windows window).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureStatus {
    /// This build can capture on this platform.
    pub supported: bool,
    /// The game a capture would be attributed to, when one is tracked.
    pub game_id: Option<String>,
    /// Why a capture would fail right now, as a stable code the UI translates.
    pub reason: Option<String>,
}

const UNSUPPORTED: &str = "screenshot_unsupported";
const NO_GAME: &str = "screenshot_no_game";

/// Report what the capture button would do.
///
/// # Errors
/// Never fails today; the signature is a command result so the UI handles one
/// shape for every capture call.
#[tauri::command]
pub async fn screenshot_status(state: State<'_, AppState>) -> CommandResult<CaptureStatus> {
    let game = capture_target(&state).await?;
    let supported = cfg!(windows) || cfg!(target_os = "android");
    Ok(CaptureStatus {
        supported,
        game_id: game.as_ref().map(|target| target.game_id.clone()),
        reason: if !supported {
            Some(UNSUPPORTED.to_owned())
        } else if game.is_none() {
            Some(NO_GAME.to_owned())
        } else {
            None
        },
    })
}

/// Capture one screenshot of the tracked game.
///
/// # Errors
/// `screenshot_no_game` when nothing is tracked, and the capture error code when
/// the frame could not be taken (see `crate::screenshots::ScreenshotError`).
#[tauri::command]
pub async fn screenshot_capture(
    state: State<'_, AppState>,
    game_id: Option<String>,
) -> CommandResult<ScreenshotCard> {
    let Some(target) = capture_target(&state).await? else {
        return Err(CommandError::new(NO_GAME, "no game is being tracked"));
    };
    verify_target(game_id.as_deref(), &target)?;

    let frame = capture_frame(target.pid).await?;
    // A consent dialog/notification can outlive the selection it was opened for.
    // Never file its image under a new game or a replacement reading session.
    if capture_target(&state).await?.as_ref() != Some(&target) {
        return Err(CommandError::new(
            "screenshot_target_changed",
            "The tracked game changed",
        ));
    }
    let game_id = target.game_id;
    let frame_width = frame.width;
    let frame_height = frame.height;
    let frame_source = frame.source;
    let jpeg = tauri::async_runtime::spawn_blocking(move || screenshots::encode_jpeg(frame))
        .await
        .map_err(|err| CommandError::new("screenshot_failed", err.to_string()))?
        .map_err(|err| capture_error(&err))?;
    let id = vn_core::ids::EntityId::new().to_string();
    let store = ScreenshotStore::new(state.data_dir());
    let relative = store
        .write(&game_id, &id, &jpeg)
        .await
        .map_err(|err| capture_error(&err))?;

    let row = ScreenshotRow {
        id,
        game_id,
        relative_path: relative,
        width: i64::from(frame_width),
        height: i64::from(frame_height),
        captured_at: now_ms()?,
        source: frame_source.to_owned(),
        caption: String::new(),
    };
    if let Err(err) = screenshots::insert(state.db().pool(), &row).await {
        store.remove(&row.relative_path).await;
        return Err(CommandError::new("db", err.to_string()));
    }
    Ok(row.into())
}

#[derive(Debug, PartialEq, Eq)]
struct CaptureTarget {
    game_id: String,
    pid: u32,
    selection_started_at: Option<i64>,
}

async fn capture_target(state: &AppState) -> CommandResult<Option<CaptureTarget>> {
    #[cfg(target_os = "android")]
    {
        let selected = crate::tracking::android::status(state.db().pool())
            .await
            .map_err(|err| CommandError::new("db", err.to_string()))?;
        Ok(if selected.active && selected.game_title.is_some() {
            selected.game_id.map(|game_id| CaptureTarget {
                game_id,
                pid: 0,
                selection_started_at: selected.started_at_ms,
            })
        } else {
            None
        })
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(state
            .tracker()
            .tracked_target()
            .await
            .map(|(game_id, pid)| CaptureTarget {
                game_id,
                pid,
                selection_started_at: None,
            }))
    }
}

fn verify_target(expected: Option<&str>, target: &CaptureTarget) -> CommandResult<()> {
    if expected.is_some_and(|game_id| game_id != target.game_id) {
        return Err(CommandError::new(
            "screenshot_target_changed",
            "The tracked game changed",
        ));
    }
    Ok(())
}

/// Every capture for one game, newest first.
///
/// # Errors
/// Database failures.
#[tauri::command]
pub async fn screenshot_list(
    state: State<'_, AppState>,
    game_id: String,
) -> CommandResult<Vec<ScreenshotCard>> {
    let rows = screenshots::list(state.db().pool(), &game_id)
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?;
    Ok(rows.into_iter().map(ScreenshotCard::from).collect())
}

/// One capture with its game, for the cross-game library.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotFeedCard {
    pub id: String,
    pub game_id: String,
    pub game_title: String,
    pub width: i64,
    pub height: i64,
    pub captured_at: i64,
    pub source: String,
    pub caption: String,
}

/// Every capture across the library, newest first.
///
/// Bounded rather than unlimited: a reader with thousands of shots scrolls, and
/// an unbounded list would build a payload of every row before the first tile
/// paints.
///
/// # Errors
/// Database failures.
#[tauri::command]
pub async fn screenshot_list_all(
    state: State<'_, AppState>,
) -> CommandResult<Vec<ScreenshotFeedCard>> {
    const LIMIT: i64 = 500;
    let rows = screenshots::list_all(state.db().pool(), LIMIT)
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?;
    Ok(rows
        .into_iter()
        .map(|row| ScreenshotFeedCard {
            id: row.id,
            game_id: row.game_id,
            game_title: row.game_title,
            width: row.width,
            height: row.height,
            captured_at: row.captured_at,
            source: row.source,
            caption: row.caption,
        })
        .collect())
}

/// One capture's metadata together with its data URL for journal thumbnails.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotMedia {
    pub shot: ScreenshotCard,
    pub data_url: String,
}

/// One capture as a data URL, ready for `<img>` or `<video>`.
///
/// The webview has no filesystem access, and granting it one for this would give
/// it far more than the feature needs.
///
/// # Errors
/// `not_found` for an unknown or deleted shot, `io` when the file is gone.
#[tauri::command]
pub async fn screenshot_image(state: State<'_, AppState>, id: String) -> CommandResult<String> {
    let row = screenshots::get(state.db().pool(), &id)
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?
        .ok_or_else(|| CommandError::new("not_found", "that screenshot is gone"))?;
    let store = ScreenshotStore::new(state.data_dir());
    let bytes = store
        .read(&row.relative_path)
        .await
        .map_err(|err| capture_error(&err))?;
    let mime = screenshots::mime_for_relative_path(&row.relative_path);
    tauri::async_runtime::spawn_blocking(move || media_data_url(mime, &bytes))
        .await
        .map_err(|err| CommandError::new("io", err.to_string()))
}

/// One capture's metadata and data URL in a single call for journal attachments.
///
/// # Errors
/// `not_found` for an unknown or deleted shot, `io` when the file is gone.
#[tauri::command]
pub async fn screenshot_media(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<ScreenshotMedia> {
    let row = screenshots::get(state.db().pool(), &id)
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?
        .ok_or_else(|| CommandError::new("not_found", "that screenshot is gone"))?;
    let store = ScreenshotStore::new(state.data_dir());
    let bytes = store
        .read(&row.relative_path)
        .await
        .map_err(|err| capture_error(&err))?;
    let mime = screenshots::mime_for_relative_path(&row.relative_path);
    let data_url = tauri::async_runtime::spawn_blocking(move || media_data_url(mime, &bytes))
        .await
        .map_err(|err| CommandError::new("io", err.to_string()))?;
    Ok(ScreenshotMedia {
        shot: row.into(),
        data_url,
    })
}

const MAX_IMPORT_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMPORT_VIDEO_BYTES: u64 = 100 * 1024 * 1024;
const MAX_IMPORT_BATCH: usize = 20;
const MAX_CAPTION_CHARS: usize = 300;

/// Import one or more user-selected screenshots (PNG/JPEG/WebP) or videos
/// (MP4/WebM/MOV/MKV) into a game's local media gallery.
///
/// # Errors
/// `not_found` when the game does not exist, `file_too_large` past size caps,
/// `invalid_file` for unsupported formats, `document` on unreadable paths, or DB failure.
#[tauri::command]
pub async fn screenshot_import(
    state: State<'_, AppState>,
    game_id: String,
    paths: Vec<String>,
) -> CommandResult<Vec<ScreenshotCard>> {
    let parsed_id = vn_core::ids::EntityId::parse(&game_id)?;
    let pool = state.db().pool();
    let Some(_) = crate::db::queries::get_game(pool, parsed_id).await? else {
        return Err(CommandError::new("not_found", "game not found"));
    };

    if paths.is_empty() {
        return Ok(Vec::new());
    }
    if paths.len() > MAX_IMPORT_BATCH {
        return Err(CommandError::new(
            "invalid",
            format!("Import at most {MAX_IMPORT_BATCH} files at once"),
        ));
    }

    let store = ScreenshotStore::new(state.data_dir());
    let game_key = parsed_id.to_string();
    let mut imported = Vec::with_capacity(paths.len());

    for path in paths {
        let resolved = tauri::async_runtime::spawn_blocking(move || {
            crate::platform::storage::resolve_document_uri(&path)
        })
        .await
        .map_err(|err| CommandError::new("document", err.to_string()))?
        .map_err(|err| CommandError::new("document", err))?;

        let meta = tokio::fs::metadata(resolved.path())
            .await
            .map_err(|err| CommandError::new("document", err.to_string()))?;
        if meta.len() > MAX_IMPORT_VIDEO_BYTES {
            return Err(CommandError::new(
                "file_too_large",
                "File exceeds 100 MiB limit",
            ));
        }

        let display_name = resolved.display_name().to_owned();
        let bytes = tokio::fs::read(resolved.path())
            .await
            .map_err(|err| CommandError::new("document", err.to_string()))?;
        drop(resolved);

        let id = vn_core::ids::EntityId::new().to_string();
        let captured_at = now_ms()?;

        let row = if let Some(video_ext) = screenshots::detect_video_ext(&bytes, &display_name) {
            let relative = store
                .write_with_ext(&game_key, &id, video_ext, &bytes)
                .await
                .map_err(|err| capture_error(&err))?;
            ScreenshotRow {
                id,
                game_id: game_key.clone(),
                relative_path: relative,
                width: 1280,
                height: 720,
                captured_at,
                source: "imported_video".to_owned(),
                caption: String::new(),
            }
        } else {
            if bytes.len() as u64 > MAX_IMPORT_IMAGE_BYTES {
                return Err(CommandError::new(
                    "file_too_large",
                    "Image exceeds 32 MiB limit",
                ));
            }
            let (jpeg, width, height) = tauri::async_runtime::spawn_blocking(move || {
                screenshots::encode_imported_image(&bytes)
            })
            .await
            .map_err(|err| CommandError::new("invalid_file", err.to_string()))?
            .map_err(|_| {
                CommandError::new(
                    "invalid_file",
                    "Choose a PNG, JPEG, WebP image or MP4/WebM/MOV/MKV video",
                )
            })?;
            let relative = store
                .write(&game_key, &id, &jpeg)
                .await
                .map_err(|err| capture_error(&err))?;
            ScreenshotRow {
                id,
                game_id: game_key.clone(),
                relative_path: relative,
                width: i64::from(width),
                height: i64::from(height),
                captured_at,
                source: "imported_image".to_owned(),
                caption: String::new(),
            }
        };

        if let Err(err) = screenshots::insert(pool, &row).await {
            store.remove(&row.relative_path).await;
            return Err(CommandError::new("db", err.to_string()));
        }
        imported.push(ScreenshotCard::from(row));
    }

    Ok(imported)
}

/// Update the optional caption on a screenshot or imported video.
///
/// # Errors
/// `not_found` when the capture does not exist, or DB failure.
#[tauri::command]
pub async fn screenshot_update_caption(
    state: State<'_, AppState>,
    id: String,
    caption: String,
) -> CommandResult<()> {
    let trimmed: String = caption.trim().chars().take(MAX_CAPTION_CHARS).collect();
    let updated = screenshots::update_caption(state.db().pool(), &id, &trimmed)
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?;
    if !updated {
        return Err(CommandError::new("not_found", "that screenshot is gone"));
    }
    Ok(())
}

/// Open a stored screenshot or imported video with the OS default viewer/player.
///
/// Useful when an imported video uses a codec (such as HEVC/H.265 or MKV) that
/// the embedded `WebView` cannot decode natively.
///
/// # Errors
/// `not_found` when the capture does not exist, `io` when the path is invalid,
/// or `open_failed` when the OS opener rejects it.
#[tauri::command]
pub async fn screenshot_open_file(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<()> {
    use tauri_plugin_opener::OpenerExt as _;

    let row = screenshots::get(state.db().pool(), &id)
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?
        .ok_or_else(|| CommandError::new("not_found", "that screenshot is gone"))?;
    let store = ScreenshotStore::new(state.data_dir());
    let path = store
        .resolve(&row.relative_path)
        .ok_or_else(|| CommandError::new("io", "the path is not a capture"))?;
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|err| CommandError::new("open_failed", err.to_string()))
}

/// Save the image currently painted by a screenshot surface through the native picker.
#[tauri::command]
pub async fn screenshot_save(
    app: tauri::AppHandle,
    data_url: String,
    filename: String,
) -> CommandResult<bool> {
    let bytes = tauri::async_runtime::spawn_blocking(move || screenshots::export::png(&data_url))
        .await
        .map_err(|err| CommandError::new("image", err.to_string()))??;
    crate::platform::storage::save_image(app, screenshots::export::filename(&filename), bytes).await
}

/// Copy the painted screenshot to the desktop clipboard, without granting webview clipboard access.
#[tauri::command]
pub async fn screenshot_copy(app: tauri::AppHandle, data_url: String) -> CommandResult<()> {
    #[cfg(desktop)]
    {
        use tauri_plugin_clipboard_manager::ClipboardExt as _;
        tauri::async_runtime::spawn_blocking(move || {
            let pixels = screenshots::export::decode(&data_url)?.into_rgba8();
            let (width, height) = pixels.dimensions();
            let image = tauri::image::Image::new_owned(pixels.into_raw(), width, height);
            app.clipboard()
                .write_image(&image)
                .map_err(|err| CommandError::new("clipboard", err.to_string()))
        })
        .await
        .map_err(|err| CommandError::new("clipboard", err.to_string()))?
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, data_url);
        Err(CommandError::new(
            "unsupported_platform",
            "Image clipboard copy is available on desktop",
        ))
    }
}

/// Delete one capture.
///
/// The row is tombstoned before the file is removed: a missing file is harmless,
/// a row pointing at nothing is an error the UI would have to explain.
///
/// # Errors
/// Database failures.
#[tauri::command]
pub async fn screenshot_delete(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let row = screenshots::get(state.db().pool(), &id)
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?;
    screenshots::soft_delete(state.db().pool(), &id)
        .await
        .map_err(|err| CommandError::new("db", err.to_string()))?;
    if let Some(row) = row {
        ScreenshotStore::new(state.data_dir())
            .remove(&row.relative_path)
            .await;
    }
    Ok(())
}

/// Take one frame on this platform.
async fn capture_frame(pid: u32) -> CommandResult<screenshots::Captured> {
    #[cfg(windows)]
    {
        // The capture owns COM objects and must create and drop them on one
        // thread, so it runs on a blocking worker rather than the async pool.
        tauri::async_runtime::spawn_blocking(move || {
            crate::screenshots::windows::capture_game_window(pid)
        })
        .await
        .map_err(|err| CommandError::new("screenshot_failed", err.to_string()))?
        .map_err(|err| capture_error(&err))
    }
    #[cfg(target_os = "linux")]
    {
        // A fresh X connection per capture; it is a rare user action, so there is
        // nothing worth keeping open between shots.
        tauri::async_runtime::spawn_blocking(move || {
            crate::screenshots::linux::capture_game_window(pid)
        })
        .await
        .map_err(|err| CommandError::new("screenshot_failed", err.to_string()))?
        .map_err(|err| capture_error(&err))
    }
    #[cfg(target_os = "android")]
    {
        let _ = pid;
        let reply = crate::screenshots::android::capture().await?;
        let data_url = reply.data_url.ok_or_else(|| {
            CommandError::new("screenshot_failed", "Android capture returned no image")
        })?;
        tauri::async_runtime::spawn_blocking(move || {
            let image = screenshots::export::decode(&data_url)?;
            Ok(screenshots::Captured {
                width: image.width(),
                height: image.height(),
                rgba: image.into_rgba8().into_raw(),
                source: "android_projection",
            })
        })
        .await
        .map_err(|_| CommandError::new("screenshot_failed", "Android capture decoding failed"))?
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
    {
        let _ = pid;
        Err(CommandError::new(
            "screenshot_unsupported",
            "capture is not available on this platform",
        ))
    }
}

fn capture_error(error: &screenshots::ScreenshotError) -> CommandError {
    let code = match error {
        screenshots::ScreenshotError::Unsupported => "screenshot_unsupported",
        screenshots::ScreenshotError::WindowUnavailable => "screenshot_window_unavailable",
        screenshots::ScreenshotError::Protected => "screenshot_protected",
        screenshots::ScreenshotError::Timeout => "screenshot_timeout",
        screenshots::ScreenshotError::Encode(_) => "screenshot_encode",
        screenshots::ScreenshotError::Io(_) => "screenshot_io",
    };
    CommandError::new(code, error.to_string())
}

fn media_data_url(mime: &str, bytes: &[u8]) -> String {
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{mime};base64,{encoded}")
}

fn now_ms() -> CommandResult<i64> {
    vn_core::clock::Timestamp::now()
        .map(vn_core::clock::Timestamp::as_millis)
        .map_err(|err| CommandError::new("clock", err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_scoped_capture_refuses_another_game() {
        let target = CaptureTarget {
            game_id: "current".to_owned(),
            pid: 42,
            selection_started_at: None,
        };
        assert!(verify_target(Some("current"), &target).is_ok());
        assert!(verify_target(None, &target).is_ok());
        assert_eq!(
            verify_target(Some("previous"), &target).unwrap_err().code,
            "screenshot_target_changed"
        );
    }

    #[test]
    fn a_capture_path_cannot_escape_its_directory() {
        let store = ScreenshotStore::new(std::path::Path::new("C:/data"));
        assert!(store.resolve("screenshots/game/shot.jpg").is_some());
        for bad in [
            "screenshots/../shot.jpg",
            "screenshots/game/../../x.jpg",
            "screenshots/game/sub/shot.jpg",
            "covers/game/shot.jpg",
            "screenshots/game\\shot.jpg",
            "screenshots/game/C:/shot.jpg",
            "",
        ] {
            assert!(store.resolve(bad).is_none(), "{bad} should be refused");
        }
    }

    #[test]
    fn a_capture_path_is_relative_and_sanitised() {
        assert_eq!(
            ScreenshotStore::relative("01a1/../x", "id:1"),
            "screenshots/01a1____x/id_1.jpg"
        );
    }
}
