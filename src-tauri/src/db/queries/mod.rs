//! Typed queries.
//!
//! Queries return domain types. Import/merge queries accept an executor so their
//! reads and writes can share one transaction instead of borrowing another pool connection.

use sqlx::{Executor, Sqlite, SqlitePool};
use vn_core::clock::Timestamp;
use vn_core::ids::{DeviceId, EntityId};
use vn_core::library::{StatusBreakdown, StatusRowTotal};
use vn_core::model::{Chapter, Ending, Game, GameStatus, PlaySession, Route};

use crate::db::models::{ChapterRow, EndingRow, GameRow, PrefsSnapshot, RouteRow, SessionRow};
use crate::db::pool::DbError;

pub mod for_you;
pub mod journey;
pub mod screen_translate;
pub mod wrapped;

fn corrupt(err: &vn_core::model::ModelError) -> DbError {
    DbError::Corrupt(err.to_string())
}

fn games_from(rows: Vec<GameRow>) -> Result<Vec<Game>, DbError> {
    rows.into_iter()
        .map(Game::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Load every live game, newest first.
pub async fn list_games(pool: &SqlitePool) -> Result<Vec<Game>, DbError> {
    let rows: Vec<GameRow> = sqlx::query_as(
        "SELECT id, title, title_original, vndb_id, status, rating, notes, length_minutes, manual_playtime_ms, accent_color, cover_url, cover_sexual, cover_violence, custom_cover_path, custom_cover_source_vndb, started_at, finished_at, updated_at, device_id, deleted
         FROM games WHERE deleted = 0 ORDER BY updated_at DESC",
    )
    .fetch_all(pool)
    .await?;
    games_from(rows)
}

/// Live games with one status, newest first, bounded by `limit`.
pub async fn list_games_by_status(
    pool: &SqlitePool,
    status: GameStatus,
    limit: i64,
) -> Result<Vec<Game>, DbError> {
    let rows: Vec<GameRow> = sqlx::query_as(
        "SELECT id, title, title_original, vndb_id, status, rating, notes, length_minutes, manual_playtime_ms, accent_color, cover_url, cover_sexual, cover_violence, custom_cover_path, custom_cover_source_vndb, started_at, finished_at, updated_at, device_id, deleted
         FROM games WHERE deleted = 0 AND status = ? ORDER BY updated_at DESC, id DESC LIMIT ?",
    )
    .bind(status.as_str())
    .bind(limit.max(0))
    .fetch_all(pool)
    .await?;
    games_from(rows)
}

/// Every game, including tombstoned ones, for sync.
///
/// The UI queries filter `deleted = 0`, which is right for the UI and wrong for
/// sync: a delete has to travel, or the row returns on the next pull.
pub async fn list_games_including_deleted<'e, E>(executor: E) -> Result<Vec<Game>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<GameRow> = sqlx::query_as(
        "SELECT id, title, title_original, vndb_id, status, rating, notes, length_minutes, manual_playtime_ms, accent_color, cover_url, cover_sexual, cover_violence, custom_cover_path, custom_cover_source_vndb, started_at, finished_at, updated_at, device_id, deleted          FROM games ORDER BY updated_at DESC",
    )
    .fetch_all(executor)
    .await?;
    games_from(rows)
}

/// Fetch one live game by id.
pub async fn get_game(pool: &SqlitePool, id: EntityId) -> Result<Option<Game>, DbError> {
    let row: Option<GameRow> = sqlx::query_as(
        "SELECT id, title, title_original, vndb_id, status, rating, notes, length_minutes, manual_playtime_ms, accent_color, cover_url, cover_sexual, cover_violence, custom_cover_path, custom_cover_source_vndb, started_at, finished_at, updated_at, device_id, deleted
         FROM games WHERE id = ? AND deleted = 0",
    )
    .bind(id.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(Game::try_from)
        .transpose()
        .map_err(|err| corrupt(&err))
}

/// Fetch one game by id even when soft-deleted.
///
/// The tombstone carries the user's status, rating, notes and sessions; a
/// re-import that wants to revive the game must read this row and clear the
/// flag rather than insert a duplicate beside it.
pub async fn get_game_including_deleted(
    pool: &SqlitePool,
    id: EntityId,
) -> Result<Option<Game>, DbError> {
    let row: Option<GameRow> = sqlx::query_as(
        "SELECT id, title, title_original, vndb_id, status, rating, notes, length_minutes, manual_playtime_ms, accent_color, cover_url, cover_sexual, cover_violence, custom_cover_path, custom_cover_source_vndb, started_at, finished_at, updated_at, device_id, deleted
         FROM games WHERE id = ?",
    )
    .bind(id.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(Game::try_from)
        .transpose()
        .map_err(|err| corrupt(&err))
}

/// Fetch the live game attached to a VNDB id, if any.
pub async fn get_game_by_vndb_id(
    pool: &SqlitePool,
    vndb_id: &str,
) -> Result<Option<Game>, DbError> {
    let row: Option<GameRow> = sqlx::query_as(
        "SELECT id, title, title_original, vndb_id, status, rating, notes, length_minutes, manual_playtime_ms, accent_color, cover_url, cover_sexual, cover_violence, custom_cover_path, custom_cover_source_vndb, started_at, finished_at, updated_at, device_id, deleted FROM games WHERE vndb_id = ? AND deleted = 0 ORDER BY updated_at DESC LIMIT 1",
    )
    .bind(vndb_id)
    .fetch_optional(pool)
    .await?;
    row.map(Game::try_from)
        .transpose()
        .map_err(|err| corrupt(&err))
}

/// Insert or replace a game row, preserving its identity.
pub async fn upsert_game<'e, E>(executor: E, game: &Game) -> Result<(), DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO games (id, title, title_original, vndb_id, status, rating, notes,                             length_minutes, manual_playtime_ms, accent_color, cover_url,                             cover_sexual, cover_violence, custom_cover_path,                             custom_cover_source_vndb, started_at, finished_at,                             updated_at, device_id, deleted)          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)          ON CONFLICT(id) DO UPDATE SET             title = excluded.title, title_original = excluded.title_original,             vndb_id = excluded.vndb_id, status = excluded.status, rating = excluded.rating,             notes = excluded.notes, length_minutes = excluded.length_minutes,             manual_playtime_ms = excluded.manual_playtime_ms,             accent_color = excluded.accent_color, cover_url = excluded.cover_url,             cover_sexual = excluded.cover_sexual, cover_violence = excluded.cover_violence,             custom_cover_path = excluded.custom_cover_path,             custom_cover_source_vndb = excluded.custom_cover_source_vndb,             started_at = excluded.started_at, finished_at = excluded.finished_at,             updated_at = excluded.updated_at, device_id = excluded.device_id,             deleted = excluded.deleted",
    )
    .bind(game.meta.id.to_string())
    .bind(&game.title)
    .bind(&game.title_original)
    .bind(&game.vndb_id)
    .bind(game.status.as_str())
    .bind(game.rating.map(i64::from))
    .bind(&game.notes)
    .bind(game.length_minutes)
    .bind(game.manual_playtime_ms)
    .bind(&game.accent_color)
    .bind(&game.cover_url)
    .bind(game.cover_sexual.map(i64::from))
    .bind(game.cover_violence.map(i64::from))
    .bind(&game.custom_cover_path)
    .bind(i64::from(game.custom_cover_source_vndb))
    .bind(game.started_at.map(Timestamp::as_millis))
    .bind(game.finished_at.map(Timestamp::as_millis))
    .bind(game.meta.updated_at.as_millis())
    .bind(game.meta.device_id_device.device().as_str())
    .bind(i64::from(game.meta.deleted))
    .execute(executor)
    .await?;
    Ok(())
}

