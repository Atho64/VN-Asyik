//! Integration tests for two-device folder sync roundtrips across real `SQLite` DBs and temp folders.

use std::path::PathBuf;

use sqlx::SqlitePool;
use vn_core::clock::Timestamp;
use vn_core::ids::{DeviceId, EntityId};
use vn_core::model::{Chapter, Ending, Game, GameStatus, PlaySession, SessionSource};

use vn_tracker_lib::db::Db;
use vn_tracker_lib::db::queries;
use vn_tracker_lib::sync;

fn temp_folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vntracker-sync-it-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create folder");
    dir
}

struct Device {
    db: Db,
    device_id: DeviceId,
}

async fn device() -> Device {
    let db = Db::open_memory().await.expect("db");
    let device_id = queries::ensure_device_id(db.pool()).await.expect("device");
    Device { db, device_id }
}

async fn add_game(device: &Device, title: &str, at_ms: i64) -> EntityId {
    let game = Game::new(
        &device.device_id,
        Timestamp::from_millis(at_ms),
        title,
        GameStatus::Playing,
    )
    .expect("game");
    queries::upsert_game(device.db.pool(), &game)
        .await
        .expect("insert");
    game.meta.id
}

/// A game's title as the UI would see it: tombstoned rows count as absent.
///
/// Without the `deleted = 0` filter this returns a row for a soft-deleted game,
/// which made the deletion test pass for the wrong reason until it was fixed.
async fn title_of(pool: &SqlitePool, id: EntityId) -> Option<String> {
    use sqlx::Row as _;
    sqlx::query("SELECT title FROM games WHERE id = ? AND deleted = 0")
        .bind(id.to_string())
        .fetch_optional(pool)
        .await
        .expect("query")
        .map(|row| row.get::<String, _>("title"))
}

