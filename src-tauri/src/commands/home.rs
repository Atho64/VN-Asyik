//! Home summary: one bounded payload for the landing screen, built from the
//! same queries the library, goals, achievements and stats screens already use.

use serde::Serialize;
use tauri::State;
use vn_core::goals::GoalPeriod;
use vn_core::library::StatusBreakdown;
use vn_core::model::GameStatus;

use super::CommandResult;
use super::library::{self, GameCard};
use crate::db::goals::{self, ReadingGoalView};
use crate::db::{achievements, home, queries};
use crate::state::AppState;

/// How many "continue reading" cards Home shows.
const CONTINUE_LIMIT: i64 = 3;
/// At most two daily goals fit the card without crowding it.
const DAILY_GOAL_LIMIT: usize = 2;
/// Latest unlocked achievements shown on Home.
const ACHIEVEMENT_LIMIT: i64 = 3;
/// Wishlist games shown under "Next up".
const NEXT_UP_LIMIT: i64 = 4;

/// One recently played game with its latest counted session.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinueReadingItem {
    /// The same card shape the library renders, including totals and artwork fields.
    pub card: GameCard,
    /// Start of the latest counted session, UTC ms.
    pub last_played_at: i64,
    /// Counted time of that session, ms.
    pub last_session_ms: i64,
}

/// Compact headline figures for Home.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeStats {
    /// All-time counted time plus manual corrections, ms.
    pub total_ms: i64,
    /// Counted time in the current local week, ms.
    pub week_ms: i64,
    /// Consecutive reading days ending today or yesterday, local calendar.
    pub current_streak_days: i64,
    /// Live games per status, the same aggregate the library uses.
    pub statuses: StatusBreakdown,
}

/// One recently unlocked achievement, translated by the frontend catalog keys.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentAchievement {
    pub slug: String,
    /// UTC ms.
    pub unlocked_at: i64,
}

/// Everything the Home screen renders in one bounded call.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeSummary {
    pub continue_reading: Vec<ContinueReadingItem>,
    pub today_goals: Vec<ReadingGoalView>,
    pub stats: HomeStats,
    pub recent_achievements: Vec<RecentAchievement>,
    pub next_up: Vec<GameCard>,
}

/// Load the Home summary.
///
/// # Errors
/// Returns [`crate::commands::CommandError`] on database failure.
#[tauri::command]
pub async fn home_summary(state: State<'_, AppState>) -> CommandResult<HomeSummary> {
    Ok(summary(state.db().pool()).await?)
}

