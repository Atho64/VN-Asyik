//! Per-game character name glossary for Terjemah Layar.
//!
//! Keeps kanji character names and optional hiragana readings consistent in
//! both AI translation prompts and local offline dictionary segmentation.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::AnalysisWord;

/// Maximum glossary entries persisted for one game.
pub const MAX_GLOSSARY_ENTRIES: usize = 200;
/// Maximum character count for a Japanese source name.
pub const MAX_GLOSSARY_SOURCE_CHARS: usize = 64;
/// Maximum character count for a target romanized or localized name.
pub const MAX_GLOSSARY_TARGET_CHARS: usize = 80;
/// Maximum character count for an optional hiragana reading.
pub const MAX_GLOSSARY_READING_CHARS: usize = 96;
/// Maximum matched glossary entries attached to one provider prompt.
pub const MAX_PROMPT_GLOSSARY_ENTRIES: usize = 24;

/// One character name mapping for a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlossaryEntry {
    /// Japanese or kanji text as it appears in the game (e.g. `神戸小鳥`).
    pub source: String,
    /// Accurate romanized or localized name (e.g. `Kanbe Kotori`).
    pub target: String,
    /// Optional hiragana reading for accurate furigana (e.g. `かんべことり`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reading: String,
}

/// Minimal VNDB character shape needed to derive glossary entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VndbCharacterName {
    pub original: String,
    pub name: String,
    pub spoiler: Option<i64>,
}

/// Why a glossary payload was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GlossaryError {
    #[error("too many glossary entries for one game")]
    TooManyEntries,
    #[error("each glossary entry needs a Japanese source and a target name")]
    EmptyField,
    #[error("a glossary entry is too long or contains control characters")]
    InvalidText,
}

/// Strip all whitespace (ASCII and full-width) so `神戸 小鳥`, `神戸　小鳥`,
/// and `神戸小鳥` deduplicate and match identically against OCR text.
#[must_use]
pub fn normalize_glossary_key(value: &str) -> String {
    value.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn clean_field(value: &str, max_chars: usize) -> Result<String, GlossaryError> {
    if value.chars().any(char::is_control) {
        return Err(GlossaryError::InvalidText);
    }
    let trimmed = value.trim();
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > max_chars {
        return Err(GlossaryError::InvalidText);
    }
    Ok(collapsed)
}

/// Validate, trim, and deduplicate a per-game glossary list.
///
/// Duplicate normalized sources update the existing entry in place so re-adding
/// a name refines it without losing its position.
///
/// # Errors
/// Returns [`GlossaryError`] when bounds are exceeded or required fields are
/// empty or contain control characters.
pub fn validate_glossary(entries: Vec<GlossaryEntry>) -> Result<Vec<GlossaryEntry>, GlossaryError> {
    if entries.len() > MAX_GLOSSARY_ENTRIES {
        return Err(GlossaryError::TooManyEntries);
    }
    let mut validated: Vec<GlossaryEntry> = Vec::with_capacity(entries.len());
    let mut index_by_key: HashMap<String, usize> = HashMap::with_capacity(entries.len());

    for entry in entries {
        let source = clean_field(&entry.source, MAX_GLOSSARY_SOURCE_CHARS)?;
        let target = clean_field(&entry.target, MAX_GLOSSARY_TARGET_CHARS)?;
        let reading = clean_field(&entry.reading, MAX_GLOSSARY_READING_CHARS)?;
        let key = normalize_glossary_key(&source);
        if key.is_empty() || target.is_empty() {
            return Err(GlossaryError::EmptyField);
        }
        let cleaned = GlossaryEntry {
            source,
            target,
            reading,
        };
        if let Some(&existing_index) = index_by_key.get(&key) {
            validated[existing_index] = cleaned;
        } else {
            index_by_key.insert(key, validated.len());
            validated.push(cleaned);
        }
    }
    Ok(validated)
}

/// Pick glossary entries that appear in the current OCR text or recent context
/// lines, longest source first, capped for prompt efficiency.
#[must_use]
pub fn matching_glossary_entries<'a>(
    source_text: &str,
    context_sources: &[&str],
    entries: &'a [GlossaryEntry],
) -> Vec<&'a GlossaryEntry> {
    if entries.is_empty() {
        return Vec::new();
    }
    let compact_current = normalize_glossary_key(source_text);
    let compact_context: Vec<String> = context_sources
        .iter()
        .map(|line| normalize_glossary_key(line))
        .filter(|line| !line.is_empty())
        .collect();
    if compact_current.is_empty() && compact_context.is_empty() {
        return Vec::new();
    }

    let mut matched: Vec<(bool, usize, &'a GlossaryEntry)> = entries
        .iter()
        .filter_map(|entry| {
            let key = normalize_glossary_key(&entry.source);
            if key.is_empty() {
                return None;
            }
            let in_current = compact_current.contains(&key);
            let in_context = !in_current && compact_context.iter().any(|ctx| ctx.contains(&key));
            (in_current || in_context).then_some((in_current, key.chars().count(), entry))
        })
        .collect();

    // Current-line matches take priority, then longest kanji names first.
    matched.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.source.cmp(&b.2.source))
    });
    matched
        .into_iter()
        .take(MAX_PROMPT_GLOSSARY_ENTRIES)
        .map(|(_, _, entry)| entry)
        .collect()
}

