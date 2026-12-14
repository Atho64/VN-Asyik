//! Library-wide aggregates for the all-time wrapped card.
//!
//! Every aggregate joins live `games` (the orphan rule), and every calendar
//! bucket uses `SQLite`'s `'localtime'` modifier so the card agrees with the
//! heatmap and the per-year review. The per-year queries live in `journey.rs`;
//! these are the same shapes without a year filter, kept as static SQL so each
//! figure remains auditable on its own.

use sqlx::SqlitePool;
use vn_core::ids::EntityId;

use super::journey::{bucket_index, corrupt};
use crate::commands::journey::{
    DayMoment, FirstGameMoment, LibraryWrapped, LongestSessionMoment, MonthMoment, RouteMoment,
    YearMoment, YearReviewGame,
};
use crate::db::pool::DbError;

fn parse_game_id(value: &str) -> Result<EntityId, DbError> {
    EntityId::parse(value).map_err(|err| corrupt(err.to_string()))
}

fn parse_year(value: i64) -> Result<i32, DbError> {
    i32::try_from(value).map_err(|_| corrupt(format!("year out of range: {value}")))
}

fn parse_month(value: i64) -> Result<i32, DbError> {
    i32::try_from(value).map_err(|_| corrupt(format!("month out of range: {value}")))
}

struct LibrarySummary {
    session_count: i64,
    active_days: i64,
    games_tracked: i64,
    games_in_library: i64,
    games_finished: i64,
    endings_reached: i64,
    journal_entries: i64,
    total_ms: i64,
    /// Away time: recorded idle plus the unfocused gap inside session spans,
    /// the same figure the sessions list shows per session.
    away_ms: i64,
    average_session_ms: Option<i64>,
    average_rating_decivotes: Option<i64>,
}

struct LibraryHighlights {
    longest_session: Option<LongestSessionMoment>,
    first_game: Option<FirstGameMoment>,
    first_year: Option<i32>,
    top_games: Vec<YearReviewGame>,
}

struct LibraryMoments {
    busiest_month: Option<MonthMoment>,
    busiest_day: Option<DayMoment>,
    most_read_year: Option<YearMoment>,
    longest_streak_days: i64,
}

/// Counts, time totals, and means merged per table.
///
/// # Errors
/// `db_error` when a query fails.
async fn library_summary(pool: &SqlitePool) -> Result<LibrarySummary, DbError> {
    // Zero-length rows are excluded from average_session_ms: a session created
    // and immediately cancelled would otherwise pull the mean down.
    let session_q = sqlx::query_as::<_, (i64, i64, i64, i64, i64, Option<i64>)>(
        "SELECT COUNT(*), \
                COUNT(DISTINCT CAST(strftime('%s', ps.started_at / 1000, 'unixepoch', \
                                             'localtime', 'start of day') AS INTEGER) / 86400), \
                COUNT(DISTINCT ps.game_id), \
                COALESCE(SUM(ps.counted_ms), 0), \
                COALESCE(SUM(ps.afk_ms + MAX(0, ps.ended_at - ps.started_at - ps.counted_ms - ps.afk_ms)), 0), \
                SUM(CASE WHEN ps.counted_ms > 0 THEN ps.counted_ms ELSE 0 END) \
                    / NULLIF(COUNT(CASE WHEN ps.counted_ms > 0 THEN 1 END), 0) \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0",
    )
    .fetch_one(pool);

    let games_q = sqlx::query_as::<_, (i64, i64, Option<f64>)>(
        "SELECT COUNT(*), \
                COALESCE(SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END), 0), \
                AVG(rating) \
         FROM games WHERE deleted = 0",
    )
    .fetch_one(pool);

    let endings_q = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM endings en JOIN games g ON g.id = en.game_id AND g.deleted = 0 \
         WHERE en.deleted = 0 AND en.achieved = 1",
    )
    .fetch_one(pool);

    let entries_q = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM reading_entries e \
         JOIN games g ON g.id = e.game_id AND g.deleted = 0 WHERE e.deleted = 0",
    )
    .fetch_one(pool);

    let (
        (session_count, active_days, games_tracked, total_ms, away_ms, average_session_ms),
        (games_in_library, games_finished, average_rating),
        endings_reached,
        journal_entries,
    ) = tokio::try_join!(session_q, games_q, endings_q, entries_q)?;

    // Rounding a mean to a whole decivote is the point; the fractional part it
    // can carry is not displayable here.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the mean is rounded first; a decivote is a whole number"
    )]
    let average_rating_decivotes = average_rating.map(|value| value.round() as i64);

    Ok(LibrarySummary {
        session_count,
        active_days,
        games_tracked,
        games_in_library,
        games_finished,
        endings_reached,
        journal_entries,
        total_ms,
        away_ms,
        average_session_ms,
        average_rating_decivotes,
    })
}