/// Build the summary from `pool`; separated from the command so tests can call it.
async fn summary(pool: &sqlx::SqlitePool) -> Result<HomeSummary, crate::db::DbError> {
    let (totals, goals_list, statuses, days, today, unlocks, wishlist, recent) = tokio::try_join!(
        queries::playtime_totals(pool),
        goals::list(pool),
        queries::status_breakdown(pool),
        queries::playtime_by_day(pool),
        home::local_today_index(pool),
        achievements::latest_unlocks(pool, ACHIEVEMENT_LIMIT),
        queries::list_games_by_status(pool, GameStatus::Wishlist, NEXT_UP_LIMIT),
        home::recently_played(pool, CONTINUE_LIMIT),
    )?;
    let totals_by_game = library::totals_map(totals);

    let mut continue_reading = Vec::with_capacity(recent.len());
    for (game_id, last_played_at, last_session_ms) in recent {
        let Some(game) = queries::get_game(pool, game_id).await? else {
            continue;
        };
        continue_reading.push(ContinueReadingItem {
            card: library::card_from_parts(game, totals_by_game.get(&game_id).copied()),
            last_played_at,
            last_session_ms,
        });
    }

    let today_goals: Vec<ReadingGoalView> = goals_list
        .into_iter()
        .filter(|view| view.goal.period == GoalPeriod::Daily)
        .take(DAILY_GOAL_LIMIT)
        .collect();

    let (total_ms, week_ms) = tokio::try_join!(
        goals::playtime_ms_for_period(pool, GoalPeriod::AllTime),
        goals::playtime_ms_for_period(pool, GoalPeriod::Weekly),
    )?;
    let read_days: Vec<i64> = days
        .into_iter()
        .filter(|(_, ms)| *ms > 0)
        .map(|(day, _)| day)
        .collect();
    let current_streak_days =
        i64::try_from(vn_core::stats::current_streak(&read_days, today)).unwrap_or(i64::MAX);

    let next_up = wishlist
        .into_iter()
        .map(|game| {
            let totals = totals_by_game.get(&game.meta.id).copied();
            library::card_from_parts(game, totals)
        })
        .collect();

    Ok(HomeSummary {
        continue_reading,
        today_goals,
        stats: HomeStats {
            total_ms,
            week_ms,
            current_streak_days,
            statuses,
        },
        recent_achievements: unlocks
            .into_iter()
            .map(|(slug, unlocked_at)| RecentAchievement { slug, unlocked_at })
            .collect(),
        next_up,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::goals::{SaveReadingGoalInput, save as save_goal};
    use vn_core::achievements::AchievementUnlock;
    use vn_core::clock::Timestamp;
    use vn_core::model::{DeviceTag, Game, PlaySession, SessionSource, SyncMeta};
    use vn_core::{DeviceId, EntityId};

    async fn seed_game(
        db: &Db,
        dev: &DeviceId,
        now: Timestamp,
        title: &str,
        status: GameStatus,
    ) -> Game {
        let game = Game::new(dev, now, title, status).expect("game");
        queries::upsert_game(db.pool(), &game).await.expect("save");
        game
    }

    async fn seed_session(
        db: &Db,
        dev: &DeviceId,
        now: Timestamp,
        game_id: EntityId,
        started_ms: i64,
        counted_ms: i64,
    ) {
        let started = Timestamp::from_millis(started_ms);
        let ended = Timestamp::from_millis(started_ms + counted_ms);
        let session = PlaySession::new(
            dev,
            now,
            game_id,
            started,
            ended,
            counted_ms,
            SessionSource::Manual,
        )
        .expect("session");
        queries::insert_session(db.pool(), &session)
            .await
            .expect("insert session");
    }

    #[tokio::test]
    async fn empty_library_returns_empty_summary() {
        let db = Db::open_memory().await.expect("db");
        let summary = build_summary(db.pool()).await;
        assert!(summary.continue_reading.is_empty());
        assert!(summary.today_goals.is_empty());
        assert!(summary.recent_achievements.is_empty());
        assert!(summary.next_up.is_empty());
        assert_eq!(summary.stats.total_ms, 0);
        assert_eq!(summary.stats.week_ms, 0);
        assert_eq!(summary.stats.current_streak_days, 0);
        assert_eq!(summary.stats.statuses.total(), 0);
    }

    #[tokio::test]
    async fn continue_reading_orders_by_latest_counted_session_and_skips_deleted() {
        let db = Db::open_memory().await.expect("db");
        let dev = queries::ensure_device_id(db.pool()).await.expect("device");
        let now = Timestamp::now().expect("now");
        let now_ms = now.as_millis();

        let older = seed_game(&db, &dev, now, "Older", GameStatus::Playing).await;
        let newer = seed_game(&db, &dev, now, "Newer", GameStatus::Completed).await;
        let deleted = seed_game(&db, &dev, now, "Deleted", GameStatus::Playing).await;
        let unplayed = seed_game(&db, &dev, now, "Unplayed", GameStatus::Playing).await;

        seed_session(&db, &dev, now, older.meta.id, now_ms - 7_200_000, 600_000).await;
        seed_session(&db, &dev, now, newer.meta.id, now_ms - 3_600_000, 300_000).await;
        // A zero-time session must not count as "played".
        seed_session(&db, &dev, now, unplayed.meta.id, now_ms - 1_800_000, 0).await;
        // Soft-deleted games and their sessions stay out.
        queries::soft_delete_game(db.pool(), deleted.meta.id, now, &dev)
            .await
            .expect("delete");
        seed_session(&db, &dev, now, deleted.meta.id, now_ms - 600_000, 900_000).await;

        let summary = build_summary(db.pool()).await;
        let titles: Vec<&str> = summary
            .continue_reading
            .iter()
            .map(|item| item.card.game.title.as_str())
            .collect();
        assert_eq!(titles, vec!["Newer", "Older"]);
        assert_eq!(
            summary.continue_reading[0].last_played_at,
            now_ms - 3_600_000
        );
        assert_eq!(summary.continue_reading[0].last_session_ms, 300_000);
        assert_eq!(summary.continue_reading[0].card.tracked_ms, 300_000);
        assert_eq!(summary.continue_reading[0].card.total_ms, 300_000);
    }

    #[tokio::test]
    async fn today_goals_only_and_live_progress_are_returned() {
        let db = Db::open_memory().await.expect("db");
        let dev = queries::ensure_device_id(db.pool()).await.expect("device");
        let now = Timestamp::now().expect("now");
        let now_ms = now.as_millis();
        let game = seed_game(&db, &dev, now, "Clannad", GameStatus::Playing).await;
        seed_session(&db, &dev, now, game.meta.id, now_ms - 1_800_000, 600_000).await;

        let save_goal = |title: &'static str, period: GoalPeriod, target: i64| {
            let dev = dev.clone();
            let pool = db.pool().clone();
            async move {
                save_goal(
                    &pool,
                    &dev,
                    SaveReadingGoalInput {
                        id: None,
                        title: title.to_owned(),
                        kind: vn_core::goals::GoalKind::PlaytimeMinutes,
                        period,
                        target_value: target,
                        manual_progress: 0,
                        unit: None,
                        pinned: false,
                        expected_updated_at: None,
                    },
                )
                .await
                .expect("goal")
            }
        };
        save_goal("Daily", GoalPeriod::Daily, 60).await;
        save_goal("Weekly", GoalPeriod::Weekly, 300).await;
        save_goal("Daily 2", GoalPeriod::Daily, 30).await;

        let summary = build_summary(db.pool()).await;
        assert_eq!(summary.today_goals.len(), 2);
        assert!(
            summary
                .today_goals
                .iter()
                .all(|view| view.goal.period == GoalPeriod::Daily)
        );
        assert_eq!(summary.today_goals[0].current_value, 10);
        // All-time and this week include today's 10 counted minutes.
        assert_eq!(summary.stats.total_ms, 600_000);
        assert!(summary.stats.week_ms >= 600_000);
        assert_eq!(summary.stats.statuses.playing, 1);
        assert_eq!(summary.stats.current_streak_days, 1);
    }

    #[tokio::test]
    async fn recent_achievements_are_newest_first_and_skip_tombstones() {
        let db = Db::open_memory().await.expect("db");
        let dev = queries::ensure_device_id(db.pool()).await.expect("device");
        let make = |slug: &str, unlocked_at: i64, deleted: bool| AchievementUnlock {
            meta: SyncMeta {
                id: EntityId::new(),
                updated_at: Timestamp::from_millis(unlocked_at),
                device_id_device: DeviceTag::new(&dev),
                deleted,
            },
            achievement_id: slug.to_owned(),
            unlocked_at: Timestamp::from_millis(unlocked_at),
        };
        achievements::upsert(db.pool(), &make("first-session", 1_000, false))
            .await
            .expect("unlock 1");
        achievements::upsert(db.pool(), &make("streak-3", 3_000, false))
            .await
            .expect("unlock 3");
        achievements::upsert(db.pool(), &make("streak-7", 4_000, false))
            .await
            .expect("unlock 4");
        achievements::upsert(db.pool(), &make("day-2h", 5_000, false))
            .await
            .expect("unlock 5");
        achievements::upsert(db.pool(), &make("night-owl", 9_000, true))
            .await
            .expect("tombstone");

        let summary = build_summary(db.pool()).await;
        let slugs: Vec<&str> = summary
            .recent_achievements
            .iter()
            .map(|item| item.slug.as_str())
            .collect();
        assert_eq!(slugs, vec!["day-2h", "streak-7", "streak-3"]);
        assert_eq!(summary.recent_achievements[0].unlocked_at, 5_000);
    }

    #[tokio::test]
    async fn next_up_lists_live_wishlist_games_bounded() {
        let db = Db::open_memory().await.expect("db");
        let dev = queries::ensure_device_id(db.pool()).await.expect("device");
        let now = Timestamp::now().expect("now");
        for index in 0..6 {
            seed_game(
                &db,
                &dev,
                Timestamp::from_millis(now.as_millis() + index),
                &format!("Wish {index}"),
                GameStatus::Wishlist,
            )
            .await;
        }
        seed_game(&db, &dev, now, "Playing", GameStatus::Playing).await;
        let summary = build_summary(db.pool()).await;
        assert_eq!(summary.next_up.len(), 4);
        assert!(
            summary
                .next_up
                .iter()
                .all(|card| card.game.status == GameStatus::Wishlist)
        );
        assert_eq!(summary.next_up[0].game.title, "Wish 5");
    }

    async fn build_summary(pool: &sqlx::SqlitePool) -> HomeSummary {
        summary(pool).await.expect("summary")
    }
}
