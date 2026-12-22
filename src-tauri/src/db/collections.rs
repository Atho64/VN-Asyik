//! `SQLite` persistence for user-curated collections (migration 0044).
//!
//! Every read joins the live parents (`collections` and `games`) so orphan or
//! soft-deleted rows never surface; the membership rows themselves stay intact
//! so undeleting a game restores it to its collections.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use sqlx::{Executor, FromRow, Sqlite, SqlitePool};
use vn_core::collections::{Collection, CollectionItem};
use vn_core::model::{DeviceTag, SyncMeta};
use vn_core::{DeviceId, EntityId, Timestamp};

use super::DbError;
use crate::commands::{CommandError, CommandResult};

#[derive(Debug, FromRow)]
struct CollectionRow {
    id: String,
    name: String,
    description: String,
    pinned: bool,
    position: i64,
    created_at: i64,
    updated_at: i64,
    device_id: String,
    deleted: bool,
}

impl TryFrom<CollectionRow> for Collection {
    type Error = DbError;

    fn try_from(row: CollectionRow) -> Result<Self, Self::Error> {
        Ok(Self {
            meta: SyncMeta {
                id: EntityId::parse(&row.id).map_err(|e| DbError::Corrupt(e.to_string()))?,
                updated_at: Timestamp::from_millis(row.updated_at),
                device_id_device: DeviceTag::new(
                    &DeviceId::parse(&row.device_id)
                        .map_err(|e| DbError::Corrupt(e.to_string()))?,
                ),
                deleted: row.deleted,
            },
            name: row.name,
            description: row.description,
            pinned: row.pinned,
            position: row.position,
            created_at: Timestamp::from_millis(row.created_at),
        })
    }
}

#[derive(Debug, FromRow)]
struct ItemRow {
    id: String,
    collection_id: String,
    game_id: String,
    position: i64,
    created_at: i64,
    updated_at: i64,
    device_id: String,
    deleted: bool,
}

impl TryFrom<ItemRow> for CollectionItem {
    type Error = DbError;

    fn try_from(row: ItemRow) -> Result<Self, Self::Error> {
        Ok(Self {
            meta: SyncMeta {
                id: EntityId::parse(&row.id).map_err(|e| DbError::Corrupt(e.to_string()))?,
                updated_at: Timestamp::from_millis(row.updated_at),
                device_id_device: DeviceTag::new(
                    &DeviceId::parse(&row.device_id)
                        .map_err(|e| DbError::Corrupt(e.to_string()))?,
                ),
                deleted: row.deleted,
            },
            collection_id: EntityId::parse(&row.collection_id)
                .map_err(|e| DbError::Corrupt(e.to_string()))?,
            game_id: EntityId::parse(&row.game_id).map_err(|e| DbError::Corrupt(e.to_string()))?,
            position: row.position,
            created_at: Timestamp::from_millis(row.created_at),
        })
    }
}

/// A live collection with its live member count and ordered game ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionView {
    pub collection: Collection,
    pub item_count: i64,
    /// Live member game ids in manual order.
    pub game_ids: Vec<String>,
}

/// Payload for renaming, describing, or pinning a collection.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCollectionInput {
    pub id: EntityId,
    pub name: Option<String>,
    pub description: Option<String>,
    pub pinned: Option<bool>,
    pub expected_updated_at: Option<i64>,
}

const COLLECTION_COLUMNS: &str = "id, name, description, pinned, position, created_at, \
     updated_at, device_id, deleted";
const ITEM_COLUMNS: &str =
    "id, collection_id, game_id, position, created_at, updated_at, device_id, deleted";

async fn live_items(
    pool: &SqlitePool,
    collection_id: EntityId,
) -> Result<Vec<CollectionItem>, DbError> {
    let rows: Vec<ItemRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM collection_items i \
         WHERE i.collection_id = ? AND i.deleted = 0 \
           AND EXISTS (SELECT 1 FROM collections c WHERE c.id = i.collection_id AND c.deleted = 0) \
           AND EXISTS (SELECT 1 FROM games g WHERE g.id = i.game_id AND g.deleted = 0) \
         ORDER BY i.position ASC, i.created_at ASC, i.id ASC"
    )))
    .bind(collection_id.to_string())
    .fetch_all(pool)
    .await?;
    rows.into_iter().map(CollectionItem::try_from).collect()
}