/// Enforce user-supplied glossary readings and target names on segmented words
/// before dictionary enrichment runs.
pub fn apply_glossary_to_words(words: &mut [AnalysisWord], entries: &[GlossaryEntry]) {
    if words.is_empty() || entries.is_empty() {
        return;
    }
    let lookup: HashMap<String, &GlossaryEntry> = entries
        .iter()
        .filter_map(|entry| {
            let key = normalize_glossary_key(&entry.source);
            (!key.is_empty()).then_some((key, entry))
        })
        .collect();
    if lookup.is_empty() {
        return;
    }
    for word in words {
        let key = normalize_glossary_key(&word.surface);
        if let Some(entry) = lookup.get(&key) {
            if !entry.reading.is_empty() {
                word.reading.clone_from(&entry.reading);
            }
            if word.meaning.trim().is_empty() {
                word.meaning.clone_from(&entry.target);
            }
            if word.dictionary.trim().is_empty() {
                word.dictionary.clone_from(&entry.target);
            }
        }
    }
}

/// Derive glossary entries from VNDB cast metadata.
///
/// By default spoiler characters (`spoiler > 0`) are skipped so importing a
/// cast never reveals hidden identities. Full names use compact Japanese form
/// without spaces (`神戸小鳥`); unambiguous multi-character surnames and given
/// names from two-part Japanese/romanized names are also added.
#[must_use]
pub fn glossary_from_vndb_cast(
    characters: &[VndbCharacterName],
    include_spoilers: bool,
) -> Vec<GlossaryEntry> {
    let mut full_names: Vec<(String, String)> = Vec::new();
    let mut derived = BTreeMap::<String, Option<String>>::new();

    let mut insert_derived = |source: String, target: String| {
        derived
            .entry(source)
            .and_modify(|current| {
                if current.as_ref() != Some(&target) {
                    *current = None;
                }
            })
            .or_insert(Some(target));
    };

    for character in characters {
        if !include_spoilers && character.spoiler.unwrap_or(0) > 0 {
            continue;
        }
        let original_parts: Vec<&str> = character.original.split_whitespace().collect();
        let name_parts: Vec<&str> = character.name.split_whitespace().collect();
        if original_parts.is_empty() || name_parts.is_empty() {
            continue;
        }
        let full_source = original_parts.join("");
        let full_target = name_parts.join(" ");
        if full_source.chars().any(char::is_control)
            || full_target.chars().any(char::is_control)
            || full_source.chars().count() > MAX_GLOSSARY_SOURCE_CHARS
            || full_target.chars().count() > MAX_GLOSSARY_TARGET_CHARS
        {
            continue;
        }
        // Skip purely Latin names that already match their romanized form.
        if full_source.is_ascii()
            && full_source.eq_ignore_ascii_case(&normalize_glossary_key(&full_target))
        {
            continue;
        }
        full_names.push((full_source, full_target));

        if original_parts.len() == 2 && name_parts.len() == 2 {
            for idx in [0usize, 1usize] {
                let part_source = original_parts[idx];
                let part_target = name_parts[idx];
                if part_source.chars().count() >= 2
                    && !part_source.is_ascii()
                    && part_source.chars().count() <= MAX_GLOSSARY_SOURCE_CHARS
                    && part_target.chars().count() <= MAX_GLOSSARY_TARGET_CHARS
                {
                    insert_derived(part_source.to_owned(), part_target.to_owned());
                }
            }
        }
    }

    let mut entries: Vec<GlossaryEntry> = Vec::new();
    let mut seen = HashSet::<String>::new();

    for (source, target) in full_names {
        let key = normalize_glossary_key(&source);
        if seen.insert(key) {
            entries.push(GlossaryEntry {
                source,
                target,
                reading: String::new(),
            });
        }
    }

    for (source, maybe_target) in derived {
        if let Some(target) = maybe_target {
            let key = normalize_glossary_key(&source);
            if seen.insert(key) {
                entries.push(GlossaryEntry {
                    source,
                    target,
                    reading: String::new(),
                });
            }
        }
    }

    entries.truncate(MAX_GLOSSARY_ENTRIES);
    entries
}