#[tokio::test]
async fn a_game_created_on_one_device_appears_on_the_other() {
    let folder = temp_folder("basic");
    let a = device().await;
    let b = device().await;

    let game = add_game(&a, "Shared Title", 1_000).await;
    assert_eq!(
        title_of(a.db.pool(), game).await.as_deref(),
        Some("Shared Title")
    );
    assert!(title_of(b.db.pool(), game).await.is_none());

    // A writes its payload, B pulls it.
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a syncs");

    let outcome = sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b syncs");
    assert_eq!(outcome.peers, 1);
    assert_eq!(
        title_of(b.db.pool(), game).await.as_deref(),
        Some("Shared Title")
    );

    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn portable_transfer_merges_without_a_shared_folder_and_preserves_deletes() {
    let a = device().await;
    let b = device().await;
    let game = add_game(&a, "Portable VN", 1_000).await;
    let payload = sync::collect_local(a.db.pool(), &a.device_id)
        .await
        .expect("export");
    let encoded = serde_json::to_string(&payload).expect("encode");
    let imported = serde_json::from_str(&encoded).expect("decode");
    let result = sync::merge_transfer(b.db.pool(), &b.device_id, &imported)
        .await
        .expect("import");
    assert_eq!(result.peers, 1);
    assert_eq!(
        title_of(b.db.pool(), game).await.as_deref(),
        Some("Portable VN")
    );
    let repeated = sync::merge_transfer(b.db.pool(), &b.device_id, &imported)
        .await
        .expect("repeat");
    assert_eq!(repeated.pulled, 0, "reimport must be idempotent");

    let mut deleted = queries::get_game(a.db.pool(), game)
        .await
        .expect("read")
        .expect("game");
    deleted.meta.deleted = true;
    deleted.meta = deleted.meta.touch(Timestamp::from_millis(2_000));
    queries::upsert_game(a.db.pool(), &deleted)
        .await
        .expect("delete");
    let payload = sync::collect_local(a.db.pool(), &a.device_id)
        .await
        .expect("export deletion");
    sync::merge_transfer(b.db.pool(), &b.device_id, &payload)
        .await
        .expect("import deletion");
    assert!(title_of(b.db.pool(), game).await.is_none());
    sync::merge_transfer(b.db.pool(), &b.device_id, &imported)
        .await
        .expect("stale import");
    assert!(
        title_of(b.db.pool(), game).await.is_none(),
        "stale transfer must not resurrect deleted game"
    );
}

#[tokio::test]
async fn portable_transfer_refuses_newer_schema_before_writing_any_rows() {
    let a = device().await;
    let b = device().await;
    let game = add_game(&a, "Too new", 1_000).await;
    let mut payload = sync::collect_local(a.db.pool(), &a.device_id)
        .await
        .expect("export");
    payload.schema_version = vn_core::migration::SCHEMA_VERSION + 1;
    assert!(matches!(
        sync::merge_transfer(b.db.pool(), &b.device_id, &payload).await,
        Err(sync::SyncError::PayloadTooNew { .. })
    ));
    assert!(title_of(b.db.pool(), game).await.is_none());
}

#[tokio::test]
async fn invalid_session_rolls_back_earlier_transfer_tombstones_and_chapters() {
    let a = device().await;
    let b = device().await;
    let game = add_game(&a, "Original title", 1_000).await;
    let chapter = Chapter::new(
        &a.device_id,
        Timestamp::from_millis(1_000),
        game,
        "Original chapter",
        1,
    )
    .expect("chapter");
    queries::upsert_chapter(a.db.pool(), &chapter)
        .await
        .expect("insert chapter");
    let session = PlaySession::new(
        &a.device_id,
        Timestamp::from_millis(1_000),
        game,
        Timestamp::from_millis(100),
        Timestamp::from_millis(200),
        100,
        SessionSource::AndroidUsage,
    )
    .expect("session");
    queries::insert_session(a.db.pool(), &session)
        .await
        .expect("insert session");
    let mut payload = sync::collect_local(a.db.pool(), &a.device_id)
        .await
        .expect("export");
    sync::merge_transfer(b.db.pool(), &b.device_id, &payload)
        .await
        .expect("initial transfer");
    let original = payload.games[0].clone();

    payload.games[0].meta = payload.games[0]
        .meta
        .tombstone(Timestamp::from_millis(5_000));
    payload.chapters[0].name = "Changed before failure".to_owned();
    payload.chapters[0].meta = payload.chapters[0]
        .meta
        .touch(Timestamp::from_millis(5_000));
    let added = Game::new(
        &a.device_id,
        Timestamp::from_millis(5_000),
        "New before failure",
        GameStatus::Wishlist,
    )
    .expect("game");
    payload.games.push(added.clone());
    let mut invalid = session.clone();
    invalid.meta.id = EntityId::new();
    invalid.counted_ms = -1;
    payload.sessions.push(invalid);

    assert!(
        sync::merge_transfer(b.db.pool(), &b.device_id, &payload)
            .await
            .is_err()
    );
    assert_eq!(
        queries::list_games_including_deleted(b.db.pool())
            .await
            .expect("games"),
        vec![original]
    );
    assert_eq!(
        title_of(b.db.pool(), game).await.as_deref(),
        Some("Original title")
    );
    assert_eq!(
        queries::list_chapters(b.db.pool(), game)
            .await
            .expect("chapters"),
        vec![chapter]
    );
    assert_eq!(
        queries::list_sessions(b.db.pool(), game)
            .await
            .expect("sessions"),
        vec![session]
    );
    assert!(title_of(b.db.pool(), added.meta.id).await.is_none());
}

#[tokio::test]
async fn invalid_ending_rolls_back_transfer_sessions_and_negative_idle_time_is_rejected() {
    let a = device().await;
    let b = device().await;
    let game = add_game(&a, "Must remain absent", 1_000).await;
    let mut payload = sync::collect_local(a.db.pool(), &a.device_id)
        .await
        .expect("export");
    let session = PlaySession::new(
        &a.device_id,
        Timestamp::from_millis(1_000),
        game,
        Timestamp::from_millis(100),
        Timestamp::from_millis(200),
        100,
        SessionSource::AndroidUsage,
    )
    .expect("session");
    payload.sessions.push(session);
    payload.endings.push(
        Ending::new(
            &a.device_id,
            Timestamp::from_millis(1_000),
            EntityId::new(),
            "Missing parent",
        )
        .expect("ending"),
    );

    assert!(
        sync::merge_transfer(b.db.pool(), &b.device_id, &payload)
            .await
            .is_err()
    );
    assert!(title_of(b.db.pool(), game).await.is_none());
    assert_eq!(
        queries::list_sessions(b.db.pool(), game)
            .await
            .expect("sessions")
            .len(),
        0
    );

    payload.endings.clear();
    payload.sessions[0].afk_ms = -1;
    assert!(
        sync::merge_transfer(b.db.pool(), &b.device_id, &payload)
            .await
            .is_err()
    );
    assert!(title_of(b.db.pool(), game).await.is_none());
}

#[tokio::test]
async fn a_newer_edit_wins_and_the_older_value_does_not_come_back() {
    let folder = temp_folder("newer");
    let a = device().await;
    let b = device().await;

    let game = add_game(&a, "Original", 1_000).await;
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b");

    // B edits later than A's original write.
    let mut edited = queries::get_game(b.db.pool(), game)
        .await
        .expect("get")
        .expect("exists");
    edited.title = "B's newer title".to_owned();
    edited.meta = edited.meta.touch(Timestamp::from_millis(5_000));
    queries::upsert_game(b.db.pool(), &edited)
        .await
        .expect("edit b");

    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b push");
    let outcome = sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a pull");

    assert_eq!(
        title_of(a.db.pool(), game).await.as_deref(),
        Some("B's newer title"),
    );
    assert!(
        outcome
            .conflicts
            .iter()
            .any(|c| c.record_id == game.to_string()),
        "the overwrite should be reported, got {:?}",
        outcome.conflicts,
    );

    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn a_deletion_travels_instead_of_the_game_coming_back() {
    // The resurrection bug: deleting on one device and then syncing must not
    // restore the row from the other device's older copy.
    let folder = temp_folder("delete");
    let a = device().await;
    let b = device().await;

    let game = add_game(&a, "Doomed", 1_000).await;
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b");
    assert!(title_of(b.db.pool(), game).await.is_some());

    // A deletes it, later.
    let mut gone = queries::get_game(a.db.pool(), game)
        .await
        .expect("get")
        .expect("exists");
    gone.meta = gone.meta.tombstone(Timestamp::from_millis(9_000));
    queries::upsert_game(a.db.pool(), &gone)
        .await
        .expect("delete a");

    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a push");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b pull");
    assert!(
        title_of(b.db.pool(), game).await.is_none(),
        "the tombstone must reach B",
    );

    // And a second round must not resurrect it either.
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b push");
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a pull");
    assert!(title_of(a.db.pool(), game).await.is_none());

    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn a_chapter_rename_survives_a_round_trip() {
    // Chapter renames and routes live in columns the model did not originally
    // carry. Without them in the payload, renaming on one device would be undone
    // by the next sync.
    let folder = temp_folder("rename");
    let a = device().await;
    let b = device().await;

    let game = add_game(&a, "With Chapters", 1_000).await;
    let mut chapter = Chapter::new(
        &a.device_id,
        Timestamp::from_millis(1_000),
        game,
        "70_終章_0726",
        1,
    )
    .expect("chapter");
    chapter.display_name = Some("Final Chapter".to_owned());
    chapter.route_name = Some("Final".to_owned());
    chapter.route_key = Some("route:70".to_owned());
    chapter.position = Some("7月26日".to_owned());
    chapter.renamed = true;
    queries::upsert_chapter(a.db.pool(), &chapter)
        .await
        .expect("insert");

    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b");

    let on_b = queries::list_chapters(b.db.pool(), game)
        .await
        .expect("chapters");
    assert_eq!(on_b.len(), 1);
    assert_eq!(
        on_b[0].display_name.as_deref(),
        Some("Final Chapter"),
        "the rename must survive, got {on_b:?}",
    );
    assert_eq!(on_b[0].route_name.as_deref(), Some("Final"));
    assert_eq!(on_b[0].position.as_deref(), Some("7月26日"));
    assert!(on_b[0].renamed);

    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn syncing_twice_changes_nothing_the_second_time() {
    // A merge must be idempotent, or every sync would produce conflicts forever.
    let folder = temp_folder("idempotent");
    let a = device().await;
    let b = device().await;

    let game = add_game(&a, "Stable", 1_000).await;
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b");

    let second = sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b again");
    assert_eq!(second.pulled, 0, "nothing new to pull");
    assert_eq!(
        second.conflicts.len(),
        0,
        "conflicts: {:?}",
        second.conflicts
    );

    let twice = sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a again");
    assert_eq!(twice.pulled, 0);
    assert_eq!(twice.conflicts.len(), 0, "conflicts: {:?}", twice.conflicts);

    assert!(title_of(a.db.pool(), game).await.is_some());
    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn a_conflict_is_reported_once_then_never_again() {
    // A edits a game after both devices hold it. The first sync on A
    // reports the discard once; a second sync before B adopts reports
    // nothing — the same discard must not be re-logged on every re-sync.
    // B then adopts A's title and reports the discard once, on its side.
    let folder = temp_folder("local-win");
    let a = device().await;
    let b = device().await;

    let game = add_game(&a, "Original", 1_000).await;
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b");

    // A edits later than anything B holds.
    let mut edited = queries::get_game(a.db.pool(), game)
        .await
        .expect("get")
        .expect("exists");
    edited.title = "A's newer title".to_owned();
    edited.meta = edited.meta.touch(Timestamp::from_millis(5_000));
    queries::upsert_game(a.db.pool(), &edited)
        .await
        .expect("edit a");

    let a_first = sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a push");
    assert_eq!(a_first.pulled, 0, "A already holds the winner");
    assert_eq!(
        a_first.conflicts.len(),
        1,
        "the discard is reported once, got {:?}",
        a_first.conflicts
    );
    assert_eq!(a_first.conflicts[0].record_id, game.to_string());

    // Simulate the run being recorded, as the sync command does: the next
    // sync must treat this discard as already reported.
    sqlx::query(
        "INSERT INTO sync_runs (id, peer_device, pushed, pulled, conflicts, started_at, finished_at, outcome) \
         VALUES ('run-1', NULL, 0, 0, 1, 0, 1, 'ok')",
    )
    .execute(a.db.pool())
    .await
    .expect("record run");
    let logged = &a_first.conflicts[0];
    sqlx::query(
        "INSERT INTO sync_conflicts (id, run_id, table_name, record_id, kept, reason, \
         discarded_updated_at, discarded_device, created_at) \
         VALUES ('c1', 'run-1', ?, ?, ?, ?, ?, NULL, 1)",
    )
    .bind(&logged.table)
    .bind(&logged.record_id)
    .bind(&logged.kept)
    .bind(&logged.reason)
    .bind(logged.discarded_updated_at_ms)
    .execute(a.db.pool())
    .await
    .expect("log the first conflict");

    let a_again = sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a again");
    assert_eq!(a_again.pulled, 0);
    assert!(
        a_again.conflicts.is_empty(),
        "re-sync must not re-report the same discard, got {:?}",
        a_again.conflicts
    );

    let b_pull = sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b pull");
    assert_eq!(
        title_of(b.db.pool(), game).await.as_deref(),
        Some("A's newer title")
    );
    assert_eq!(
        b_pull.conflicts.len(),
        1,
        "the adopting device logs the discard once"
    );
    assert_eq!(b_pull.conflicts[0].record_id, game.to_string());

    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn a_corrupt_peer_file_is_reported_and_does_not_block_the_rest() {
    let folder = temp_folder("corrupt");
    let a = device().await;
    let b = device().await;

    add_game(&a, "Good Title", 1_000).await;
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a");

    // Something unreadable lands in the folder, as a half-written file or a
    // deleted-from-sync placeholder could.
    std::fs::write(folder.join("vntracker-broken.json"), "{not json").expect("write corrupt");

    let outcome = sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b syncs anyway");

    assert_eq!(outcome.peers, 1, "the good peer was still merged");
    assert_eq!(outcome.skipped.len(), 1);
    assert!(outcome.skipped[0].file.contains("broken"));

    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn a_payload_from_a_newer_schema_is_skipped_rather_than_misread() {
    // Merging rows written by a future version could drop fields that version
    // added, silently corrupting the library.
    let folder = temp_folder("future");
    let a = device().await;
    add_game(&a, "From The Future", 1_000).await;
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a");
    // Rewrite the file claiming a newer schema.
    let file = folder.join(sync::payload_file_name(a.device_id.as_str()));
    let text = std::fs::read_to_string(&file).expect("read");
    let mut value: serde_json::Value = serde_json::from_str(&text).expect("parse");
    value["schema_version"] = serde_json::json!(99);
    // Give it another device id so it is not treated as our own file.
    value["device_id"] = serde_json::json!("01a00000-0000-7000-8000-0000000000ff");
    std::fs::write(folder.join("vntracker-future.json"), value.to_string()).expect("write");

    let b = device().await;
    let outcome = sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b syncs");
    assert!(
        outcome
            .skipped
            .iter()
            .any(|s| s.reason.contains("newer version")),
        "expected a schema refusal, got {:?}",
        outcome.skipped,
    );

    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn achievement_unlocks_merge_to_the_earliest_date_and_converge() {
    use vn_core::achievements::AchievementUnlock;
    use vn_core::model::SyncMeta;
    use vn_tracker_lib::db::achievements;

    let a = device().await;
    let b = device().await;
    // Both devices earned the same achievement; A earned it earlier, B edited
    // its row later. The earliest unlock date must win on both devices.
    let early = AchievementUnlock {
        meta: SyncMeta::new(&a.device_id, Timestamp::from_millis(5_000)),
        achievement_id: "first-session".to_owned(),
        unlocked_at: Timestamp::from_millis(1_000),
    };
    let late = AchievementUnlock {
        meta: SyncMeta::new(&b.device_id, Timestamp::from_millis(2_000)),
        achievement_id: "first-session".to_owned(),
        unlocked_at: Timestamp::from_millis(9_000),
    };
    achievements::upsert(a.db.pool(), &early)
        .await
        .expect("a unlock");
    achievements::upsert(b.db.pool(), &late)
        .await
        .expect("b unlock");

    let payload_a = sync::collect_local(a.db.pool(), &a.device_id)
        .await
        .expect("export a");
    let outcome = sync::merge_transfer(b.db.pool(), &b.device_id, &payload_a)
        .await
        .expect("b pulls");
    assert!(
        outcome
            .conflicts
            .iter()
            .any(|c| c.table == "achievement_unlocks" && c.reason == "unlock_wins"),
        "the monotonic pick must be logged: {:?}",
        outcome.conflicts
    );
    let rows_b = achievements::list_all_including_deleted(b.db.pool())
        .await
        .expect("b rows");
    assert_eq!(rows_b.len(), 1, "one row per slug, not per UUID");
    assert_eq!(
        rows_b[0].unlocked_at.as_millis(),
        1_000,
        "earliest unlock wins"
    );

    // The other direction converges on the same date.
    let payload_b = sync::collect_local(b.db.pool(), &b.device_id)
        .await
        .expect("export b");
    sync::merge_transfer(a.db.pool(), &a.device_id, &payload_b)
        .await
        .expect("a pulls");
    let rows_a = achievements::list_all_including_deleted(a.db.pool())
        .await
        .expect("a rows");
    assert_eq!(rows_a.len(), 1);
    assert_eq!(rows_a[0].unlocked_at.as_millis(), 1_000);

    // Re-importing the same payload writes nothing.
    let again = sync::merge_transfer(b.db.pool(), &b.device_id, &payload_a)
        .await
        .expect("repeat");
    assert_eq!(again.pulled, 0, "re-merge must be a no-op");
}

#[tokio::test]
async fn a_deleted_unlock_copy_never_revokes_a_live_unlock() {
    use vn_core::achievements::AchievementUnlock;
    use vn_core::model::SyncMeta;
    use vn_tracker_lib::db::achievements;

    let a = device().await;
    let b = device().await;
    let live = AchievementUnlock {
        meta: SyncMeta::new(&b.device_id, Timestamp::from_millis(1_000)),
        achievement_id: "night-owl".to_owned(),
        unlocked_at: Timestamp::from_millis(500),
    };
    achievements::upsert(b.db.pool(), &live)
        .await
        .expect("live");
    let mut dead = AchievementUnlock {
        meta: SyncMeta::new(&a.device_id, Timestamp::from_millis(9_000)),
        achievement_id: "night-owl".to_owned(),
        unlocked_at: Timestamp::from_millis(100),
    };
    dead.meta.deleted = true;
    achievements::upsert(a.db.pool(), &dead)
        .await
        .expect("tombstone");

    let payload = sync::collect_local(a.db.pool(), &a.device_id)
        .await
        .expect("export");
    sync::merge_transfer(b.db.pool(), &b.device_id, &payload)
        .await
        .expect("merge");
    let rows = achievements::list_all_including_deleted(b.db.pool())
        .await
        .expect("rows");
    assert_eq!(rows.len(), 1);
    assert!(
        !rows[0].meta.deleted,
        "a newer tombstone must not revoke an unlock"
    );
    assert_eq!(rows[0].unlocked_at.as_millis(), 500);
}

#[tokio::test]
async fn collections_and_memberships_sync_dedupe_pairs_and_propagate_removal() {
    use vn_core::collections::CollectionItem;
    use vn_core::model::SyncMeta;
    use vn_tracker_lib::db::collections as db_collections;

    let folder = temp_folder("collections");
    let a = device().await;
    let b = device().await;
    let game = add_game(&a, "Collection VN", 1_000).await;
    let collection = db_collections::create(a.db.pool(), &a.device_id, "Favorites".to_owned())
        .await
        .expect("create collection");

    // Collection travels before any membership exists.
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a push");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b pull");
    let views_b = db_collections::list(b.db.pool()).await.expect("list b");
    assert_eq!(views_b.len(), 1);
    assert_eq!(views_b[0].collection.name, "Favorites");

    // Both devices add the same game to the same collection independently,
    // producing two UUID rows for one pair.
    let item_a = CollectionItem {
        meta: SyncMeta::new(&a.device_id, Timestamp::from_millis(2_000)),
        collection_id: collection.meta.id,
        game_id: game,
        position: 0,
        created_at: Timestamp::from_millis(2_000),
    };
    let item_b = CollectionItem {
        meta: SyncMeta::new(&b.device_id, Timestamp::from_millis(3_000)),
        collection_id: collection.meta.id,
        game_id: game,
        position: 0,
        created_at: Timestamp::from_millis(3_000),
    };
    db_collections::upsert_item(a.db.pool(), &item_a)
        .await
        .expect("item a");
    db_collections::upsert_item(b.db.pool(), &item_b)
        .await
        .expect("item b");

    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a push item");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b merge item");
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a converge");

    for dev in [&a, &b] {
        let views = db_collections::list(dev.db.pool()).await.expect("list");
        assert_eq!(views.len(), 1);
        assert_eq!(
            views[0].game_ids,
            vec![game.to_string()],
            "exactly one live membership per pair"
        );
        let rows = db_collections::list_items_including_deleted(dev.db.pool())
            .await
            .expect("rows");
        let live = rows.iter().filter(|row| !row.meta.deleted).count();
        assert_eq!(live, 1, "dedupe keeps one live row per pair");
        let survivor = rows.iter().find(|row| !row.meta.deleted).expect("live row");
        assert_eq!(
            survivor.meta.id, item_a.meta.id,
            "earliest created_at wins the pair"
        );
    }

    // Removing the game tombstones the survivor and travels to the peer.
    db_collections::remove_game(a.db.pool(), &a.device_id, collection.meta.id, game)
        .await
        .expect("remove");
    sync::sync_folder(a.db.pool(), &a.device_id, &folder)
        .await
        .expect("a push remove");
    sync::sync_folder(b.db.pool(), &b.device_id, &folder)
        .await
        .expect("b pull remove");
    let views_b = db_collections::list(b.db.pool()).await.expect("list b");
    assert_eq!(views_b[0].item_count, 0);

    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn legacy_payload_without_collection_fields_decodes_as_empty() {
    let a = device().await;
    let game = add_game(&a, "Legacy", 1_000).await;
    let mut value = serde_json::to_value(
        sync::collect_local(a.db.pool(), &a.device_id)
            .await
            .expect("collect"),
    )
    .expect("value");
    let object = value.as_object_mut().expect("object");
    object.remove("collections");
    object.remove("collection_items");
    let decoded: sync::SyncPayload = serde_json::from_value(value).expect("decode legacy");
    assert!(decoded.collections.is_empty());
    assert!(decoded.collection_items.is_empty());
    assert!(decoded.games.iter().any(|row| row.meta.id == game));
}