fn view_of(collection: Collection, items: &[CollectionItem]) -> CollectionView {
    CollectionView {
        collection,
        item_count: i64::try_from(items.len()).unwrap_or(i64::MAX),
        game_ids: items.iter().map(|item| item.game_id.to_string()).collect(),
    }
}

/// Live collections in display order (pinned first, then manual position, then name).
pub async fn list(pool: &SqlitePool) -> Result<Vec<CollectionView>, DbError> {
    let rows: Vec<CollectionRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLLECTION_COLUMNS} FROM collections \
         WHERE deleted = 0 \
         ORDER BY pinned DESC, position ASC, name COLLATE NOCASE ASC, id ASC"
    )))
    .fetch_all(pool)
    .await?;
    let mut views = Vec::with_capacity(rows.len());
    for row in rows {
        let collection = Collection::try_from(row)?;
        let items = live_items(pool, collection.meta.id).await?;
        views.push(view_of(collection, &items));
    }
    Ok(views)
}

async fn view_for(pool: &SqlitePool, id: EntityId) -> Result<Option<CollectionView>, DbError> {
    let row: Option<CollectionRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLLECTION_COLUMNS} FROM collections WHERE id = ? AND deleted = 0"
    )))
    .bind(id.to_string())
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let collection = Collection::try_from(row)?;
    let items = live_items(pool, id).await?;
    Ok(Some(view_of(collection, &items)))
}

/// Every collection row, including tombstones, for sync and backup export.
pub async fn list_all_including_deleted<'e, E>(executor: E) -> Result<Vec<Collection>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<CollectionRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLLECTION_COLUMNS} FROM collections ORDER BY created_at ASC, id ASC"
    )))
    .fetch_all(executor)
    .await?;
    rows.into_iter().map(Collection::try_from).collect()
}

/// Every membership row, including tombstones, for sync and backup export.
pub async fn list_items_including_deleted<'e, E>(
    executor: E,
) -> Result<Vec<CollectionItem>, DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<ItemRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM collection_items ORDER BY created_at ASC, id ASC"
    )))
    .fetch_all(executor)
    .await?;
    rows.into_iter().map(CollectionItem::try_from).collect()
}

/// Insert or replace a collection row (save, sync, and backup import).
pub async fn upsert<'e, E>(executor: E, collection: &Collection) -> Result<(), DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO collections \
            (id, name, description, pinned, position, created_at, updated_at, device_id, deleted) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
            name = excluded.name, \
            description = excluded.description, \
            pinned = excluded.pinned, \
            position = excluded.position, \
            created_at = excluded.created_at, \
            updated_at = excluded.updated_at, \
            device_id = excluded.device_id, \
            deleted = excluded.deleted",
    )
    .bind(collection.meta.id.to_string())
    .bind(&collection.name)
    .bind(&collection.description)
    .bind(collection.pinned)
    .bind(collection.position)
    .bind(collection.created_at.as_millis())
    .bind(collection.meta.updated_at.as_millis())
    .bind(collection.meta.device_id_device.device().as_str())
    .bind(collection.meta.deleted)
    .execute(executor)
    .await?;
    Ok(())
}

/// Insert or replace a membership row (save, sync, and backup import).
pub async fn upsert_item<'e, E>(executor: E, item: &CollectionItem) -> Result<(), DbError>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO collection_items \
            (id, collection_id, game_id, position, created_at, updated_at, device_id, deleted) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
            collection_id = excluded.collection_id, \
            game_id = excluded.game_id, \
            position = excluded.position, \
            created_at = excluded.created_at, \
            updated_at = excluded.updated_at, \
            device_id = excluded.device_id, \
            deleted = excluded.deleted",
    )
    .bind(item.meta.id.to_string())
    .bind(item.collection_id.to_string())
    .bind(item.game_id.to_string())
    .bind(item.position)
    .bind(item.created_at.as_millis())
    .bind(item.meta.updated_at.as_millis())
    .bind(item.meta.device_id_device.device().as_str())
    .bind(item.meta.deleted)
    .execute(executor)
    .await?;
    Ok(())
}

