//! Local storage inspection and safe cache cleanup (Desktop + Android).
//!
//! Protected user data (`games`, `play_sessions`, `reading_entries`,
//! `global_notes`, `reading_goals`, `collections`, `achievement_unlocks`,
//! `covers/custom/`, `screenshots/<game_uuid>/`, credentials) is never deleted
//! by any cleanup helper in this module.

use std::path::{Path, PathBuf};

use serde::Serialize;
use sqlx::SqlitePool;

/// Per-category local storage breakdown shown in Settings > Storage.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsageSummary {
    pub total_bytes: u64,
    pub database_bytes: u64,
    pub vndb_cache_images_bytes: u64,
    pub vndb_cache_image_files: u64,
    pub user_media_bytes: u64,
    pub user_media_files: u64,
    pub screen_translate_bytes: u64,
    pub temp_cache_bytes: u64,
    pub legacy_ai_bytes: u64,
    pub legacy_ai_present: bool,
    pub expired_vndb_cache_rows: u64,
}

/// Outcome of a user-confirmed cleanup action.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCleanupResult {
    pub freed_bytes: u64,
    pub removed_files: u64,
    pub summary: StorageUsageSummary,
}

/// Dormant `SQLite` tables from the archived AI stack. Their schemas stay intact
/// so `sqlx` migration checksums remain valid; only their rows may be cleared.
const DORMANT_AI_TABLES: [&str; 4] = [
    "chat_messages",
    "chat_threads",
    "script_compaction",
    "script_documents",
];

/// Compute a full storage usage summary across `data_dir` and optional `cache_dir`.
pub async fn summarize(
    pool: &SqlitePool,
    data_dir: &Path,
    cache_dir: Option<&Path>,
    now_ms: i64,
) -> StorageUsageSummary {
    let data = data_dir.to_path_buf();
    let cache = cache_dir.map(Path::to_path_buf);
    let mut summary = tokio::task::spawn_blocking(move || scan_disk(&data, cache.as_deref()))
        .await
        .unwrap_or_default();

    let expired: Option<(i64,)> =
        sqlx::query_as("SELECT COUNT(*) FROM vndb_cache WHERE expires_at < ?")
            .bind(now_ms)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
    summary.expired_vndb_cache_rows = expired.and_then(|(n,)| u64::try_from(n).ok()).unwrap_or(0);

    // Check if dormant AI tables still hold rows even after orphaned files are removed.
    if !summary.legacy_ai_present {
        for table in DORMANT_AI_TABLES {
            if table_has_rows(pool, table).await {
                summary.legacy_ai_present = true;
                break;
            }
        }
    }

    summary.total_bytes = summary
        .database_bytes
        .saturating_add(summary.vndb_cache_images_bytes)
        .saturating_add(summary.user_media_bytes)
        .saturating_add(summary.screen_translate_bytes)
        .saturating_add(summary.temp_cache_bytes)
        .saturating_add(summary.legacy_ai_bytes);

    summary
}

