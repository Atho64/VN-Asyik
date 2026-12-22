//! User-curated collections: named groups of games with explicit membership.
//!
//! Membership is a plain synced row per `(collection_id, game_id)` pair. Two
//! devices can add the same game to the same collection independently, producing
//! two UUID rows for one pair; [`dedupe_pairs`] resolves that after the ordinary
//! per-row merge without ever resurrecting a removed game.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::clock::Timestamp;
use crate::ids::EntityId;
use crate::model::SyncMeta;
use crate::sync::MetaFields;

/// Maximum collection name length in Unicode scalar values.
pub const MAX_COLLECTION_NAME_CHARS: usize = 200;

/// Maximum collection description length in Unicode scalar values.
pub const MAX_COLLECTION_DESCRIPTION_CHARS: usize = 2_000;

/// A named, optionally pinned group of games curated by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub meta: SyncMeta,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub position: i64,
    pub created_at: Timestamp,
}

impl Collection {
    /// Trim and validate the name and description before writing or importing.
    ///
    /// # Errors
    /// Returns an error string when the name is blank/too long or the
    /// description is too long.
    pub fn validate(&mut self) -> Result<(), String> {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            return Err("collection name cannot be empty".to_owned());
        }
        if trimmed.chars().count() > MAX_COLLECTION_NAME_CHARS {
            return Err("collection name is too long".to_owned());
        }
        self.name = trimmed.to_owned();

        let trimmed_desc = self.description.trim();
        if trimmed_desc.chars().count() > MAX_COLLECTION_DESCRIPTION_CHARS {
            return Err("collection description is too long".to_owned());
        }
        self.description = trimmed_desc.to_owned();
        Ok(())
    }
}

impl MetaFields for Collection {
    fn meta(&self) -> &SyncMeta {
        &self.meta
    }
}

/// Explicit membership of one game in one collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionItem {
    pub meta: SyncMeta,
    pub collection_id: EntityId,
    pub game_id: EntityId,
    #[serde(default)]
    pub position: i64,
    pub created_at: Timestamp,
}

impl MetaFields for CollectionItem {
    fn meta(&self) -> &SyncMeta {
        &self.meta
    }
}