fn now() -> CommandResult<Timestamp> {
    Timestamp::now().map_err(Into::into)
}

fn next_updated(now: Timestamp, previous_ms: i64) -> Timestamp {
    Timestamp::from_millis(now.as_millis().max(previous_ms + 1))
}

/// Create a new collection at the end of the manual order.
///
/// # Errors
/// `invalid` for a blank/over-long name, or a database failure.
pub async fn create(
    pool: &SqlitePool,
    device: &DeviceId,
    name: String,
) -> CommandResult<Collection> {
    let timestamp = now()?;
    let next_position: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM collections WHERE deleted = 0",
    )
    .fetch_one(pool)
    .await
    .map_err(DbError::from)?;
    let mut collection = Collection {
        meta: SyncMeta::new(device, timestamp),
        name,
        description: String::new(),
        pinned: false,
        position: next_position,
        created_at: timestamp,
    };
    collection
        .validate()
        .map_err(|err| CommandError::new("invalid", err))?;
    upsert(pool, &collection).await?;
    Ok(collection)
}

/// Apply a partial update (name, description, pinned) to a live collection.
///
/// # Errors
/// `not_found` for an unknown/deleted collection, `conflict` on a stale
/// revision, `invalid` for bad text, or a database failure.
pub async fn update(
    pool: &SqlitePool,
    device: &DeviceId,
    input: UpdateCollectionInput,
) -> CommandResult<Collection> {
    let row: Option<CollectionRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLLECTION_COLUMNS} FROM collections WHERE id = ? AND deleted = 0"
    )))
    .bind(input.id.to_string())
    .fetch_optional(pool)
    .await
    .map_err(DbError::from)?;
    let Some(row) = row else {
        return Err(CommandError::new("not_found", "Collection not found"));
    };
    let mut collection = Collection::try_from(row)?;
    if let Some(expected) = input.expected_updated_at
        && collection.meta.updated_at.as_millis() != expected
    {
        return Err(CommandError::new(
            "conflict",
            "Collection was updated elsewhere",
        ));
    }
    if let Some(name) = input.name {
        collection.name = name;
    }
    if let Some(description) = input.description {
        collection.description = description;
    }
    if let Some(pinned) = input.pinned {
        collection.pinned = pinned;
    }
    collection
        .validate()
        .map_err(|err| CommandError::new("invalid", err))?;
    let timestamp = now()?;
    collection.meta.updated_at = next_updated(timestamp, collection.meta.updated_at.as_millis());
    collection.meta.device_id_device = DeviceTag::new(device);
    upsert(pool, &collection).await?;
    Ok(collection)
}

/// Soft-delete a collection so folder sync propagates the tombstone.
///
/// Membership rows are left untouched: every view joins the live collection, so
/// they stay hidden while the collection is deleted and the games themselves
/// are never touched.
///
/// # Errors
/// `not_found` for an unknown/deleted collection, or a database failure.
pub async fn delete(pool: &SqlitePool, device: &DeviceId, id: EntityId) -> CommandResult<()> {
    let row: Option<CollectionRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLLECTION_COLUMNS} FROM collections WHERE id = ? AND deleted = 0"
    )))
    .bind(id.to_string())
    .fetch_optional(pool)
    .await
    .map_err(DbError::from)?;
    let Some(row) = row else {
        return Err(CommandError::new("not_found", "Collection not found"));
    };
    let mut collection = Collection::try_from(row)?;
    let timestamp = now()?;
    collection.meta.deleted = true;
    collection.meta.updated_at = next_updated(timestamp, collection.meta.updated_at.as_millis());
    collection.meta.device_id_device = DeviceTag::new(device);
    upsert(pool, &collection).await?;
    Ok(())
}