/// Soft-delete a game and everything that belongs to it.
pub async fn soft_delete_game(
    pool: &SqlitePool,
    id: EntityId,
    now: Timestamp,
    device: &DeviceId,
) -> Result<(), DbError> {
    // One statement per table, written out rather than built with format!, so
    // sqlx can audit them and the set of touched tables stays greppable.
    let mut tx = pool.begin().await?;
    let ms = now.as_millis();
    let key = id.to_string();
    let device = device.as_str();

    sqlx::query(
        "UPDATE games SET deleted = 1, updated_at = ?, device_id = ? WHERE id = ? AND deleted = 0",
    )
    .bind(ms)
    .bind(device)
    .bind(&key)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE chapters SET deleted = 1, updated_at = ?, device_id = ? WHERE game_id = ? AND deleted = 0",
    )
    .bind(ms)
    .bind(device)
    .bind(&key)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE play_sessions SET deleted = 1, updated_at = ?, device_id = ? WHERE game_id = ? AND deleted = 0",
    )
    .bind(ms)
    .bind(device)
    .bind(&key)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE endings SET deleted = 1, updated_at = ?, device_id = ? WHERE game_id = ? AND deleted = 0",
    )
    .bind(ms)
    .bind(device)
    .bind(&key)
    .execute(&mut *tx)
    .await?;

    // Routes have a `deleted` column and `list_routes` filters on it, so leaving them
    // live kept a deleted game's routes travelling in every sync payload.
    sqlx::query(
        "UPDATE routes SET deleted = 1, updated_at = ?, device_id = ? WHERE game_id = ? AND deleted = 0",
    )
    .bind(ms)
    .bind(device)
    .bind(&key)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