/// Merge newly imported entries into an existing per-game glossary without
/// overwriting user-edited targets or readings.
///
/// Returns `(merged_entries, added_count, skipped_count)`.
#[must_use]
pub fn merge_glossary_entries(
    existing: &[GlossaryEntry],
    imported: &[GlossaryEntry],
) -> (Vec<GlossaryEntry>, usize, usize) {
    let mut merged = existing.to_vec();
    let mut seen: HashSet<String> = existing
        .iter()
        .map(|entry| normalize_glossary_key(&entry.source))
        .collect();
    let mut added = 0usize;
    let mut skipped = 0usize;

    for entry in imported {
        let key = normalize_glossary_key(&entry.source);
        if key.is_empty() || !seen.insert(key) || merged.len() >= MAX_GLOSSARY_ENTRIES {
            skipped += 1;
            continue;
        }
        merged.push(entry.clone());
        added += 1;
    }

    (merged, added, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_trims_and_deduplicates_space_variants() {
        let entries = validate_glossary(vec![
            GlossaryEntry {
                source: " 神戸 小鳥 ".into(),
                target: "Kanbe Kotori".into(),
                reading: String::new(),
            },
            GlossaryEntry {
                source: "神戸　小鳥".into(),
                target: "Kanbe Kotori".into(),
                reading: "かんべことり".into(),
            },
            GlossaryEntry {
                source: "小鳥".into(),
                target: "Kotori".into(),
                reading: "ことり".into(),
            },
        ])
        .expect("valid glossary");

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].source, "神戸 小鳥");
        assert_eq!(entries[0].reading, "かんべことり");
        assert_eq!(entries[1].source, "小鳥");
    }

    #[test]
    fn rejects_empty_or_control_char_entries() {
        assert_eq!(
            validate_glossary(vec![GlossaryEntry {
                source: "   ".into(),
                target: "Kotori".into(),
                reading: String::new(),
            }]),
            Err(GlossaryError::EmptyField)
        );
        assert_eq!(
            validate_glossary(vec![GlossaryEntry {
                source: "小鳥\n".into(),
                target: "Kotori".into(),
                reading: String::new(),
            }]),
            Err(GlossaryError::InvalidText)
        );
    }

    #[test]
    fn matches_across_spaces_and_context_prioritizing_current_line() {
        let glossary = vec![
            GlossaryEntry {
                source: "神戸 小鳥".into(),
                target: "Kanbe Kotori".into(),
                reading: "かんべことり".into(),
            },
            GlossaryEntry {
                source: "天王寺瑚太朗".into(),
                target: "Tennouji Kotarou".into(),
                reading: String::new(),
            },
            GlossaryEntry {
                source: "小鳥".into(),
                target: "Kotori".into(),
                reading: "ことり".into(),
            },
        ];

        let matched =
            matching_glossary_entries("神戸小鳥が笑った。", &["天王寺瑚太朗は頷いた。"], &glossary);
        let sources: Vec<&str> = matched.iter().map(|e| e.source.as_str()).collect();
        assert_eq!(sources, vec!["神戸 小鳥", "小鳥", "天王寺瑚太朗"]);
    }

    #[test]
    fn derives_vndb_cast_names_skipping_spoilers_and_ambiguous_parts() {
        let cast = vec![
            VndbCharacterName {
                original: "神戸 小鳥".into(),
                name: "Kanbe Kotori".into(),
                spoiler: Some(0),
            },
            VndbCharacterName {
                original: "山田 小鳥".into(),
                name: "Yamada Kori".into(),
                spoiler: None,
            },
            VndbCharacterName {
                original: "秘密 キャラ".into(),
                name: "Secret Chara".into(),
                spoiler: Some(2),
            },
            VndbCharacterName {
                original: "Alice".into(),
                name: "Alice".into(),
                spoiler: Some(0),
            },
        ];

        let entries = glossary_from_vndb_cast(&cast, false);
        let pairs: Vec<(&str, &str)> = entries
            .iter()
            .map(|e| (e.source.as_str(), e.target.as_str()))
            .collect();

        assert!(pairs.contains(&("神戸小鳥", "Kanbe Kotori")));
        assert!(pairs.contains(&("山田小鳥", "Yamada Kori")));
        assert!(pairs.contains(&("神戸", "Kanbe")));
        assert!(pairs.contains(&("山田", "Yamada")));
        // Conflicting given name 小鳥 (Kotori vs Kori) is omitted.
        assert!(!pairs.iter().any(|(src, _)| *src == "小鳥"));
        // Spoiler character and ASCII-identical name are omitted.
        assert!(!pairs.iter().any(|(src, _)| *src == "秘密キャラ"));
        assert!(!pairs.iter().any(|(src, _)| *src == "Alice"));
    }

    #[test]
    fn merge_keeps_existing_edits_and_counts_additions() {
        let existing = vec![GlossaryEntry {
            source: "神戸小鳥".into(),
            target: "Kotori Kanbe".into(),
            reading: "かんべことり".into(),
        }];
        let imported = vec![
            GlossaryEntry {
                source: "神戸 小鳥".into(),
                target: "Kanbe Kotori".into(),
                reading: String::new(),
            },
            GlossaryEntry {
                source: "小鳥".into(),
                target: "Kotori".into(),
                reading: String::new(),
            },
        ];

        let (merged, added, skipped) = merge_glossary_entries(&existing, &imported);
        assert_eq!(added, 1);
        assert_eq!(skipped, 1);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].target, "Kotori Kanbe");
        assert_eq!(merged[0].reading, "かんべことり");
        assert_eq!(merged[1].source, "小鳥");
    }

    #[test]
    fn applies_glossary_reading_and_dictionary_fallback_to_words() {
        let glossary = vec![GlossaryEntry {
            source: "小鳥".into(),
            target: "Kotori".into(),
            reading: "ことり".into(),
        }];
        let mut words = vec![AnalysisWord {
            surface: "小鳥".into(),
            reading: "しょうちょう".into(),
            meaning: String::new(),
            pitch: None,
            explanation: String::new(),
            dictionary: String::new(),
        }];

        apply_glossary_to_words(&mut words, &glossary);
        assert_eq!(words[0].reading, "ことり");
        assert_eq!(words[0].meaning, "Kotori");
        assert_eq!(words[0].dictionary, "Kotori");
    }
}