fn scan_disk(data_dir: &Path, cache_dir: Option<&Path>) -> StorageUsageSummary {
    let mut summary = StorageUsageSummary::default();

    // 1. Primary SQLite database + WAL/SHM sidecars.
    for name in [
        "vn-tracker.sqlite",
        "vn-tracker.sqlite-wal",
        "vn-tracker.sqlite-shm",
    ] {
        if let Ok(meta) = std::fs::metadata(data_dir.join(name)) {
            summary.database_bytes = summary.database_bytes.saturating_add(meta.len());
        }
    }

    // 2. Covers: flat files are VNDB cache; `covers/custom/` is protected user media.
    let covers_dir = data_dir.join("covers");
    let (flat_cover_bytes, flat_cover_files) = flat_files_size(&covers_dir);
    let (custom_cover_bytes, custom_cover_files) = dir_tree_size(&covers_dir.join("custom"));

    // 3. Screenshots: flat files (`sf*.jpg`) are VNDB cache; subdirectories (`<game_uuid>/`) are user captures.
    let screenshots_dir = data_dir.join("screenshots");
    let (flat_shot_bytes, flat_shot_files) = flat_files_size(&screenshots_dir);
    let (user_shot_bytes, user_shot_files) = subdirs_size(&screenshots_dir);

    summary.vndb_cache_images_bytes = flat_cover_bytes.saturating_add(flat_shot_bytes);
    summary.vndb_cache_image_files = flat_cover_files.saturating_add(flat_shot_files);
    summary.user_media_bytes = custom_cover_bytes.saturating_add(user_shot_bytes);
    summary.user_media_files = custom_cover_files.saturating_add(user_shot_files);

    // 4. Screen Translate models, dictionaries, and on-demand Windows ONNX runtime.
    let (st_bytes, _) = dir_tree_size(&data_dir.join("screen-translate"));
    summary.screen_translate_bytes = st_bytes;

    // 5. Temp & WebView cache.
    if let Some(cache) = cache_dir {
        for sub in ["picked", "transfers"] {
            let (bytes, _) = dir_tree_size(&cache.join(sub));
            summary.temp_cache_bytes = summary.temp_cache_bytes.saturating_add(bytes);
        }
        // Windows WebView2 lives under LocalAppData/<identifier>/EBWebView/Default/{Cache,Code Cache}.
        #[cfg(target_os = "windows")]
        {
            if let Some(local_root) = cache.parent() {
                let webview_default = local_root.join("EBWebView").join("Default");
                for sub in ["Cache", "Code Cache"] {
                    let (bytes, _) = dir_tree_size(&webview_default.join(sub));
                    summary.temp_cache_bytes = summary.temp_cache_bytes.saturating_add(bytes);
                }
            }
        }
    }

    // 6. Legacy orphaned AI files left from pre-archival versions.
    let legacy_dirs = ["models", "companion"];
    for dir_name in legacy_dirs {
        let path = data_dir.join(dir_name);
        if path.exists() {
            summary.legacy_ai_present = true;
            let (bytes, _) = dir_tree_size(&path);
            summary.legacy_ai_bytes = summary.legacy_ai_bytes.saturating_add(bytes);
        }
    }
    for file_name in [
        "vndb-catalog.sqlite",
        "vndb-catalog.sqlite-wal",
        "vndb-catalog.sqlite-shm",
    ] {
        let path = data_dir.join(file_name);
        if let Ok(meta) = std::fs::metadata(&path) {
            summary.legacy_ai_present = true;
            summary.legacy_ai_bytes = summary.legacy_ai_bytes.saturating_add(meta.len());
        }
    }

    summary
}

/// Clear disposable VNDB cache rows and flat cached cover/screenshot images.
/// Never touches `covers/custom/` or `screenshots/<game_uuid>/`.
pub async fn clear_vndb_cache(
    pool: &SqlitePool,
    data_dir: &Path,
) -> Result<(u64, u64), crate::db::DbError> {
    let data = data_dir.to_path_buf();
    let (freed_bytes, removed_files) = tokio::task::spawn_blocking(move || {
        let (b1, f1) = delete_flat_files(&data.join("covers"));
        let (b2, f2) = delete_flat_files(&data.join("screenshots"));
        (b1.saturating_add(b2), f1.saturating_add(f2))
    })
    .await
    .unwrap_or((0, 0));

    let _ = sqlx::query("DELETE FROM vndb_cache").execute(pool).await?;
    let _ = sqlx::query("DELETE FROM vndb_screenshots")
        .execute(pool)
        .await?;
    let _ = sqlx::query("UPDATE vndb_images SET local_path = NULL, blur_path = NULL")
        .execute(pool)
        .await?;

    Ok((freed_bytes, removed_files))
}

/// Remove downloaded Screen Translate OCR models, dictionaries, and on-demand runtime.
pub async fn clear_screen_translate_data(data_dir: &Path) -> (u64, u64) {
    let data = data_dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let root = data.join("screen-translate");
        let mut freed = 0u64;
        let mut removed = 0u64;
        for sub in ["models", "dictionaries", "runtime"] {
            let (b, f) = delete_dir_tree(&root.join(sub));
            freed = freed.saturating_add(b);
            removed = removed.saturating_add(f);
        }
        (freed, removed)
    })
    .await
    .unwrap_or((0, 0))
}

