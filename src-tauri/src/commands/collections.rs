//! Tauri commands for user-curated collections.

use tauri::State;
use vn_core::collections::{Collection, CollectionItem};
use vn_core::ids::EntityId;

use crate::commands::CommandResult;
use crate::db::collections::{self, CollectionView, UpdateCollectionInput};
use crate::state::AppState;

/// Live collections in display order, with live member counts and ordered ids.
///
/// # Errors
/// Returns [`crate::commands::CommandError`] on database failure.
#[tauri::command]
pub async fn collections_list(state: State<'_, AppState>) -> CommandResult<Vec<CollectionView>> {
    Ok(collections::list(state.db().pool()).await?)
}

/// Create a collection at the end of the manual order.
///
/// # Errors
/// Returns `invalid` for a blank or over-long name, or a database failure.
#[tauri::command]
pub async fn collection_create(
    state: State<'_, AppState>,
    name: String,
) -> CommandResult<Collection> {
    collections::create(state.db().pool(), state.device(), name).await
}

/// Rename, describe, or pin a live collection.
///
/// # Errors
/// Returns `not_found`, `conflict`, `invalid`, or a database failure.
#[tauri::command]
pub async fn collection_update(
    state: State<'_, AppState>,
    input: UpdateCollectionInput,
) -> CommandResult<Collection> {
    collections::update(state.db().pool(), state.device(), input).await
}

/// Soft-delete a collection; its games stay in the library.
///
/// # Errors
/// Returns `not_found` for an unknown/deleted collection, or a database failure.
#[tauri::command]
pub async fn collection_delete(state: State<'_, AppState>, id: EntityId) -> CommandResult<()> {
    collections::delete(state.db().pool(), state.device(), id).await
}

/// Add a live game to a live collection; idempotent when already present.
///
/// # Errors
/// Returns `not_found` when the collection or game is missing, or a database failure.
#[tauri::command]
pub async fn collection_add_game(
    state: State<'_, AppState>,
    collection_id: EntityId,
    game_id: EntityId,
) -> CommandResult<CollectionItem> {
    collections::add_game(state.db().pool(), state.device(), collection_id, game_id).await
}

/// Remove a game from a collection (tombstones the membership row).
///
/// # Errors
/// Returns a database failure when the write fails.
#[tauri::command]
pub async fn collection_remove_game(
    state: State<'_, AppState>,
    collection_id: EntityId,
    game_id: EntityId,
) -> CommandResult<()> {
    collections::remove_game(state.db().pool(), state.device(), collection_id, game_id).await
}

/// Persist a manual order for the live collections and return the new list.
///
/// # Errors
/// Returns a database failure when the write fails.
#[tauri::command]
pub async fn collection_reorder(
    state: State<'_, AppState>,
    ordered_ids: Vec<EntityId>,
) -> CommandResult<Vec<CollectionView>> {
    collections::reorder(state.db().pool(), state.device(), &ordered_ids).await
}

/// Persist a manual order for one collection's live members (game ids in order).
///
/// # Errors
/// Returns `not_found` when the collection is missing, or a database failure.
#[tauri::command]
pub async fn collection_reorder_items(
    state: State<'_, AppState>,
    collection_id: EntityId,
    ordered_game_ids: Vec<EntityId>,
) -> CommandResult<CollectionView> {
    collections::reorder_items(
        state.db().pool(),
        state.device(),
        collection_id,
        &ordered_game_ids,
    )
    .await
}
