//! Bounded read queries for the Home summary.

use sqlx::SqlitePool;
use vn_core::ids::EntityId;

use crate::db::pool::DbError;

/// Each live game's latest counted session: `(game_id, started_at, counted_ms)`.
///
/// Games without a counted session are absent; soft-deleted games and their
/// sessions are excluded by the parent join.
///
/// # Errors
/// Returns [`DbError`] on query failure or a corrupt stored id.
pub async fn recently_played(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<(EntityId, i64, i64)>, DbError> {
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT s.game_id, s.started_at, s.counted_ms \
         FROM play_sessions s \
         JOIN games g ON g.id = s.game_id AND g.deleted = 0 \
         WHERE s.deleted = 0 AND s.counted_ms > 0 \
           AND s.id = ( \
               SELECT s2.id FROM play_sessions s2 \
               WHERE s2.game_id = s.game_id AND s2.deleted = 0 AND s2.counted_ms > 0 \
               ORDER BY s2.started_at DESC, s2.id DESC LIMIT 1 \
           ) \
         ORDER BY s.started_at DESC, s.id DESC LIMIT ?",
    )
    .bind(limit.max(0))
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|(id, started_at, counted_ms)| {
            Ok((
                EntityId::parse(&id).map_err(|err| DbError::Corrupt(err.to_string()))?,
                started_at,
                counted_ms,
            ))
        })
        .collect()
}

/// Today's local day index in the heatmap's as-if-UTC encoding.
///
/// Matches `playtime_by_day`, so the streak agrees with the activity calendar.
///
/// # Errors
/// Returns [`DbError`] on query failure.
pub async fn local_today_index(pool: &SqlitePool) -> Result<i64, DbError> {
    sqlx::query_scalar(
        "SELECT CAST(strftime('%s', 'now', 'localtime', 'start of day') AS INTEGER) / 86400",
    )
    .fetch_one(pool)
    .await
    .map_err(DbError::from)
}