/// The longest session, first game, first year, and top five games.
///
/// # Errors
/// `db_error` when a query fails, `corrupt` for an unparseable id or year.
async fn library_highlights(pool: &SqlitePool) -> Result<LibraryHighlights, DbError> {
    let longest_q = sqlx::query_as::<_, (i64, String, String)>(
        "SELECT ps.counted_ms, ps.game_id, g.title \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         ORDER BY ps.counted_ms DESC, ps.id ASC LIMIT 1",
    )
    .fetch_optional(pool);

    let first_q = sqlx::query_as::<_, (i64, String, String, i64)>(
        "SELECT ps.started_at, ps.game_id, g.title, \
                CAST(strftime('%Y', ps.started_at / 1000, 'unixepoch', 'localtime') AS INTEGER) \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         ORDER BY ps.started_at ASC, ps.id ASC LIMIT 1",
    )
    .fetch_optional(pool);

    let top_q = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT ps.game_id, g.title, SUM(ps.counted_ms) \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         GROUP BY ps.game_id, g.title \
         ORDER BY SUM(ps.counted_ms) DESC, g.title ASC LIMIT 5",
    )
    .fetch_all(pool);

    let (longest, first, top_rows) = tokio::try_join!(longest_q, first_q, top_q)?;

    let longest_session = longest
        .map(
            |(counted_ms, game_id, title)| -> Result<LongestSessionMoment, DbError> {
                Ok(LongestSessionMoment {
                    game_id: parse_game_id(&game_id)?,
                    title,
                    counted_ms,
                })
            },
        )
        .transpose()?;

    let (first_game, first_year) = match first {
        Some((started_at, game_id, title, year)) => (
            Some(FirstGameMoment {
                game_id: parse_game_id(&game_id)?,
                title,
                started_at,
            }),
            Some(parse_year(year)?),
        ),
        None => (None, None),
    };

    let top_games = top_rows
        .into_iter()
        .map(|(game_id, title, counted_ms)| {
            Ok(YearReviewGame {
                game_id: parse_game_id(&game_id)?,
                title,
                counted_ms,
            })
        })
        .collect::<Result<Vec<_>, DbError>>()?;

    Ok(LibraryHighlights {
        longest_session,
        first_game,
        first_year,
        top_games,
    })
}

/// The busiest month and day, most read year, and longest local-day streak.
///
/// # Errors
/// `db_error` when a query fails, `corrupt` for an out-of-range month or year.
async fn library_moments(pool: &SqlitePool) -> Result<LibraryMoments, DbError> {
    let month_q = sqlx::query_as::<_, (i64, i64)>(
        "SELECT CAST(strftime('%m', ps.started_at / 1000, 'unixepoch', 'localtime') AS INTEGER), \
                SUM(ps.counted_ms) \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         GROUP BY 1 \
         ORDER BY SUM(ps.counted_ms) DESC, 1 ASC LIMIT 1",
    )
    .fetch_optional(pool);

    let year_q = sqlx::query_as::<_, (i64, i64)>(
        "SELECT CAST(strftime('%Y', ps.started_at / 1000, 'unixepoch', 'localtime') AS INTEGER) \
                AS year, SUM(ps.counted_ms) AS counted_ms \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         GROUP BY year \
         ORDER BY counted_ms DESC, year ASC LIMIT 1",
    )
    .fetch_optional(pool);

    // Query local days once; derive both busiest_day and streak days from the
    // ascending-day scan so ties still pick the earliest day.
    let days_q = sqlx::query_as::<_, (i64, i64, i64)>(
        "SELECT CAST(strftime('%s', ps.started_at / 1000, 'unixepoch', 'localtime', \
                                'start of day') AS INTEGER) / 86400 AS day, \
                SUM(ps.counted_ms), \
                MAX(CASE WHEN ps.counted_ms > 0 THEN 1 ELSE 0 END) \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         GROUP BY 1 \
         ORDER BY 1 ASC",
    )
    .fetch_all(pool);

    let (busiest_month, most_read_year, day_totals) = tokio::try_join!(month_q, year_q, days_q)?;

    let busiest_month = busiest_month
        .map(|(month, counted_ms)| -> Result<MonthMoment, DbError> {
            Ok(MonthMoment {
                month: parse_month(month)?,
                counted_ms,
            })
        })
        .transpose()?;

    let most_read_year = most_read_year
        .map(|(year, counted_ms)| -> Result<YearMoment, DbError> {
            Ok(YearMoment {
                year: parse_year(year)?,
                counted_ms,
            })
        })
        .transpose()?;

    let mut busiest_day: Option<DayMoment> = None;
    let mut day_rows = Vec::with_capacity(day_totals.len());
    for (day, counted_ms, has_positive) in day_totals {
        if busiest_day
            .as_ref()
            .is_none_or(|best| counted_ms > best.counted_ms)
        {
            busiest_day = Some(DayMoment { day, counted_ms });
        }
        if has_positive > 0 {
            day_rows.push(day);
        }
    }
    let longest_streak_days = vn_core::stats::longest_day_streak(&day_rows)
        .and_then(|days| i64::try_from(days).ok())
        .unwrap_or(0);

    Ok(LibraryMoments {
        busiest_month,
        busiest_day,
        most_read_year,
        longest_streak_days,
    })
}