/// Resolve duplicate membership rows for the same `(collection_id, game_id)` pair.
///
/// `rows` is the per-id merged set (`sync::merge_rows` output). For each pair:
///
/// - Tombstones only: unchanged.
/// - A tombstone strictly newer than every live row for the pair wins: every
///   live row is tombstoned with that tombstone's `updated_at`, so a removed
///   game does not come back from a stale peer.
/// - Otherwise the live row with the earliest `created_at` wins (ties: earlier
///   `updated_at`, then higher `device_id`, then lower row id). Every other live
///   row for the pair is tombstoned with the winner's `updated_at` so it cannot
///   resurrect on the next sync.
///
/// Output preserves the input order; only losers are rewritten.
#[must_use]
pub fn dedupe_pairs(rows: &[CollectionItem]) -> Vec<CollectionItem> {
    let mut groups: HashMap<(EntityId, EntityId), Vec<usize>> = HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        groups
            .entry((row.collection_id, row.game_id))
            .or_default()
            .push(index);
    }

    let mut out = rows.to_vec();
    for indices in groups.values() {
        let live: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&index| !rows[index].meta.deleted)
            .collect();
        if live.is_empty() {
            continue;
        }
        let newest_tombstone = indices
            .iter()
            .copied()
            .filter(|&index| rows[index].meta.deleted)
            .map(|index| rows[index].meta.updated_at.as_millis())
            .max();
        let newest_live = live
            .iter()
            .map(|&index| rows[index].meta.updated_at.as_millis())
            .max()
            .unwrap_or(i64::MIN);

        if let Some(tombstone_ms) = newest_tombstone
            && tombstone_ms > newest_live
        {
            for index in live {
                out[index].meta.deleted = true;
                out[index].meta.updated_at = Timestamp::from_millis(tombstone_ms);
            }
            continue;
        }

        let mut ranked = live.clone();
        ranked.sort_by(|&a, &b| {
            let left = &rows[a];
            let right = &rows[b];
            left.created_at
                .as_millis()
                .cmp(&right.created_at.as_millis())
                .then(
                    left.meta
                        .updated_at
                        .as_millis()
                        .cmp(&right.meta.updated_at.as_millis()),
                )
                // Higher device id breaks the tie, matching the LWW tiebreak.
                .then(
                    right
                        .meta
                        .device_id_device
                        .device()
                        .as_str()
                        .cmp(left.meta.device_id_device.device().as_str()),
                )
                .then(left.meta.id.to_string().cmp(&right.meta.id.to_string()))
        });
        let winner_index = ranked[0];
        let winner_updated = rows[winner_index].meta.updated_at;
        for &loser_index in &ranked[1..] {
            out[loser_index].meta.deleted = true;
            out[loser_index].meta.updated_at = winner_updated;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::DeviceId;
    use crate::model::DeviceTag;

    const DEV_A: &str = "01a00000-0000-7000-8000-00000000000a";
    const DEV_B: &str = "01a00000-0000-7000-8000-00000000000b";
    const COLLECTION: &str = "01a151d6-eca1-76f0-961d-a7a586661e01";
    const GAME: &str = "01a151d6-eca1-76f0-961d-a7a586661e02";

    fn device(raw: &str) -> DeviceId {
        DeviceId::parse(raw).expect("device")
    }

    fn sample_collection() -> Collection {
        let dev = device(DEV_A);
        let ts = Timestamp::from_millis(1_700_000_000_000);
        Collection {
            meta: SyncMeta::new(&dev, ts),
            name: "  Favorit  ".to_owned(),
            description: "  Keep close  ".to_owned(),
            pinned: false,
            position: 0,
            created_at: ts,
        }
    }

    fn item(
        id: &str,
        dev: &str,
        created_at: i64,
        updated_at: i64,
        deleted: bool,
    ) -> CollectionItem {
        let device = device(dev);
        CollectionItem {
            meta: SyncMeta {
                id: EntityId::parse(id).expect("id"),
                updated_at: Timestamp::from_millis(updated_at),
                device_id_device: DeviceTag::new(&device),
                deleted,
            },
            collection_id: EntityId::parse(COLLECTION).expect("collection"),
            game_id: EntityId::parse(GAME).expect("game"),
            position: 0,
            created_at: Timestamp::from_millis(created_at),
        }
    }

    #[test]
    fn collection_validation_trims_and_rejects_bad_values() {
        let mut collection = sample_collection();
        collection.validate().expect("valid");
        assert_eq!(collection.name, "Favorit");
        assert_eq!(collection.description, "Keep close");

        let mut blank = sample_collection();
        blank.name = "   ".to_owned();
        assert!(blank.validate().is_err());

        let mut long_name = sample_collection();
        long_name.name = "x".repeat(MAX_COLLECTION_NAME_CHARS + 1);
        assert!(long_name.validate().is_err());

        let mut long_desc = sample_collection();
        long_desc.description = "x".repeat(MAX_COLLECTION_DESCRIPTION_CHARS + 1);
        assert!(long_desc.validate().is_err());
    }

    #[test]
    fn duplicate_live_rows_keep_the_earliest_created_and_tombstone_the_loser() {
        let first = "01a151d6-eca1-76f0-961d-a7a586661e11";
        let second = "01a151d6-eca1-76f0-961d-a7a586661e12";
        let rows = vec![
            item(second, DEV_B, 2_000, 5_000, false),
            item(first, DEV_A, 1_000, 3_000, false),
        ];
        let out = dedupe_pairs(&rows);
        assert!(!out[1].meta.deleted, "earliest created_at stays live");
        assert!(out[0].meta.deleted, "the later duplicate is tombstoned");
        assert_eq!(
            out[0].meta.updated_at.as_millis(),
            out[1].meta.updated_at.as_millis(),
            "loser takes the winner's updated_at so it cannot resurrect"
        );
        // Idempotent: running again changes nothing.
        assert_eq!(dedupe_pairs(&out), out);
    }

    #[test]
    fn same_created_at_tie_breaks_deterministically_by_device() {
        let first = "01a151d6-eca1-76f0-961d-a7a586661e21";
        let second = "01a151d6-eca1-76f0-961d-a7a586661e22";
        let rows = vec![
            item(first, DEV_A, 1_000, 1_000, false),
            item(second, DEV_B, 1_000, 1_000, false),
        ];
        let out = dedupe_pairs(&rows);
        // Higher device id wins the tie; exactly one row stays live either way.
        assert!(out[0].meta.deleted);
        assert!(!out[1].meta.deleted);
        assert_eq!(out[1].meta.device_id_device.device().as_str(), DEV_B);
    }

    #[test]
    fn a_newer_tombstone_beats_an_older_live_row() {
        let old_live = "01a151d6-eca1-76f0-961d-a7a586661e31";
        let removed = "01a151d6-eca1-76f0-961d-a7a586661e32";
        let rows = vec![
            item(old_live, DEV_A, 1_000, 2_000, false),
            item(removed, DEV_B, 1_500, 4_000, true),
        ];
        let out = dedupe_pairs(&rows);
        assert!(out[0].meta.deleted, "stale live row is tombstoned");
        assert_eq!(out[0].meta.updated_at.as_millis(), 4_000);
        assert!(out[1].meta.deleted);
    }

    #[test]
    fn a_newer_live_row_survives_an_older_tombstone() {
        let readded = "01a151d6-eca1-76f0-961d-a7a586661e41";
        let removed = "01a151d6-eca1-76f0-961d-a7a586661e42";
        let rows = vec![
            item(removed, DEV_A, 1_000, 2_000, true),
            item(readded, DEV_B, 3_000, 5_000, false),
        ];
        let out = dedupe_pairs(&rows);
        assert!(out[0].meta.deleted);
        assert!(!out[1].meta.deleted, "re-add after remove stays live");
    }

    #[test]
    fn distinct_pairs_and_lone_rows_are_untouched() {
        let other_game = "01a151d6-eca1-76f0-961d-a7a586661e99";
        let live = item(
            "01a151d6-eca1-76f0-961d-a7a586661e51",
            DEV_A,
            1_000,
            1_000,
            false,
        );
        let mut other = live.clone();
        other.meta.id = EntityId::parse("01a151d6-eca1-76f0-961d-a7a586661e52").expect("id");
        other.game_id = EntityId::parse(other_game).expect("game");
        let rows = vec![live, other];
        assert_eq!(dedupe_pairs(&rows), rows);
    }
}
