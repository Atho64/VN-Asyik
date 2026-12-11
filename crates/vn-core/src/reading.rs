//! User-written reading checkpoints, separate from append-only playtime records.

use serde::{Deserialize, Serialize};

use crate::clock::Timestamp;
use crate::ids::EntityId;
use crate::model::SyncMeta;

pub const MAX_NOTE_CHARS: usize = 4_000;
pub const MAX_SLOT_CHARS: usize = 80;
pub const MAX_POSITION_CHARS: usize = 200;
/// Longest accepted pinned media id. Local screenshot/video UUIDs are 36 chars;
/// the cap bounds what arrives from sync or a hand-edited row.
pub const MAX_PHOTO_ID_CHARS: usize = 40;
pub const MAX_GLOBAL_NOTE_TITLE_CHARS: usize = 200;
pub const MAX_GLOBAL_NOTE_BODY_CHARS: usize = 12_000;

/// A journal entry keeps the names the reader saw when it was written. Renaming
/// or merging a route later must not rewrite their old reading checkpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingEntry {
    pub meta: SyncMeta,
    pub game_id: EntityId,
    pub session_id: Option<EntityId>,
    pub created_at: Timestamp,
    pub played_at: Option<Timestamp>,
    pub note: String,
    pub save_slot: String,
    pub route_name: String,
    pub chapter_name: String,
    /// Local screenshot or video id (`game_screenshots.id`) pinned to this checkpoint, or empty.
    /// Only the id syncs (media files stay local or travel in library backups); defaulted for legacy rows.
    #[serde(default)]
    pub photo_image_id: String,
    /// Session that was still running when this note was written. The note is saved
    /// unlinked (`session_id` is None) and linked when that session is promoted into
    /// `play_sessions`. Defaulted for legacy rows.
    #[serde(default)]
    pub live_session_id: Option<EntityId>,
}

impl ReadingEntry {
    /// Validate both local input and incoming sync/backup rows.
    pub fn validate(&self) -> Result<(), String> {
        validate_text(
            &self.note,
            &self.save_slot,
            &self.route_name,
            &self.chapter_name,
            &self.photo_image_id,
        )
    }
}

/// Require at least one non-empty field; a pinned photo counts as content without prose (`AGENTS.md` §5).
pub fn validate_text(
    note: &str,
    slot: &str,
    route: &str,
    chapter: &str,
    photo: &str,
) -> Result<(), String> {
    if [note, slot, route, chapter, photo]
        .iter()
        .all(|text| text.trim().is_empty())
    {
        return Err("empty_entry".to_owned());
    }
    for (name, text, max) in [
        ("note", note, MAX_NOTE_CHARS),
        ("save_slot", slot, MAX_SLOT_CHARS),
        ("route_name", route, MAX_POSITION_CHARS),
        ("chapter_name", chapter, MAX_POSITION_CHARS),
    ] {
        if text.chars().count() > max {
            return Err(format!("{name}_too_long"));
        }
    }
    validate_photo_id(photo)
}

/// Reject whitespace and control characters so embedded ids cannot break Markdown exports.
fn validate_photo_id(photo: &str) -> Result<(), String> {
    if photo.is_empty() {
        return Ok(());
    }
    if photo.chars().count() > MAX_PHOTO_ID_CHARS {
        return Err("photo_too_long".to_owned());
    }
    if photo.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("photo_invalid".to_owned());
    }
    Ok(())
}

impl crate::sync::MetaFields for ReadingEntry {
    fn meta(&self) -> &SyncMeta {
        &self.meta
    }
}

/// A freeform library or cross-game note on the Timeline Notes tab.
///
/// `game_id` is optional: a note can belong to the library as a whole or be
/// linked to one visual novel. Edits, pins, and tombstones sync via last-write-wins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalNote {
    pub meta: SyncMeta,
    #[serde(default)]
    pub game_id: Option<EntityId>,
    pub created_at: Timestamp,
    #[serde(default)]
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub pinned: bool,
}

impl GlobalNote {
    /// Validate both local input and incoming sync/backup rows.
    pub fn validate(&self) -> Result<(), String> {
        validate_global_note(&self.title, &self.body)
    }
}

/// Require at least a title or body, bounded to reasonable lengths.
pub fn validate_global_note(title: &str, body: &str) -> Result<(), String> {
    if title.trim().is_empty() && body.trim().is_empty() {
        return Err("empty_note".to_owned());
    }
    if title.chars().count() > MAX_GLOBAL_NOTE_TITLE_CHARS {
        return Err("title_too_long".to_owned());
    }
    if body.chars().count() > MAX_GLOBAL_NOTE_BODY_CHARS {
        return Err("body_too_long".to_owned());
    }
    Ok(())
}

impl crate::sync::MetaFields for GlobalNote {
    fn meta(&self) -> &SyncMeta {
        &self.meta
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceId, model::DeviceTag, sync};

    #[test]
    fn accepts_a_manual_slot_without_requiring_a_note_or_detected_chapter() {
        assert!(validate_text("", "12", "", "", "").is_ok());
        assert!(validate_text(" \n", "", "　", "", "").is_err());
        assert!(validate_text(&"あ".repeat(MAX_NOTE_CHARS), "", "", "", "").is_ok());
        assert!(validate_text(&"あ".repeat(MAX_NOTE_CHARS + 1), "", "", "", "").is_err());
        assert!(validate_text("ok", &"x".repeat(MAX_SLOT_CHARS + 1), "", "", "").is_err());
    }

    #[test]
    fn a_pinned_photo_is_content_on_its_own() {
        // A photo diary entry is a moment even with no caption; without this the
        // save form would reject "I pinned a screenshot" as an empty checkpoint.
        assert!(validate_text("", "", "", "", "sf83040").is_ok());
        assert!(validate_text("", "", "", "", "").is_err());
        assert!(validate_text("", "", "", "", "sf 83040").is_err());
        assert!(validate_text("", "", "", "", "sf\n83040").is_err());
        assert!(validate_text("", "", "", "", &"9".repeat(MAX_PHOTO_ID_CHARS)).is_ok());
        assert!(validate_text("", "", "", "", &"9".repeat(MAX_PHOTO_ID_CHARS + 1)).is_err());
    }

    #[test]
    fn journal_edits_and_deletes_converge_without_overwriting_other_entries() {
        let device = DeviceId::parse("a").unwrap();
        let entry = ReadingEntry {
            meta: SyncMeta::new(&device, Timestamp::from_millis(10)),
            game_id: EntityId::new(),
            session_id: None,
            created_at: Timestamp::from_millis(10),
            played_at: None,
            note: "At the station".to_owned(),
            save_slot: "12".to_owned(),
            route_name: String::new(),
            chapter_name: String::new(),
            photo_image_id: String::new(),
            live_session_id: None,
        };
        let mut peer = entry.clone();
        peer.meta.device_id_device = DeviceTag::new(&DeviceId::parse("b").unwrap());
        peer.note = "Before the choice".to_owned();
        let (forward, _) = sync::merge_rows(
            "reading_entries",
            std::slice::from_ref(&entry),
            std::slice::from_ref(&peer),
        );
        let (backward, _) = sync::merge_rows("reading_entries", &[peer.clone()], &[entry]);
        assert_eq!(forward, backward);
        assert_eq!(forward[0].note, "Before the choice");
        let mut deleted = peer.clone();
        deleted.meta.deleted = true;
        let (merged, _) = sync::merge_rows("reading_entries", &[deleted], &[peer]);
        assert!(merged[0].meta.deleted);
    }
}