/// Reading time per local weekday and hour.
///
/// # Errors
/// `db_error` when a query fails, `corrupt` for an out-of-range bucket.
async fn library_distributions(pool: &SqlitePool) -> Result<(Vec<i64>, Vec<i64>), DbError> {
    let weekday_q = sqlx::query_as::<_, (i64, i64)>(
        "SELECT (CAST(strftime('%w', ps.started_at / 1000, 'unixepoch', 'localtime') AS INTEGER) + 6) % 7, \
                SUM(ps.counted_ms) \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         GROUP BY 1",
    )
    .fetch_all(pool);

    let hour_q = sqlx::query_as::<_, (i64, i64)>(
        "SELECT CAST(strftime('%H', ps.started_at / 1000, 'unixepoch', 'localtime') AS INTEGER), \
                SUM(ps.counted_ms) \
         FROM play_sessions ps JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         WHERE ps.deleted = 0 \
         GROUP BY 1",
    )
    .fetch_all(pool);

    let (weekday_rows, hour_rows) = tokio::try_join!(weekday_q, hour_q)?;
    let mut weekday_ms = vec![0i64; 7];
    for (index, counted_ms) in weekday_rows {
        weekday_ms[bucket_index(index, 7, "weekday")?] = counted_ms;
    }

    let mut hour_ms = vec![0i64; 24];
    for (index, counted_ms) in hour_rows {
        hour_ms[bucket_index(index, 24, "hour")?] = counted_ms;
    }

    Ok((weekday_ms, hour_ms))
}

/// The route with the most time across the whole library.
///
/// # Errors
/// `db_error` when a query fails.
async fn library_route(pool: &SqlitePool) -> Result<Option<RouteMoment>, DbError> {
    let top_route: Option<(String, i64)> = sqlx::query_as(
        "SELECT COALESCE(r.name, cr.name, c.route_name) AS name, \
                SUM(ps.counted_ms) AS counted_ms \
         FROM play_sessions ps \
         JOIN games g ON g.id = ps.game_id AND g.deleted = 0 \
         LEFT JOIN routes r ON r.id = ps.route_id AND r.deleted = 0 \
         LEFT JOIN chapters c ON c.id = ps.chapter_id AND c.deleted = 0 \
         LEFT JOIN routes cr ON cr.id = c.route_id AND cr.deleted = 0 \
         WHERE ps.deleted = 0 \
           AND COALESCE(r.name, cr.name, c.route_name) IS NOT NULL \
           AND TRIM(COALESCE(r.name, cr.name, c.route_name)) <> '' \
         GROUP BY COALESCE(r.name, cr.name, c.route_name) \
         ORDER BY counted_ms DESC, name ASC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    Ok(top_route.map(|(name, counted_ms)| RouteMoment { name, counted_ms }))
}

/// The all-time wrapped aggregates for the Stats page.
///
/// # Errors
/// `db_error` when a query fails, `corrupt` for an unparseable id or bucket.
pub async fn library_wrapped(pool: &SqlitePool) -> Result<LibraryWrapped, DbError> {
    let (summary, highlights, moments, (weekday_ms, hour_ms), top_route) = tokio::try_join!(
        library_summary(pool),
        library_highlights(pool),
        library_moments(pool),
        library_distributions(pool),
        library_route(pool),
    )?;

    Ok(LibraryWrapped {
        total_ms: summary.total_ms,
        away_ms: summary.away_ms,
        session_count: summary.session_count,
        active_days: summary.active_days,
        games_tracked: summary.games_tracked,
        games_finished: summary.games_finished,
        games_in_library: summary.games_in_library,
        endings_reached: summary.endings_reached,
        journal_entries: summary.journal_entries,
        average_rating_decivotes: summary.average_rating_decivotes,
        average_session_ms: summary.average_session_ms,
        longest_session: highlights.longest_session,
        longest_streak_days: moments.longest_streak_days,
        first_game: highlights.first_game,
        first_year: highlights.first_year,
        top_games: highlights.top_games,
        top_route,
        busiest_month: moments.busiest_month,
        busiest_day: moments.busiest_day,
        most_read_year: moments.most_read_year,
        weekday_ms,
        hour_ms,
    })
}