/// Remove orphaned legacy AI files (`models/`, `companion/`, `vndb-catalog.sqlite*`)
/// and clear rows inside dormant AI tables without altering table schemas.
pub async fn clear_legacy_ai_data(
    pool: &SqlitePool,
    data_dir: &Path,
) -> Result<(u64, u64), crate::db::DbError> {
    let data = data_dir.to_path_buf();
    let (freed_bytes, removed_files) = tokio::task::spawn_blocking(move || {
        let mut freed = 0u64;
        let mut removed = 0u64;
        for dir_name in ["models", "companion"] {
            let (b, f) = delete_dir_tree(&data.join(dir_name));
            freed = freed.saturating_add(b);
            removed = removed.saturating_add(f);
        }
        for file_name in [
            "vndb-catalog.sqlite",
            "vndb-catalog.sqlite-wal",
            "vndb-catalog.sqlite-shm",
        ] {
            let path = data.join(file_name);
            if let Ok(meta) = std::fs::metadata(&path)
                && std::fs::remove_file(&path).is_ok()
            {
                freed = freed.saturating_add(meta.len());
                removed = removed.saturating_add(1);
            }
        }
        (freed, removed)
    })
    .await
    .unwrap_or((0, 0));

    for table in DORMANT_AI_TABLES {
        if table_exists(pool, table).await {
            let sql = sqlx::AssertSqlSafe(format!("DELETE FROM {table}"));
            let _ = sqlx::query(sql).execute(pool).await;
        }
    }

    Ok((freed_bytes, removed_files))
}

/// Truncate the WAL and compact the primary `SQLite` database file.
pub async fn vacuum_database(
    pool: &SqlitePool,
    data_dir: &Path,
) -> Result<u64, crate::db::DbError> {
    let before = db_files_size(data_dir);
    let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(pool)
        .await?;
    let _ = sqlx::query("VACUUM").execute(pool).await?;
    let after = db_files_size(data_dir);
    Ok(before.saturating_sub(after))
}

/// Clear temporary picker/transfer caches (and `WebView` cache on Android).
pub async fn clear_temp_cache(cache_dir: Option<&Path>) -> (u64, u64) {
    let cache = cache_dir.map(Path::to_path_buf);
    #[cfg_attr(not(target_os = "android"), allow(unused_mut))]
    let (mut freed, removed) = tokio::task::spawn_blocking(move || {
        let Some(root) = cache else {
            return (0, 0);
        };
        let mut b_total = 0u64;
        let mut f_total = 0u64;
        for sub in ["picked", "transfers"] {
            let (b, f) = delete_dir_tree(&root.join(sub));
            b_total = b_total.saturating_add(b);
            f_total = f_total.saturating_add(f);
        }
        (b_total, f_total)
    })
    .await
    .unwrap_or((0, 0));

    #[cfg(target_os = "android")]
    {
        if let Ok(Ok(android_freed)) =
            tokio::task::spawn_blocking(crate::platform::storage::clear_android_webview_cache).await
        {
            freed = freed.saturating_add(android_freed);
        }
    }

    (freed, removed)
}

fn db_files_size(data_dir: &Path) -> u64 {
    [
        "vn-tracker.sqlite",
        "vn-tracker.sqlite-wal",
        "vn-tracker.sqlite-shm",
    ]
    .into_iter()
    .filter_map(|name| std::fs::metadata(data_dir.join(name)).ok())
    .map(|meta| meta.len())
    .sum()
}

async fn table_exists(pool: &SqlitePool, name: &str) -> bool {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?")
            .bind(name)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
    row.is_some()
}

async fn table_has_rows(pool: &SqlitePool, name: &str) -> bool {
    if !table_exists(pool, name).await {
        return false;
    }
    let sql = sqlx::AssertSqlSafe(format!("SELECT 1 FROM {name} LIMIT 1"));
    let row: Option<(i64,)> = sqlx::query_as(sql)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    row.is_some()
}

fn flat_files_size(dir: &Path) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut bytes = 0u64;
    let mut files = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            bytes = bytes.saturating_add(meta.len());
            files = files.saturating_add(1);
        }
    }
    (bytes, files)
}