/// Move every child of `source` onto `target`.
///
/// Takes a transaction so the three statements and the `merged_into` write that
/// explains them commit together: a merge that moved the children but failed to record
/// the pointer would split the story in half.
pub async fn reassign_route_children(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    source: EntityId,
    target: EntityId,
) -> Result<(), DbError> {
    let source = source.to_string();
    let target = target.to_string();
    // Three literal statements rather than a table-name loop: sqlx 0.9 rejects
    // interpolated SQL, and a table name is exactly the kind of string that rule
    // exists to keep out of a query.
    sqlx::query("UPDATE chapters SET route_id = ? WHERE route_id = ?")
        .bind(&target)
        .bind(&source)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE endings SET route_id = ? WHERE route_id = ?")
        .bind(&target)
        .bind(&source)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE play_sessions SET route_id = ? WHERE route_id = ?")
        .bind(&target)
        .bind(&source)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Unlink a route's children when the route is deleted, keeping chapters, endings,
/// and play sessions intact under the game's unlinked bucket.
pub async fn unlink_route_children(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    route_id: EntityId,
) -> Result<(), DbError> {
    let route = route_id.to_string();
    sqlx::query("UPDATE chapters SET route_id = NULL WHERE route_id = ?")
        .bind(&route)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE endings SET route_id = NULL WHERE route_id = ?")
        .bind(&route)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE play_sessions SET route_id = NULL WHERE route_id = ?")
        .bind(&route)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Unlink play sessions from a chapter when the chapter is deleted, preserving
/// route attribution and total playtime.
pub async fn unlink_chapter_sessions(
    tx: &mut sqlx::Transaction<'_, Sqlite>,
    chapter_id: EntityId,
    fallback_route_id: Option<EntityId>,
) -> Result<(), DbError> {
    let chapter = chapter_id.to_string();
    let route = fallback_route_id.map(|id| id.to_string());
    sqlx::query(
        "UPDATE play_sessions SET route_id = COALESCE(route_id, ?), chapter_id = NULL WHERE chapter_id = ?",
    )
    .bind(route)
    .bind(&chapter)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Routes for a game, in display order, tombstones included.
///
/// Sync needs the tombstones: a delete has to travel, or the row returns on the next
/// pull.
pub async fn list_routes_including_deleted<'e, E>(
    executor: E,
    game_id: EntityId,
) -> Result<Vec<Route>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<RouteRow> = sqlx::query_as(
        "SELECT id, game_id, name, sort_order, origin, merged_into, updated_at, device_id,                 deleted          FROM routes WHERE game_id = ? ORDER BY name ASC",
    )
    .bind(game_id.to_string())
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(Route::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Every route joined to an existing game row, including tombstones, for sync.
pub async fn list_all_routes_including_deleted<'e, E>(executor: E) -> Result<Vec<Route>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<RouteRow> = sqlx::query_as(
        "SELECT r.id, r.game_id, r.name, r.sort_order, r.origin, r.merged_into, \
                r.updated_at, r.device_id, r.deleted \
         FROM routes r JOIN games g ON g.id = r.game_id \
         ORDER BY r.game_id, r.name ASC",
    )
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(Route::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Every ending for a game, including tombstoned ones, for sync.
pub async fn list_endings_including_deleted<'e, E>(
    executor: E,
    game_id: EntityId,
) -> Result<Vec<Ending>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<EndingRow> = sqlx::query_as(
        "SELECT id, game_id, name, route, achieved, achieved_at, updated_at, device_id,                 deleted, route_id          FROM endings WHERE game_id = ? ORDER BY name ASC",
    )
    .bind(game_id.to_string())
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(Ending::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Every ending joined to an existing game row, including tombstones, for sync.
pub async fn list_all_endings_including_deleted<'e, E>(executor: E) -> Result<Vec<Ending>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<EndingRow> = sqlx::query_as(
        "SELECT e.id, e.game_id, e.name, e.route, e.achieved, e.achieved_at, \
                e.updated_at, e.device_id, e.deleted, e.route_id \
         FROM endings e JOIN games g ON g.id = e.game_id \
         ORDER BY e.game_id, e.name ASC",
    )
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(Ending::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Every live ending of every live game, for backups.
pub async fn list_all_live_endings(pool: &SqlitePool) -> Result<Vec<Ending>, DbError> {
    let rows: Vec<EndingRow> = sqlx::query_as(
        "SELECT e.id, e.game_id, e.name, e.route, e.achieved, e.achieved_at, \
                e.updated_at, e.device_id, e.deleted, e.route_id \
         FROM endings e JOIN games g ON g.id = e.game_id AND g.deleted = 0 \
         WHERE e.deleted = 0 ORDER BY e.game_id, e.name ASC",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(Ending::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// One ending by its own id, live or tombstoned.
///
/// Separate from [`list_endings_including_deleted`], which is keyed by game: an
/// edit knows the ending's id but not which game it belongs to, and looking it up
/// by game would mean loading every ending to find one.
///
/// # Errors
/// Any database error. `Ok(None)` means no such row.
pub async fn ending_by_id(pool: &SqlitePool, id: EntityId) -> Result<Option<Ending>, DbError> {
    let row: Option<EndingRow> = sqlx::query_as(
        "SELECT id, game_id, name, route, achieved, achieved_at, updated_at, device_id, deleted, route_id \
         FROM endings WHERE id = ?",
    )
    .bind(id.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(Ending::try_from)
        .transpose()
        .map_err(|err| corrupt(&err))
}

/// Endings for a game.
pub async fn list_endings(pool: &SqlitePool, game_id: EntityId) -> Result<Vec<Ending>, DbError> {
    // The `games` join is not decoration: `PRAGMA foreign_keys` is per connection, so
    // an ending whose game was removed can outlive it. A tombstoned game hides its
    // children instead of leaving them on screen.
    let rows: Vec<EndingRow> = sqlx::query_as(
        "SELECT e.id, e.game_id, e.name, e.route, e.achieved, e.achieved_at,                 e.updated_at, e.device_id, e.deleted, e.route_id          FROM endings e JOIN games g ON g.id = e.game_id AND g.deleted = 0          WHERE e.game_id = ? AND e.deleted = 0 ORDER BY e.name ASC",
    )
    .bind(game_id.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(Ending::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Insert or replace an ending.
pub async fn upsert_ending<'e, E>(executor: E, ending: &Ending) -> Result<(), DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO endings (id, game_id, name, route, achieved, achieved_at, route_id,                               updated_at, device_id, deleted)          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)          ON CONFLICT(id) DO UPDATE SET name = excluded.name, route = excluded.route,             achieved = excluded.achieved, achieved_at = excluded.achieved_at,             route_id = excluded.route_id, updated_at = excluded.updated_at,             device_id = excluded.device_id, deleted = excluded.deleted",
    )
    .bind(ending.meta.id.to_string())
    .bind(ending.game_id.to_string())
    .bind(&ending.name)
    .bind(&ending.route)
    .bind(i64::from(ending.achieved))
    .bind(ending.achieved_at.map(Timestamp::as_millis))
    .bind(ending.route_id.map(|id| id.to_string()))
    .bind(ending.meta.updated_at.as_millis())
    .bind(ending.meta.device_id_device.device().as_str())
    .bind(i64::from(ending.meta.deleted))
    .execute(executor)
    .await?;
    Ok(())
}

/// Remove an ending, as a tombstone.
///
/// A soft delete rather than a row removal: sync merges by id, so a tombstone is
/// the only way the other device learns the ending is gone instead of
/// resurrecting it on the next pull.
///
/// # Errors
/// Any database error.
pub async fn soft_delete_ending(
    pool: &SqlitePool,
    id: EntityId,
    now: Timestamp,
    device: &DeviceId,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE endings SET deleted = 1, updated_at = ?, device_id = ? \n         WHERE id = ? AND deleted = 0",
    )
    .bind(now.as_millis())
    .bind(device.as_str())
    .bind(id.to_string())
    .execute(pool)
    .await?;
    Ok(())
}

/// Note that sessions were recovered after an unclean shutdown.
///
/// Written to the diagnostics log rather than shown as a toast: recovering is
/// normal, but the user should be able to find out why a session exists.
pub async fn record_recovery(
    pool: &SqlitePool,
    recovered: usize,
    now: Timestamp,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO vndb_sync_log (at, kind, vn_id, message) VALUES (?, 'error', NULL, ?)",
    )
    .bind(now.as_millis())
    .bind(format!(
        "recovered {recovered} play session(s) after an unclean shutdown"
    ))
    .execute(pool)
    .await?;
    Ok(())
}

/// Current AFK configuration.
pub async fn load_afk_config(pool: &SqlitePool) -> Result<vn_core::afk::AfkConfig, DbError> {
    let row: (i64, i64) =
        sqlx::query_as("SELECT threshold_ms, exclude_afk FROM afk_settings WHERE id = 1")
            .fetch_one(pool)
            .await?;
    Ok(vn_core::afk::AfkConfig::new(row.0, row.1 != 0))
}

/// Persist the AFK configuration, clamping the threshold into its valid range.
pub async fn save_afk_config(
    pool: &SqlitePool,
    config: vn_core::afk::AfkConfig,
    now: Timestamp,
) -> Result<vn_core::afk::AfkConfig, DbError> {
    let clamped = vn_core::afk::AfkConfig::new(config.threshold_ms, config.exclude_afk);
    sqlx::query(
        "UPDATE afk_settings SET threshold_ms = ?, exclude_afk = ?, updated_at = ? WHERE id = 1",
    )
    .bind(clamped.threshold_ms)
    .bind(i64::from(clamped.exclude_afk))
    .bind(now.as_millis())
    .execute(pool)
    .await?;
    Ok(clamped)
}

/// Whether unfocused time counts as playtime. Lives on the same single-row
/// settings table as the AFK config, but is a separate setting with its own
/// default (off).
pub async fn load_count_unfocused(pool: &SqlitePool) -> Result<bool, DbError> {
    let row: (i64,) = sqlx::query_as("SELECT count_unfocused FROM afk_settings WHERE id = 1")
        .fetch_one(pool)
        .await?;
    Ok(row.0 != 0)
}

/// Persist whether unfocused time counts as playtime.
pub async fn save_count_unfocused(
    pool: &SqlitePool,
    value: bool,
    now: Timestamp,
) -> Result<bool, DbError> {
    sqlx::query("UPDATE afk_settings SET count_unfocused = ?, updated_at = ? WHERE id = 1")
        .bind(i64::from(value))
        .bind(now.as_millis())
        .execute(pool)
        .await?;
    Ok(value)
}

/// Read all local preferences, with defaults for anything missing.
pub async fn load_prefs(pool: &SqlitePool) -> Result<PrefsSnapshot, DbError> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM local_prefs")
        .fetch_all(pool)
        .await?;
    let mut prefs = PrefsSnapshot::default();
    for (key, value) in rows {
        match key.as_str() {
            "theme" => prefs.theme = value,
            "language" => prefs.language = value,
            "nsfw" => prefs.nsfw = value,
            "reduce_effects" => prefs.reduce_effects = value == "true",
            _ => {}
        }
    }
    Ok(prefs)
}

/// Read Discord Rich Presence settings from local preferences.
pub async fn load_presence_settings(
    pool: &SqlitePool,
) -> Result<vn_core::presence::PresenceSettings, DbError> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT value FROM local_prefs WHERE key = 'presence_settings'")
            .fetch_optional(pool)
            .await?;
    if let Some((json,)) = row
        && let Ok(settings) = serde_json::from_str::<vn_core::presence::PresenceSettings>(&json)
    {
        return Ok(settings);
    }
    Ok(vn_core::presence::PresenceSettings::default())
}

/// Persist Discord Rich Presence settings in local preferences.
pub async fn save_presence_settings(
    pool: &SqlitePool,
    settings: &vn_core::presence::PresenceSettings,
) -> Result<(), DbError> {
    let json = serde_json::to_string(settings).map_err(|e| DbError::Corrupt(e.to_string()))?;
    set_pref(pool, "presence_settings", &json).await
}

/// The per-game override for `game_id`, or an empty set.
///
/// Stored under a per-game key in `local_prefs` rather than a new table: the
/// settings are already JSON, and a sparse object needs no 32-column schema to
/// stay in step with `PresenceSettings`.
///
/// # Errors
/// Fails only when the database cannot be read. A value that cannot be decoded
/// is treated as "no override", because a corrupt key must not stop the app
/// from showing a presence card at all.
pub async fn load_presence_overrides(
    pool: &SqlitePool,
    game_id: &str,
) -> Result<vn_core::presence::PresenceOverrides, DbError> {
    let key = format!("presence_override:{game_id}");
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM local_prefs WHERE key = ?")
        .bind(&key)
        .fetch_optional(pool)
        .await?;
    let Some((json,)) = row else {
        return Ok(vn_core::presence::PresenceOverrides::default());
    };
    Ok(serde_json::from_str::<vn_core::presence::PresenceOverrides>(&json).unwrap_or_default())
}

/// Replace the per-game override. An empty set deletes the key entirely, so a
/// game that is back on the global settings leaves nothing behind.
pub async fn save_presence_overrides(
    pool: &SqlitePool,
    game_id: &str,
    overrides: &vn_core::presence::PresenceOverrides,
) -> Result<(), DbError> {
    let key = format!("presence_override:{game_id}");
    if overrides.is_empty() {
        sqlx::query("DELETE FROM local_prefs WHERE key = ?")
            .bind(&key)
            .execute(pool)
            .await?;
        return Ok(());
    }
    let json = serde_json::to_string(overrides).map_err(|e| DbError::Corrupt(e.to_string()))?;
    set_pref(pool, &key, &json).await
}

/// The settings that actually apply to `game_id`: global, with the game's
/// overrides layered on top.
pub async fn effective_presence_settings(
    pool: &SqlitePool,
    game_id: Option<&str>,
) -> Result<vn_core::presence::PresenceSettings, DbError> {
    let global = load_presence_settings(pool).await?;
    let Some(game_id) = game_id else {
        return Ok(global);
    };
    let overrides = load_presence_overrides(pool, game_id).await?;
    Ok(overrides.apply(&global))
}

/// Persist a single preference.
pub async fn set_pref<'e, E>(executor: E, key: &str, value: &str) -> Result<(), DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO local_prefs (key, value) VALUES (?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(executor)
    .await?;
    Ok(())
}

/// Generate and remember this installation's device id if it has none.
pub async fn ensure_device_id(pool: &SqlitePool) -> Result<DeviceId, DbError> {
    let existing: Option<(String,)> =
        sqlx::query_as("SELECT value FROM sync_state WHERE key = 'device_id'")
            .fetch_optional(pool)
            .await?;
    if let Some((value,)) = existing {
        return DeviceId::parse(&value).map_err(|err| corrupt(&err));
    }
    let id = uuid::Uuid::now_v7().to_string();
    sqlx::query("INSERT INTO sync_state (key, value) VALUES ('device_id', ?)")
        .bind(&id)
        .execute(pool)
        .await?;
    DeviceId::parse(&id).map_err(|err| corrupt(&err))
}

#[cfg(test)]
mod tests;

/// Chapters for a game, in display order.
pub async fn list_chapters(pool: &SqlitePool, game_id: EntityId) -> Result<Vec<Chapter>, DbError> {
    let rows: Vec<ChapterRow> = sqlx::query_as(
        "SELECT id, game_id, name, sort_index, reached, first_seen_at, updated_at, device_id, \
                deleted, display_name, route_key, route_name, position, renamed, route_id \
         FROM chapters WHERE game_id = ? AND deleted = 0 \
         ORDER BY sort_index ASC, name ASC",
    )
    .bind(game_id.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(Chapter::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Chapters for a game, tombstones included, for sync.
pub async fn list_chapters_including_deleted<'e, E>(
    executor: E,
    game_id: EntityId,
) -> Result<Vec<Chapter>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<ChapterRow> = sqlx::query_as(
        "SELECT id, game_id, name, sort_index, reached, first_seen_at, updated_at, device_id, \
                deleted, display_name, route_key, route_name, position, renamed, route_id \
         FROM chapters WHERE game_id = ? ORDER BY sort_index ASC, name ASC",
    )
    .bind(game_id.to_string())
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(Chapter::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Every chapter joined to an existing game row, including tombstones, for sync.
pub async fn list_all_chapters_including_deleted<'e, E>(
    executor: E,
) -> Result<Vec<Chapter>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<ChapterRow> = sqlx::query_as(
        "SELECT c.id, c.game_id, c.name, c.sort_index, c.reached, c.first_seen_at, c.updated_at, \
                c.device_id, c.deleted, c.display_name, c.route_key, c.route_name, c.position, \
                c.renamed, c.route_id \
         FROM chapters c JOIN games g ON g.id = c.game_id \
         ORDER BY c.game_id, c.sort_index ASC, c.name ASC",
    )
    .fetch_all(executor)
    .await?;
    rows.into_iter()
        .map(Chapter::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Every live chapter of every live game, for backups.
pub async fn list_all_live_chapters(pool: &SqlitePool) -> Result<Vec<Chapter>, DbError> {
    let rows: Vec<ChapterRow> = sqlx::query_as(
        "SELECT c.id, c.game_id, c.name, c.sort_index, c.reached, c.first_seen_at, c.updated_at, \
                c.device_id, c.deleted, c.display_name, c.route_key, c.route_name, c.position, \
                c.renamed, c.route_id \
         FROM chapters c JOIN games g ON g.id = c.game_id AND g.deleted = 0 \
         WHERE c.deleted = 0 ORDER BY c.game_id, c.sort_index ASC, c.name ASC",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(Chapter::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// One chapter by its own id, live or tombstoned.
///
/// Separate from [`list_chapters`], which is keyed by game: a route reassignment knows
/// the chapter's id but not which game it belongs to, and loading a whole game's
/// chapters to change one would be waste.
pub async fn chapter_by_id(pool: &SqlitePool, id: EntityId) -> Result<Option<Chapter>, DbError> {
    let row: Option<ChapterRow> = sqlx::query_as(
        "SELECT id, game_id, name, sort_index, reached, first_seen_at, updated_at, device_id, \
                deleted, display_name, route_key, route_name, position, renamed, route_id \
         FROM chapters WHERE id = ?",
    )
    .bind(id.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(Chapter::try_from)
        .transpose()
        .map_err(|err| corrupt(&err))
}

/// Insert or update a chapter.
pub async fn upsert_chapter<'e, E>(executor: E, chapter: &Chapter) -> Result<(), DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO chapters (id, game_id, name, sort_index, reached, first_seen_at, \
                               updated_at, device_id, deleted, display_name, route_key, \
                               route_name, route_id, position, renamed) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, sort_index = excluded.sort_index, \
            reached = excluded.reached, first_seen_at = excluded.first_seen_at, \
            updated_at = excluded.updated_at, device_id = excluded.device_id, \
            deleted = excluded.deleted, display_name = excluded.display_name, \
            route_key = excluded.route_key, route_name = excluded.route_name, \
            route_id = excluded.route_id, position = excluded.position, \
            renamed = excluded.renamed",
    )
    .bind(chapter.meta.id.to_string())
    .bind(chapter.game_id.to_string())
    .bind(&chapter.name)
    .bind(i64::from(chapter.sort_index))
    .bind(i64::from(chapter.reached))
    .bind(chapter.first_seen_at.map(Timestamp::as_millis))
    .bind(chapter.meta.updated_at.as_millis())
    .bind(chapter.meta.device_id_device.device().as_str())
    .bind(i64::from(chapter.meta.deleted))
    .bind(chapter.display_name.as_deref())
    .bind(chapter.route_key.as_deref())
    .bind(chapter.route_name.as_deref())
    .bind(chapter.route_id.map(|id| id.to_string()))
    .bind(chapter.position.as_deref())
    .bind(i64::from(chapter.renamed))
    .execute(executor)
    .await?;
    Ok(())
}

/// Sessions for a game, oldest first.
pub async fn list_sessions(
    pool: &SqlitePool,
    game_id: EntityId,
) -> Result<Vec<PlaySession>, DbError> {
    let rows: Vec<SessionRow> = sqlx::query_as(
        "SELECT id, game_id, chapter_id, route_id, started_at, ended_at, counted_ms, afk_ms, \
                source, updated_at, device_id, deleted \
         FROM play_sessions WHERE game_id = ? AND deleted = 0 ORDER BY started_at ASC",
    )
    .bind(game_id.to_string())
    .fetch_all(pool)
    .await?;
    sessions_from(rows)
}

/// The newest `limit` sessions of a game plus exact whole-game totals.
///
/// # Errors
/// `db_error` when either query fails.
pub async fn game_sessions_page(
    pool: &SqlitePool,
    game_id: EntityId,
    limit: i64,
) -> Result<crate::commands::library::GameSessionsPage, DbError> {
    game_sessions_before(pool, game_id, limit, None).await
}

/// Keyset paging keeps older sessions reachable even while new ones arrive.
pub async fn game_sessions_before(
    pool: &SqlitePool,
    game_id: EntityId,
    limit: i64,
    before: Option<crate::commands::library::SessionCursor>,
) -> Result<crate::commands::library::GameSessionsPage, DbError> {
    #[derive(sqlx::FromRow)]
    struct PageRow {
        #[sqlx(flatten)]
        session: SessionRow,
        note_preview: Option<String>,
    }
    let game = game_id.to_string();
    let before_at = before.as_ref().map(|cursor| cursor.started_at);
    let before_id = before.map(|cursor| cursor.id.to_string());
    let rows: Vec<PageRow> = sqlx::query_as(
        "SELECT s.id, s.game_id, s.chapter_id, s.route_id, s.started_at, s.ended_at,
                s.counted_ms, s.afk_ms, s.source, s.updated_at, s.device_id, s.deleted,
                (SELECT substr(e.note, 1, 241) FROM reading_entries e
                 WHERE e.game_id = s.game_id AND e.session_id = s.id AND e.deleted = 0
                   AND trim(e.note, char(9, 10, 13, 32)) <> ''
                 ORDER BY e.created_at DESC, e.id DESC LIMIT 1) AS note_preview
         FROM play_sessions s JOIN games g ON g.id = s.game_id AND g.deleted = 0
         WHERE s.game_id = ? AND s.deleted = 0
           AND (? IS NULL OR s.started_at < ? OR (s.started_at = ? AND s.id < ?))
         ORDER BY s.started_at DESC, s.id DESC LIMIT ?",
    )
    .bind(&game)
    .bind(before_at)
    .bind(before_at)
    .bind(before_at)
    .bind(before_id)
    .bind(limit.max(1))
    .fetch_all(pool)
    .await?;
    let (total_sessions, counted_ms, afk_ms): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(s.counted_ms),0), COALESCE(SUM(s.afk_ms),0)
         FROM play_sessions s JOIN games g ON g.id = s.game_id AND g.deleted = 0
         WHERE s.game_id = ? AND s.deleted = 0",
    )
    .bind(&game)
    .fetch_one(pool)
    .await?;
    let mut note_previews = std::collections::BTreeMap::new();
    let sessions = rows
        .into_iter()
        .map(|row| {
            if let Some(note) = row.note_preview {
                let mut chars = note.chars();
                let mut preview: String = chars.by_ref().take(240).collect();
                if chars.next().is_some() {
                    preview.push('…');
                }
                note_previews.insert(row.session.id.clone(), preview);
            }
            row.session
        })
        .collect();
    Ok(crate::commands::library::GameSessionsPage {
        sessions: sessions_from(sessions)?,
        note_previews,
        total_sessions,
        counted_ms,
        afk_ms,
    })
}

pub async fn list_sessions_including_deleted<'e, E>(
    executor: E,
    game_id: EntityId,
) -> Result<Vec<PlaySession>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<SessionRow> = sqlx::query_as(
        "SELECT id, game_id, chapter_id, route_id, started_at, ended_at, counted_ms, afk_ms, \
                source, updated_at, device_id, deleted \
         FROM play_sessions WHERE game_id = ? ORDER BY started_at ASC",
    )
    .bind(game_id.to_string())
    .fetch_all(executor)
    .await?;
    sessions_from(rows)
}

/// Every session joined to an existing game row, including tombstones, for sync.
pub async fn list_all_sessions_including_deleted<'e, E>(
    executor: E,
) -> Result<Vec<PlaySession>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<SessionRow> = sqlx::query_as(
        "SELECT ps.id, ps.game_id, ps.chapter_id, ps.route_id, ps.started_at, ps.ended_at, \
                ps.counted_ms, ps.afk_ms, ps.source, ps.updated_at, ps.device_id, ps.deleted \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id \
         ORDER BY ps.game_id, ps.started_at ASC",
    )
    .fetch_all(executor)
    .await?;
    sessions_from(rows)
}

/// Every live session of every live game, for backups.
pub async fn list_all_live_sessions(pool: &SqlitePool) -> Result<Vec<PlaySession>, DbError> {
    let rows: Vec<SessionRow> = sqlx::query_as(
        "SELECT ps.id, ps.game_id, ps.chapter_id, ps.route_id, ps.started_at, ps.ended_at, \
                ps.counted_ms, ps.afk_ms, ps.source, ps.updated_at, ps.device_id, ps.deleted \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 ORDER BY ps.game_id, ps.started_at ASC",
    )
    .fetch_all(pool)
    .await?;
    sessions_from(rows)
}

fn sessions_from(rows: Vec<SessionRow>) -> Result<Vec<PlaySession>, DbError> {
    rows.into_iter()
        .map(PlaySession::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Append a session.
///
/// Returns `false` when the id already exists rather than an error: sessions are
/// append-only and merge by uuid, so a duplicate is the ordinary case on a second
/// import, not a failure.
pub async fn insert_session<'e, E>(executor: E, session: &PlaySession) -> Result<bool, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query(
        "INSERT INTO play_sessions (id, game_id, chapter_id, route_id, started_at, ended_at, \
                                    counted_ms, afk_ms, source, updated_at, device_id, deleted) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO NOTHING",
    )
    .bind(session.meta.id.to_string())
    .bind(session.game_id.to_string())
    .bind(session.chapter_id.map(|id| id.to_string()))
    .bind(session.route_id.map(|id| id.to_string()))
    .bind(session.started_at.as_millis())
    .bind(session.ended_at.as_millis())
    .bind(session.counted_ms)
    .bind(session.afk_ms)
    .bind(session.source.as_str())
    .bind(session.meta.updated_at.as_millis())
    .bind(session.meta.device_id_device.device().as_str())
    .bind(i64::from(session.meta.deleted))
    .execute(executor)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// Tracked playtime for one game, ms.
///
/// Joins `games` so a session whose game was removed cannot inflate a total: `PRAGMA
/// foreign_keys` is per connection, so orphans are always possible.
pub async fn tracked_playtime_ms(pool: &SqlitePool, game_id: EntityId) -> Result<i64, DbError> {
    let row: (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(ps.counted_ms), 0) FROM play_sessions ps \
         JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.game_id = ? AND ps.deleted = 0",
    )
    .bind(game_id.to_string())
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// Away time for one game, ms.
pub async fn afk_playtime_ms(pool: &SqlitePool, game_id: EntityId) -> Result<i64, DbError> {
    let row: (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(ps.afk_ms), 0) FROM play_sessions ps \
         JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.game_id = ? AND ps.deleted = 0",
    )
    .bind(game_id.to_string())
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// Unfocused time for one game, ms: per session the part of the span that is
/// neither counted nor recorded away, floored at zero. This is the same gap
/// the frontend's `sessionAwayMs` adds on top of `afk_ms`, so the hero chip
/// and the session list cannot disagree. A negative gap (counted plus away
/// overrunning the span, e.g. after a manual edit) contributes nothing.
pub async fn unfocused_playtime_ms(pool: &SqlitePool, game_id: EntityId) -> Result<i64, DbError> {
    let row: (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(MAX(0, ps.ended_at - ps.started_at - ps.counted_ms - ps.afk_ms)), 0) \
         FROM play_sessions ps \
         JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.game_id = ? AND ps.deleted = 0",
    )
    .bind(game_id.to_string())
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// Tracked, away, and unfocused playtime totals for one live game in one query.
pub async fn playtime_breakdown_for_game(
    pool: &SqlitePool,
    game_id: EntityId,
) -> Result<(i64, i64, i64), DbError> {
    let row: (i64, i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(ps.counted_ms), 0), \
                COALESCE(SUM(ps.afk_ms), 0), \
                COALESCE(SUM(MAX(0, ps.ended_at - ps.started_at - ps.counted_ms - ps.afk_ms)), 0) \
         FROM play_sessions ps \
         JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.game_id = ? AND ps.deleted = 0",
    )
    .bind(game_id.to_string())
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Tracked, away, and unfocused totals for every game, as
/// `(game_id, counted_ms, afk_ms, unfocused_ms)`.
pub async fn playtime_totals(pool: &SqlitePool) -> Result<Vec<(EntityId, i64, i64, i64)>, DbError> {
    let rows: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT ps.game_id, COALESCE(SUM(ps.counted_ms), 0), COALESCE(SUM(ps.afk_ms), 0), COALESCE(SUM(MAX(0, ps.ended_at - ps.started_at - ps.counted_ms - ps.afk_ms)), 0)          FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0          WHERE ps.deleted = 0 GROUP BY ps.game_id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(id, counted, afk, unfocused)| {
            Ok((
                EntityId::parse(&id).map_err(|err| corrupt(&err))?,
                counted,
                afk,
                unfocused,
            ))
        })
        .collect::<Result<Vec<_>, DbError>>()
}

/// Tracked time per game, for the playtime sort.
pub async fn playtime_by_game(pool: &SqlitePool) -> Result<Vec<(EntityId, i64)>, DbError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT ps.game_id, COALESCE(SUM(ps.counted_ms), 0) FROM play_sessions ps          JOIN games g ON g.id = ps.game_id AND g.deleted = 0          WHERE ps.deleted = 0 GROUP BY ps.game_id",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(id, counted)| Ok((EntityId::parse(&id).map_err(|err| corrupt(&err))?, counted)))
        .collect::<Result<Vec<_>, DbError>>()
}

/// Tracked time per local calendar day as `(day_index, counted_ms)` (days since 1970-01-01).
/// Uses `SQLite` `'localtime'` to match the stats heatmap's local calendar cells.
pub async fn playtime_by_day(pool: &SqlitePool) -> Result<Vec<(i64, i64)>, DbError> {
    sqlx::query_as(
        "SELECT CAST(strftime('%s', ps.started_at / 1000, 'unixepoch', 'localtime', 'start of day') AS INTEGER) / 86400 AS day, \
                COALESCE(SUM(ps.counted_ms), 0) \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         GROUP BY day ORDER BY day ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(DbError::from)
}

/// How many games sit in each status.
pub async fn status_breakdown(pool: &SqlitePool) -> Result<StatusBreakdown, DbError> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, COUNT(*) FROM games WHERE deleted = 0 GROUP BY status")
            .fetch_all(pool)
            .await?;
    let totals: Vec<StatusRowTotal> = rows
        .into_iter()
        .filter_map(|(status, count)| {
            GameStatus::parse(&status)
                .ok()
                .map(|s| StatusRowTotal::new(s, usize::try_from(count).unwrap_or(0)))
        })
        .collect();
    Ok(StatusBreakdown::from_rows(&totals))
}

/// One route by id, live or tombstoned.
pub async fn route_by_id(pool: &SqlitePool, id: EntityId) -> Result<Option<Route>, DbError> {
    let row: Option<RouteRow> = sqlx::query_as(
        "SELECT id, game_id, name, sort_order, origin, merged_into, updated_at, device_id, \
                deleted \
         FROM routes WHERE id = ?",
    )
    .bind(id.to_string())
    .fetch_optional(pool)
    .await?;
    row.map(Route::try_from)
        .transpose()
        .map_err(|err| corrupt(&err))
}

/// Live routes for a game, in display order.
pub async fn list_routes(pool: &SqlitePool, game_id: EntityId) -> Result<Vec<Route>, DbError> {
    // Same orphan guard as every other aggregate over a child table: a route whose
    // game was removed must not be listed.
    let rows: Vec<RouteRow> = sqlx::query_as(
        "SELECT r.id, r.game_id, r.name, r.sort_order, r.origin, r.merged_into,                 r.updated_at, r.device_id, r.deleted          FROM routes r JOIN games g ON g.id = r.game_id AND g.deleted = 0          WHERE r.game_id = ? AND r.deleted = 0          ORDER BY r.sort_order IS NULL, r.sort_order, r.name ASC",
    )
    .bind(game_id.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(Route::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Every live route of every live game, for backups.
pub async fn list_all_live_routes(pool: &SqlitePool) -> Result<Vec<Route>, DbError> {
    let rows: Vec<RouteRow> = sqlx::query_as(
        "SELECT r.id, r.game_id, r.name, r.sort_order, r.origin, r.merged_into, \
                r.updated_at, r.device_id, r.deleted \
         FROM routes r JOIN games g ON g.id = r.game_id AND g.deleted = 0 \
         WHERE r.deleted = 0 \
         ORDER BY r.game_id, r.sort_order IS NULL, r.sort_order, r.name ASC",
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(Route::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| corrupt(&err))
}

/// Insert or update a route.
pub async fn upsert_route<'e, E>(executor: E, route: &Route) -> Result<(), DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO routes (id, game_id, name, sort_order, origin, merged_into, updated_at, \
                             device_id, deleted) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, \
            sort_order = excluded.sort_order, origin = excluded.origin, \
            merged_into = excluded.merged_into, updated_at = excluded.updated_at, \
            device_id = excluded.device_id, deleted = excluded.deleted",
    )
    .bind(route.meta.id.to_string())
    .bind(route.game_id.to_string())
    .bind(&route.name)
    .bind(route.sort_order.map(i64::from))
    .bind(route.origin.as_str())
    .bind(route.merged_into.map(|id| id.to_string()))
    .bind(route.meta.updated_at.as_millis())
    .bind(route.meta.device_id_device.device().as_str())
    .bind(i64::from(route.meta.deleted))
    .execute(executor)
    .await?;
    Ok(())
}

const WINDOW_LAUNCH_PREF_KEY: &str = "window_launch";
const UI_PREFS_KEY: &str = "ui_prefs";

async fn load_json_pref<T>(pool: &SqlitePool, key: &str) -> Result<T, DbError>
where
    T: serde::de::DeserializeOwned + Default,
{
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM local_prefs WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    match row {
        Some((json,)) => {
            serde_json::from_str(&json).map_err(|err| DbError::Corrupt(err.to_string()))
        }
        None => Ok(T::default()),
    }
}

async fn save_json_pref<T: serde::Serialize>(
    pool: &SqlitePool,
    key: &str,
    value: &T,
) -> Result<(), DbError> {
    let json = serde_json::to_string(value).map_err(|err| DbError::Corrupt(err.to_string()))?;
    set_pref(pool, key, &json).await
}

/// Load the device-local desktop window launch preference.
pub async fn load_window_launch_prefs(
    pool: &SqlitePool,
) -> Result<vn_core::window::WindowLaunchPrefs, DbError> {
    load_json_pref(pool, WINDOW_LAUNCH_PREF_KEY).await
}

/// Persist the device-local desktop window launch preference.
pub async fn save_window_launch_prefs(
    pool: &SqlitePool,
    prefs: &vn_core::window::WindowLaunchPrefs,
) -> Result<(), DbError> {
    save_json_pref(pool, WINDOW_LAUNCH_PREF_KEY, prefs).await
}

/// Load the device-local UI shell and library startup preferences.
pub async fn load_ui_prefs(pool: &SqlitePool) -> Result<vn_core::ui_prefs::UiPrefs, DbError> {
    let mut prefs: vn_core::ui_prefs::UiPrefs = load_json_pref(pool, UI_PREFS_KEY).await?;
    prefs.normalize();
    Ok(prefs)
}

/// Persist the device-local UI shell and library startup preferences.
pub async fn save_ui_prefs(
    pool: &SqlitePool,
    prefs: &vn_core::ui_prefs::UiPrefs,
) -> Result<(), DbError> {
    let mut normalized = prefs.clone();
    normalized.normalize();
    save_json_pref(pool, UI_PREFS_KEY, &normalized).await
}

const STARTUP_PREFS_KEY: &str = "startup_prefs";

/// Load device-local startup mode and close-action preferences.
/// Autostart state is queried directly from the OS rather than stored here.
pub async fn load_startup_prefs(
    pool: &SqlitePool,
) -> Result<vn_core::ui_prefs::StartupPrefs, DbError> {
    load_json_pref(pool, STARTUP_PREFS_KEY).await
}

/// Persist the device-local window-behaviour prefs.
pub async fn save_startup_prefs(
    pool: &SqlitePool,
    prefs: &vn_core::ui_prefs::StartupPrefs,
) -> Result<(), DbError> {
    save_json_pref(pool, STARTUP_PREFS_KEY, prefs).await
}