/// Add a live game to a live collection; idempotent when the pair already exists.
///
/// # Errors
/// `not_found` when the collection or game is missing/deleted, or a database failure.
pub async fn add_game(
    pool: &SqlitePool,
    device: &DeviceId,
    collection_id: EntityId,
    game_id: EntityId,
) -> CommandResult<CollectionItem> {
    let collection_exists: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM collections WHERE id = ? AND deleted = 0")
            .bind(collection_id.to_string())
            .fetch_optional(pool)
            .await
            .map_err(DbError::from)?;
    if collection_exists.is_none() {
        return Err(CommandError::new("not_found", "Collection not found"));
    }
    let game_exists: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM games WHERE id = ? AND deleted = 0")
            .bind(game_id.to_string())
            .fetch_optional(pool)
            .await
            .map_err(DbError::from)?;
    if game_exists.is_none() {
        return Err(CommandError::new("not_found", "Game not found"));
    }

    let existing: Option<ItemRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ITEM_COLUMNS} FROM collection_items \
         WHERE collection_id = ? AND game_id = ? AND deleted = 0"
    )))
    .bind(collection_id.to_string())
    .bind(game_id.to_string())
    .fetch_optional(pool)
    .await
    .map_err(DbError::from)?;
    if let Some(row) = existing {
        return Ok(CollectionItem::try_from(row)?);
    }

    let timestamp = now()?;
    let next_position: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM collection_items \
         WHERE collection_id = ? AND deleted = 0",
    )
    .bind(collection_id.to_string())
    .fetch_one(pool)
    .await
    .map_err(DbError::from)?;
    let item = CollectionItem {
        meta: SyncMeta::new(device, timestamp),
        collection_id,
        game_id,
        position: next_position,
        created_at: timestamp,
    };
    upsert_item(pool, &item).await?;
    Ok(item)
}

/// Remove a game from a collection by tombstoning its live membership row.
///
/// Idempotent: removing a pair that is not present succeeds without writing.
///
/// # Errors
/// Returns a database failure when the write fails.
pub async fn remove_game(
    pool: &SqlitePool,
    device: &DeviceId,
    collection_id: EntityId,
    game_id: EntityId,
) -> CommandResult<()> {
    let timestamp = now()?;
    sqlx::query(
        "UPDATE collection_items \
         SET deleted = 1, \
             updated_at = MAX(updated_at + 1, ?), \
             device_id = ? \
         WHERE collection_id = ? AND game_id = ? AND deleted = 0",
    )
    .bind(timestamp.as_millis())
    .bind(device.as_str())
    .bind(collection_id.to_string())
    .bind(game_id.to_string())
    .execute(pool)
    .await
    .map_err(DbError::from)?;
    Ok(())
}

/// Persist a new manual order for collections; ids not listed keep their slots
/// after the listed ones in their current order.
///
/// # Errors
/// Returns a database failure when the transaction fails.
pub async fn reorder(
    pool: &SqlitePool,
    device: &DeviceId,
    ordered_ids: &[EntityId],
) -> CommandResult<Vec<CollectionView>> {
    let current = list(pool).await?;
    let mut order: Vec<EntityId> = Vec::with_capacity(current.len());
    let mut seen: HashSet<EntityId> = HashSet::new();
    for id in ordered_ids {
        if current.iter().any(|view| view.collection.meta.id == *id) && seen.insert(*id) {
            order.push(*id);
        }
    }
    for view in &current {
        let id = view.collection.meta.id;
        if seen.insert(id) {
            order.push(id);
        }
    }
    let timestamp = now()?;
    let mut tx = pool.begin().await.map_err(DbError::from)?;
    for view in &current {
        let id = view.collection.meta.id;
        let Some(new_position) = order.iter().position(|entry| *entry == id) else {
            continue;
        };
        let new_position = i64::try_from(new_position).unwrap_or(i64::MAX);
        if view.collection.position == new_position {
            continue;
        }
        let mut updated = view.collection.clone();
        updated.position = new_position;
        updated.meta.updated_at = next_updated(timestamp, updated.meta.updated_at.as_millis());
        updated.meta.device_id_device = DeviceTag::new(device);
        upsert(&mut *tx, &updated).await?;
    }
    tx.commit().await.map_err(DbError::from)?;
    list(pool).await.map_err(Into::into)
}

