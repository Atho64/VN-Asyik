//! Device-local settings and per-game crop overrides for Terjemah Layar.

use sqlx::SqlitePool;
use vn_core::screen_translate::{CropRect, GlossaryEntry};

use crate::db::DbError;
use crate::db::queries::set_pref;
use crate::screen_translate::Settings;

const SETTINGS_KEY: &str = "screen_translate_settings";
const CROP_PREFIX: &str = "screen_translate_crop:";
const GLOSSARY_PREFIX: &str = "screen_translate_glossary:";

/// Load the saved Terjemah Layar settings, falling back to defaults for a
/// missing or unreadable row.
///
/// # Errors
/// Returns database failures; malformed JSON is treated as defaults so a bad
/// preference cannot stop the app from opening.
pub async fn load_screen_translate_settings(pool: &SqlitePool) -> Result<Settings, DbError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM local_prefs WHERE key = ?")
        .bind(SETTINGS_KEY)
        .fetch_optional(pool)
        .await?;
    let settings = row
        .and_then(|(json,)| serde_json::from_str::<Settings>(&json).ok())
        .unwrap_or_default()
        .migrate_legacy();
    Ok(settings)
}

/// Persist Terjemah Layar settings as JSON in `local_prefs`.
///
/// # Errors
/// Returns database or serialization failures.
pub async fn save_screen_translate_settings(
    pool: &SqlitePool,
    settings: &Settings,
) -> Result<(), DbError> {
    let json = serde_json::to_string(settings).map_err(|err| DbError::Corrupt(err.to_string()))?;
    set_pref(pool, SETTINGS_KEY, &json).await
}

/// Read a per-game crop override, if one is saved.
///
/// # Errors
/// Returns database failures.
pub async fn load_screen_translate_crop(
    pool: &SqlitePool,
    game_id: &str,
) -> Result<Option<CropRect>, DbError> {
    let key = format!("{CROP_PREFIX}{game_id}");
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM local_prefs WHERE key = ?")
        .bind(&key)
        .fetch_optional(pool)
        .await?;
    Ok(row.and_then(|(json,)| serde_json::from_str::<CropRect>(&json).ok()))
}

/// Save a per-game crop override.
///
/// # Errors
/// Returns database or serialization failures.
pub async fn save_screen_translate_crop(
    pool: &SqlitePool,
    game_id: &str,
    crop: &CropRect,
) -> Result<(), DbError> {
    let key = format!("{CROP_PREFIX}{game_id}");
    let json = serde_json::to_string(crop).map_err(|err| DbError::Corrupt(err.to_string()))?;
    set_pref(pool, &key, &json).await
}

/// Remove a per-game crop override, returning that game to the global crop.
///
/// # Errors
/// Returns database failures.
pub async fn clear_screen_translate_crop(pool: &SqlitePool, game_id: &str) -> Result<(), DbError> {
    let key = format!("{CROP_PREFIX}{game_id}");
    sqlx::query("DELETE FROM local_prefs WHERE key = ?")
        .bind(&key)
        .execute(pool)
        .await?;
    Ok(())
}

/// Read the saved per-game name glossary, defaulting to empty if unset or corrupt.
///
/// # Errors
/// Returns database failures.
pub async fn load_screen_translate_glossary(
    pool: &SqlitePool,
    game_id: &str,
) -> Result<Vec<GlossaryEntry>, DbError> {
    let key = format!("{GLOSSARY_PREFIX}{game_id}");
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM local_prefs WHERE key = ?")
        .bind(&key)
        .fetch_optional(pool)
        .await?;
    Ok(row
        .and_then(|(json,)| serde_json::from_str::<Vec<GlossaryEntry>>(&json).ok())
        .unwrap_or_default())
}