fn subdirs_size(dir: &Path) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut bytes = 0u64;
    let mut files = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.metadata().is_ok_and(|m| m.is_dir()) {
            let (b, f) = dir_tree_size(&path);
            bytes = bytes.saturating_add(b);
            files = files.saturating_add(f);
        }
    }
    (bytes, files)
}

fn dir_tree_size(root: &Path) -> (u64, u64) {
    if !root.exists() {
        return (0, 0);
    }
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
                files = files.saturating_add(1);
            }
        }
    }
    (bytes, files)
}

fn delete_flat_files(dir: &Path) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut freed = 0u64;
    let mut removed = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
            && std::fs::remove_file(&path).is_ok()
        {
            freed = freed.saturating_add(meta.len());
            removed = removed.saturating_add(1);
        }
    }
    (freed, removed)
}

fn delete_dir_tree(root: &Path) -> (u64, u64) {
    let (bytes, files) = dir_tree_size(root);
    if bytes == 0 && files == 0 && !root.exists() {
        return (0, 0);
    }
    if std::fs::remove_dir_all(root).is_ok() {
        (bytes, files)
    } else {
        (0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use vn_core::clock::Timestamp;

    #[tokio::test]
    async fn cleanup_preserves_custom_covers_and_user_screenshots() {
        let root = std::env::temp_dir().join(format!("vn-storage-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("covers/custom")).unwrap();
        std::fs::create_dir_all(root.join("screenshots/game-uuid-1")).unwrap();
        std::fs::create_dir_all(root.join("models")).unwrap();

        // Disposable VNDB cache files
        std::fs::write(root.join("covers/v17.jpg"), vec![1u8; 400]).unwrap();
        std::fs::write(root.join("screenshots/sf1.tile.jpg"), vec![2u8; 600]).unwrap();
        // Protected user files
        std::fs::write(root.join("covers/custom/game-1.jpg"), vec![3u8; 500]).unwrap();
        std::fs::write(
            root.join("screenshots/game-uuid-1/shot1.png"),
            vec![4u8; 700],
        )
        .unwrap();
        // Legacy AI file
        std::fs::write(root.join("models/old-llm.gguf"), vec![5u8; 900]).unwrap();

        let db = Db::open_memory().await.unwrap();
        let now = Timestamp::from_millis(1_700_000_000_000);
        let before = summarize(db.pool(), &root, None, now.as_millis()).await;
        assert_eq!(before.vndb_cache_images_bytes, 1000);
        assert_eq!(before.vndb_cache_image_files, 2);
        assert_eq!(before.user_media_bytes, 1200);
        assert_eq!(before.user_media_files, 2);
        assert_eq!(before.legacy_ai_bytes, 900);
        assert!(before.legacy_ai_present);

        let (freed, files) = clear_vndb_cache(db.pool(), &root).await.unwrap();
        assert_eq!(freed, 1000);
        assert_eq!(files, 2);
        assert!(root.join("covers/custom/game-1.jpg").exists());
        assert!(root.join("screenshots/game-uuid-1/shot1.png").exists());
        assert!(!root.join("covers/v17.jpg").exists());
        assert!(!root.join("screenshots/sf1.tile.jpg").exists());

        let (ai_freed, ai_files) = clear_legacy_ai_data(db.pool(), &root).await.unwrap();
        assert_eq!(ai_freed, 900);
        assert_eq!(ai_files, 1);
        assert!(!root.join("models").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn screenshot_lru_eviction_preserves_user_subdirectories() {
        let root = std::env::temp_dir().join(format!("vn-lru-test-{}", uuid::Uuid::new_v4()));
        let store = crate::vndb::screenshots::ScreenshotStore::new(&root);
        store.ensure().unwrap();
        let user_dir = root.join("screenshots/game-uuid-keep");
        std::fs::create_dir_all(&user_dir).unwrap();
        std::fs::write(user_dir.join("user-capture.png"), vec![9u8; 5000]).unwrap();

        std::fs::write(root.join("screenshots/sf1.tile.jpg"), vec![1u8; 1000]).unwrap();
        std::fs::write(root.join("screenshots/sf2.tile.jpg"), vec![2u8; 1000]).unwrap();

        let freed = crate::vndb::screenshots::evict_lru(&store, 1200);
        assert_eq!(freed, 1000);
        assert!(user_dir.join("user-capture.png").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