/// Persist a new manual order for the live members of one collection.
///
/// `ordered_game_ids` are game ids in the desired order; ids not listed keep
/// their current order after the listed ones.
///
/// # Errors
/// `not_found` when the collection is missing/deleted, or a database failure.
pub async fn reorder_items(
    pool: &SqlitePool,
    device: &DeviceId,
    collection_id: EntityId,
    ordered_game_ids: &[EntityId],
) -> CommandResult<CollectionView> {
    if view_for(pool, collection_id).await?.is_none() {
        return Err(CommandError::new("not_found", "Collection not found"));
    }
    let items = live_items(pool, collection_id).await?;
    let mut order: Vec<EntityId> = Vec::with_capacity(items.len());
    let mut seen: HashSet<EntityId> = HashSet::new();
    for game_id in ordered_game_ids {
        if items.iter().any(|item| item.game_id == *game_id) && seen.insert(*game_id) {
            order.push(*game_id);
        }
    }
    for item in &items {
        if seen.insert(item.game_id) {
            order.push(item.game_id);
        }
    }
    let timestamp = now()?;
    let mut tx = pool.begin().await.map_err(DbError::from)?;
    for item in &items {
        let Some(new_position) = order.iter().position(|entry| *entry == item.game_id) else {
            continue;
        };
        let new_position = i64::try_from(new_position).unwrap_or(i64::MAX);
        if item.position == new_position {
            continue;
        }
        let mut updated = item.clone();
        updated.position = new_position;
        updated.meta.updated_at = next_updated(timestamp, updated.meta.updated_at.as_millis());
        updated.meta.device_id_device = DeviceTag::new(device);
        upsert_item(&mut *tx, &updated).await?;
    }
    tx.commit().await.map_err(DbError::from)?;
    view_for(pool, collection_id)
        .await?
        .ok_or_else(|| CommandError::new("not_found", "Collection not found"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Db, queries};
    use vn_core::model::{Game, GameStatus};

    async fn seed_game(db: &Db, dev: &DeviceId, title: &str) -> Game {
        let now = Timestamp::now().expect("now");
        let game = Game::new(dev, now, title, GameStatus::Playing).expect("game");
        queries::upsert_game(db.pool(), &game).await.expect("save");
        game
    }

    #[tokio::test]
    async fn create_update_list_delete_collection() {
        let db = Db::open_memory().await.expect("db");
        let dev = queries::ensure_device_id(db.pool()).await.expect("device");

        let first = create(db.pool(), &dev, "  Favorit  ".to_owned())
            .await
            .expect("create");
        assert_eq!(first.name, "Favorit");
        assert_eq!(first.position, 0);
        let second = create(db.pool(), &dev, "Key".to_owned())
            .await
            .expect("create second");
        assert_eq!(second.position, 1);

        let renamed = update(
            db.pool(),
            &dev,
            UpdateCollectionInput {
                id: first.meta.id,
                name: Some("Favorites".to_owned()),
                description: Some("  Keep close ".to_owned()),
                pinned: Some(true),
                expected_updated_at: Some(first.meta.updated_at.as_millis()),
            },
        )
        .await
        .expect("update");
        assert_eq!(renamed.name, "Favorites");
        assert_eq!(renamed.description, "Keep close");
        assert!(renamed.pinned);

        // Stale revision is refused.
        let stale = update(
            db.pool(),
            &dev,
            UpdateCollectionInput {
                id: first.meta.id,
                name: Some("Other".to_owned()),
                description: None,
                pinned: None,
                expected_updated_at: Some(first.meta.updated_at.as_millis()),
            },
        )
        .await;
        assert!(stale.is_err());

        let views = list(db.pool()).await.expect("list");
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].collection.name, "Favorites", "pinned first");
        assert_eq!(views[1].collection.name, "Key");

        delete(db.pool(), &dev, second.meta.id)
            .await
            .expect("delete");
        assert_eq!(list(db.pool()).await.expect("list after").len(), 1);
        assert_eq!(
            list_all_including_deleted(db.pool())
                .await
                .expect("all")
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn membership_is_idempotent_hides_deleted_games_and_keeps_rows() {
        let db = Db::open_memory().await.expect("db");
        let dev = queries::ensure_device_id(db.pool()).await.expect("device");
        let now = Timestamp::now().expect("now");
        let game_a = seed_game(&db, &dev, "Clannad").await;
        let game_b = seed_game(&db, &dev, "Air").await;
        let collection = create(db.pool(), &dev, "Key".to_owned())
            .await
            .expect("create");

        let item = add_game(db.pool(), &dev, collection.meta.id, game_a.meta.id)
            .await
            .expect("add a");
        let again = add_game(db.pool(), &dev, collection.meta.id, game_a.meta.id)
            .await
            .expect("add a again");
        assert_eq!(item.meta.id, again.meta.id, "idempotent pair");
        add_game(db.pool(), &dev, collection.meta.id, game_b.meta.id)
            .await
            .expect("add b");

        let views = list(db.pool()).await.expect("list");
        assert_eq!(views[0].item_count, 2);
        assert_eq!(
            views[0].game_ids,
            vec![game_a.meta.id.to_string(), game_b.meta.id.to_string()]
        );

        // Soft-deleting a game hides it from the collection view without
        // rewriting the membership row.
        queries::soft_delete_game(db.pool(), game_a.meta.id, now, &dev)
            .await
            .expect("delete game");
        let views = list(db.pool()).await.expect("list");
        assert_eq!(views[0].item_count, 1);
        assert_eq!(views[0].game_ids, vec![game_b.meta.id.to_string()]);

        // Removing a game is a tombstone; re-adding creates a fresh live row.
        remove_game(db.pool(), &dev, collection.meta.id, game_b.meta.id)
            .await
            .expect("remove b");
        remove_game(db.pool(), &dev, collection.meta.id, game_b.meta.id)
            .await
            .expect("remove idempotent");
        assert_eq!(list(db.pool()).await.expect("list")[0].item_count, 0);
        let readded = add_game(db.pool(), &dev, collection.meta.id, game_b.meta.id)
            .await
            .expect("re-add b");
        assert_ne!(readded.meta.id, item.meta.id);
        let all_items = list_items_including_deleted(db.pool())
            .await
            .expect("items");
        assert_eq!(all_items.len(), 3, "two original rows plus the re-add");
    }

    #[tokio::test]
    async fn deleting_a_collection_keeps_games_and_hides_membership() {
        let db = Db::open_memory().await.expect("db");
        let dev = queries::ensure_device_id(db.pool()).await.expect("device");
        let game = seed_game(&db, &dev, "Kanon").await;
        let collection = create(db.pool(), &dev, "Reread".to_owned())
            .await
            .expect("create");
        add_game(db.pool(), &dev, collection.meta.id, game.meta.id)
            .await
            .expect("add");

        delete(db.pool(), &dev, collection.meta.id)
            .await
            .expect("delete");
        assert!(list(db.pool()).await.expect("list").is_empty());
        let live_games = queries::list_games(db.pool()).await.expect("games");
        assert_eq!(live_games.len(), 1, "deleting a collection keeps the game");
        // The membership row itself stays for sync/restore symmetry.
        assert_eq!(
            list_items_including_deleted(db.pool())
                .await
                .expect("items")
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn manual_reorder_applies_to_collections_and_items() {
        let db = Db::open_memory().await.expect("db");
        let dev = queries::ensure_device_id(db.pool()).await.expect("device");
        let a = create(db.pool(), &dev, "A".to_owned()).await.expect("a");
        let b = create(db.pool(), &dev, "B".to_owned()).await.expect("b");
        let c = create(db.pool(), &dev, "C".to_owned()).await.expect("c");

        let views = reorder(db.pool(), &dev, &[c.meta.id, a.meta.id, b.meta.id])
            .await
            .expect("reorder");
        let names: Vec<&str> = views
            .iter()
            .map(|view| view.collection.name.as_str())
            .collect();
        assert_eq!(names, vec!["C", "A", "B"]);

        let game_a = seed_game(&db, &dev, "Game A").await;
        let game_b = seed_game(&db, &dev, "Game B").await;
        add_game(db.pool(), &dev, a.meta.id, game_a.meta.id)
            .await
            .expect("add a");
        add_game(db.pool(), &dev, a.meta.id, game_b.meta.id)
            .await
            .expect("add b");
        let reordered = reorder_items(
            db.pool(),
            &dev,
            a.meta.id,
            &[game_b.meta.id, game_a.meta.id],
        )
        .await
        .expect("reorder items");
        assert_eq!(
            reordered.game_ids,
            vec![game_b.meta.id.to_string(), game_a.meta.id.to_string()]
        );
    }
}