/// Save a per-game name glossary in `local_prefs`, clearing the row when empty.
///
/// # Errors
/// Returns database or serialization failures.
pub async fn save_screen_translate_glossary(
    pool: &SqlitePool,
    game_id: &str,
    entries: &[GlossaryEntry],
) -> Result<(), DbError> {
    let key = format!("{GLOSSARY_PREFIX}{game_id}");
    if entries.is_empty() {
        sqlx::query("DELETE FROM local_prefs WHERE key = ?")
            .bind(&key)
            .execute(pool)
            .await?;
        return Ok(());
    }
    let json = serde_json::to_string(entries).map_err(|err| DbError::Corrupt(err.to_string()))?;
    set_pref(pool, &key, &json).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[tokio::test]
    async fn settings_round_trip_and_bad_json_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join(format!(
            "vn-asyik-screen-translate-db-{}",
            uuid::Uuid::new_v4()
        ));
        let db = Db::open(&dir.join("test.sqlite")).await.expect("open");
        let pool = db.pool();
        let defaults = load_screen_translate_settings(pool)
            .await
            .expect("defaults");
        assert!(!defaults.enabled);
        assert_eq!(defaults.target_language, "id");
        assert_eq!(defaults.profiles.len(), 1);
        assert_eq!(defaults.profiles[0].id, "default");
        assert_eq!(defaults.active_profile_id, "default");

        let mut settings = defaults.clone();
        settings.enabled = true;
        settings.profiles[0].model = "demo-model".into();
        save_screen_translate_settings(pool, &settings)
            .await
            .expect("save");
        let loaded = load_screen_translate_settings(pool).await.expect("load");
        assert_eq!(loaded, settings);

        set_pref(pool, SETTINGS_KEY, "{broken")
            .await
            .expect("write broken");
        let fallback = load_screen_translate_settings(pool)
            .await
            .expect("fallback");
        assert_eq!(fallback, Settings::default().migrate_legacy());

        set_pref(
            pool,
            SETTINGS_KEY,
            r#"{"enabled":true,"baseUrl":"https://api.example.com/v1","model":"legacy-model"}"#,
        )
        .await
        .expect("write legacy");
        let migrated = load_screen_translate_settings(pool).await.expect("migrate");
        assert_eq!(migrated.active_profile_id, "default");
        assert_eq!(migrated.profiles.len(), 1);
        assert_eq!(migrated.profiles[0].id, "default");
        assert_eq!(migrated.profiles[0].base_url, "https://api.example.com/v1");
        assert_eq!(migrated.profiles[0].model, "legacy-model");
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn crop_overrides_are_per_game_and_clearable() {
        let dir = std::env::temp_dir().join(format!(
            "vn-asyik-screen-translate-crop-{}",
            uuid::Uuid::new_v4()
        ));
        let db = Db::open(&dir.join("test.sqlite")).await.expect("open");
        let pool = db.pool();
        let crop = CropRect {
            left: 0.1,
            top: 0.5,
            right: 0.9,
            bottom: 0.9,
        };
        assert!(
            load_screen_translate_crop(pool, "g1")
                .await
                .unwrap()
                .is_none()
        );
        save_screen_translate_crop(pool, "g1", &crop).await.unwrap();
        assert_eq!(
            load_screen_translate_crop(pool, "g1").await.unwrap(),
            Some(crop)
        );
        assert!(
            load_screen_translate_crop(pool, "g2")
                .await
                .unwrap()
                .is_none()
        );
        clear_screen_translate_crop(pool, "g1").await.unwrap();
        assert!(
            load_screen_translate_crop(pool, "g1")
                .await
                .unwrap()
                .is_none()
        );
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn glossaries_are_per_game_and_clear_when_empty() {
        let dir = std::env::temp_dir().join(format!(
            "vn-asyik-screen-translate-glossary-{}",
            uuid::Uuid::new_v4()
        ));
        let db = Db::open(&dir.join("test.sqlite")).await.expect("open");
        let pool = db.pool();
        assert!(
            load_screen_translate_glossary(pool, "g1")
                .await
                .unwrap()
                .is_empty()
        );

        let entries = vec![GlossaryEntry {
            source: "神戸小鳥".into(),
            target: "Kanbe Kotori".into(),
            reading: "かんべことり".into(),
        }];
        save_screen_translate_glossary(pool, "g1", &entries)
            .await
            .unwrap();
        assert_eq!(
            load_screen_translate_glossary(pool, "g1").await.unwrap(),
            entries
        );
        assert!(
            load_screen_translate_glossary(pool, "g2")
                .await
                .unwrap()
                .is_empty()
        );

        save_screen_translate_glossary(pool, "g1", &[])
            .await
            .unwrap();
        assert!(
            load_screen_translate_glossary(pool, "g1")
                .await
                .unwrap()
                .is_empty()
        );
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
