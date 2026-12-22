//! Pure data shapes and rules for Terjemah Layar: crop math, OCR box
//! normalization, AI response parsing, and word-to-OCR alignment.

mod auto;
mod deinflect;
mod glossary;
mod kana;
pub use auto::{
    AutoGuard, AutoPolicy, DEFAULT_VISUAL_DIFF_THRESHOLD, FrameCheck, OcrDecision, luma_diff,
    sample_crop_luma,
};
pub use deinflect::{deinflect_candidates, segment_offline_line};
pub use glossary::{
    GlossaryEntry, GlossaryError, MAX_GLOSSARY_ENTRIES, MAX_GLOSSARY_READING_CHARS,
    MAX_GLOSSARY_SOURCE_CHARS, MAX_GLOSSARY_TARGET_CHARS, MAX_PROMPT_GLOSSARY_ENTRIES,
    VndbCharacterName, apply_glossary_to_words, glossary_from_vndb_cast, matching_glossary_entries,
    merge_glossary_entries, normalize_glossary_key, validate_glossary,
};
pub use kana::{PitchContour, hiragana, morae, pitch_contour, romaji};
use serde::{Deserialize, Serialize};

/// Display script for furigana labels above words.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FuriganaMode {
    #[default]
    Kana,
    Romaji,
}

/// Preferred screen placement for the translated dialogue caption.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TranslationPosition {
    #[default]
    Auto,
    Bottom,
    Top,
    NearDialog,
}

/// Default crop: the dialogue box across the lower part of a visual novel window.
pub const DEFAULT_CROP: CropRect = CropRect {
    left: 0.05,
    top: 0.58,
    right: 0.95,
    bottom: 0.94,
};

/// Minimum crop width and height as a fraction of the frame.
pub const MIN_CROP_WIDTH: f32 = 0.05;
pub const MIN_CROP_HEIGHT: f32 = 0.03;

/// Built-in translation target codes; any other accepted value is a custom
/// language label the user typed.
pub const TARGET_LANGUAGES: [&str; 2] = ["en", "id"];
/// Maximum length of a custom target language label.
pub const MAX_TARGET_LANGUAGE_CHARS: usize = 48;

/// Why a crop rectangle was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CropError {
    #[error("crop edges must be finite numbers between 0 and 1")]
    OutOfRange,
    #[error("crop rectangle is too small")]
    TooSmall,
}

/// A crop rectangle in normalized frame coordinates. Edges are fractions of
/// the full frame width and height, not pixel offsets.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Default for CropRect {
    fn default() -> Self {
        DEFAULT_CROP
    }
}

impl CropRect {
    /// Validate the edges and round them to millesimal precision for stable
    /// storage and comparison.
    ///
    /// # Errors
    /// Returns [`CropError`] when an edge is non-finite, outside `0..=1`, or
    /// the rectangle would drop below the minimum useful size.
    pub fn validated(self) -> Result<Self, CropError> {
        let round = |value: f32| (value * 1000.0).round() / 1000.0;
        let next = Self {
            left: round(self.left),
            top: round(self.top),
            right: round(self.right),
            bottom: round(self.bottom),
        };
        if !next.left.is_finite()
            || !next.top.is_finite()
            || !next.right.is_finite()
            || !next.bottom.is_finite()
            || next.left < 0.0
            || next.top < 0.0
            || next.right > 1.0
            || next.bottom > 1.0
        {
            return Err(CropError::OutOfRange);
        }
        if next.right - next.left < MIN_CROP_WIDTH || next.bottom - next.top < MIN_CROP_HEIGHT {
            return Err(CropError::TooSmall);
        }
        Ok(next)
    }

    /// Resolve the crop to whole pixels inside a frame.
    ///
    /// # Errors
    /// Returns [`CropError`] when the rectangle is invalid or the frame has no
    /// pixels.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn pixel_rect(self, frame_width: u32, frame_height: u32) -> Result<PixelRect, CropError> {
        let crop = self.validated()?;
        if frame_width == 0 || frame_height == 0 {
            return Err(CropError::TooSmall);
        }
        let width = frame_width as f32;
        let height = frame_height as f32;
        let x = (crop.left * width).floor().max(0.0) as u32;
        let y = (crop.top * height).floor().max(0.0) as u32;
        let right = (crop.right * width)
            .ceil()
            .clamp((x.saturating_add(1)) as f32, width) as u32;
        let bottom = (crop.bottom * height)
            .ceil()
            .clamp((y.saturating_add(1)) as f32, height) as u32;
        Ok(PixelRect {
            x: x.min(frame_width.saturating_sub(1)),
            y: y.min(frame_height.saturating_sub(1)),
            width: right.saturating_sub(x).max(1),
            height: bottom.saturating_sub(y).max(1),
        })
    }

    /// The same rectangle as a normalized box.
    #[must_use]
    pub fn norm_rect(self) -> NormRect {
        NormRect {
            x: self.left,
            y: self.top,
            width: (self.right - self.left).max(0.0),
            height: (self.bottom - self.top).max(0.0),
        }
    }
}

/// A whole-pixel rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// A rectangle whose coordinates are fractions of the full frame, in `0..=1`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl NormRect {
    /// Convert pixel edges into a normalized box clamped to the frame.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn from_pixels(x1: f32, y1: f32, x2: f32, y2: f32, width: u32, height: u32) -> Self {
        if width == 0 || height == 0 {
            return Self::empty();
        }
        let frame_w = width as f32;
        let frame_h = height as f32;
        let left = x1.min(x2).clamp(0.0, frame_w) / frame_w;
        let top = y1.min(y2).clamp(0.0, frame_h) / frame_h;
        let right = x1.max(x2).clamp(0.0, frame_w) / frame_w;
        let bottom = y1.max(y2).clamp(0.0, frame_h) / frame_h;
        Self {
            x: left,
            y: top,
            width: (right - left).max(0.0),
            height: (bottom - top).max(0.0),
        }
    }

    #[must_use]
    pub const fn empty() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        }
    }

    /// Position this normalized box on an overlay of the given size.
    #[must_use]
    pub fn to_overlay_pixels(self, overlay_width: f32, overlay_height: f32) -> OverlayRect {
        OverlayRect {
            x: self.x * overlay_width,
            y: self.y * overlay_height,
            width: self.width * overlay_width,
            height: self.height * overlay_height,
        }
    }

    /// Union of two boxes; a box with no area does not expand the union.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        if self.width <= 0.0 || self.height <= 0.0 {
            return other;
        }
        if other.width <= 0.0 || other.height <= 0.0 {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }
    }
}

/// Overlay-space coordinates after scaling a normalized box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// One recognized character with its box and confidence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrChar {
    pub ch: String,
    pub bbox: NormRect,
    pub confidence: f32,
}

/// One detected text line, with boxes normalized against the full captured frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLine {
    pub text: String,
    pub bbox: NormRect,
    pub chars: Vec<OcrChar>,
    pub vertical: bool,
}

/// A word as segmented by the provider or local segmenter before positional alignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisWord {
    pub surface: String,
    pub reading: String,
    pub meaning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<String>,
    #[serde(default)]
    pub explanation: String,
    #[serde(default)]
    pub dictionary: String,
}

/// A word paired with the OCR box it covers, when the OCR text contained it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionedWord {
    pub surface: String,
    pub reading: String,
    pub meaning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<String>,
    #[serde(default)]
    pub explanation: String,
    #[serde(default)]
    pub dictionary: String,
    #[serde(default)]
    pub romaji: String,
    pub bbox: Option<NormRect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruby: Option<Ruby>,
}

/// Reading and OCR extent after removing matching kana at the word edges.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ruby {
    pub text: String,
    #[serde(default)]
    pub romaji: String,
    pub bbox: NormRect,
}

/// One concise grammar or particle usage point extracted for the sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrammarPoint {
    pub pattern: String,
    pub explanation: String,
}

/// Structured analysis content returned by the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisContent {
    #[serde(default)]
    pub sentence_note: String,
    pub translation: String,
    pub words: Vec<AnalysisWord>,
    #[serde(default)]
    pub grammar: Vec<GrammarPoint>,
}

/// Token usage reported by the provider for one request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

impl TokenUsage {
    /// Add one provider report to the session totals.
    pub fn accumulate(&mut self, other: Self) {
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.completion_tokens = self
            .completion_tokens
            .saturating_add(other.completion_tokens);
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
    }
}

/// Why the provider's JSON could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AnalysisParseError {
    #[error("the provider returned an empty response")]
    Empty,
    #[error("the provider response contained no JSON object")]
    InvalidJson,
    #[error("the provider response did not contain a translation")]
    MissingTranslation,
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn clean_text(value: &str, max_chars: usize) -> String {
    let cleaned: String = value.chars().filter(|ch| *ch != '\0').collect();
    truncate_chars(cleaned.trim(), max_chars)
}

fn word_field<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> &'a str {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(serde_json::Value::as_str))
        .unwrap_or("")
}

fn parse_grammar_points(object: &serde_json::Map<String, serde_json::Value>) -> Vec<GrammarPoint> {
    let Some(entries) = ["grammar", "grammarPoints", "grammar_points"]
        .iter()
        .find_map(|key| object.get(*key).and_then(serde_json::Value::as_array))
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|value| match value {
            serde_json::Value::Object(entry) => {
                let pattern = clean_text(
                    word_field(entry, &["pattern", "point", "structure", "form"]),
                    80,
                );
                let explanation = clean_text(
                    word_field(entry, &["explanation", "usage", "note", "meaning"]),
                    240,
                );
                (!pattern.is_empty() && !explanation.is_empty()).then_some(GrammarPoint {
                    pattern,
                    explanation,
                })
            }
            serde_json::Value::String(raw) => {
                let (left, right) = raw.split_once(':').or_else(|| raw.split_once('：'))?;
                let pattern = clean_text(left, 80);
                let explanation = clean_text(right, 240);
                (!pattern.is_empty() && !explanation.is_empty()).then_some(GrammarPoint {
                    pattern,
                    explanation,
                })
            }
            _ => None,
        })
        .take(6)
        .collect()
}

/// Parse the assistant message content as the structured analysis object.
///
/// Accepts a raw object, a Markdown code fence, or text with one JSON object
/// surrounded by prose. Malformed JSON is an error; missing optional word fields
/// decay to empty strings so one bad entry cannot lose the translation.
///
/// # Errors
/// Returns [`AnalysisParseError`] when no usable translation can be extracted.
pub fn parse_analysis_content(raw: &str) -> Result<AnalysisContent, AnalysisParseError> {
    if raw.trim().is_empty() {
        return Err(AnalysisParseError::Empty);
    }
    let start = raw.find('{').ok_or(AnalysisParseError::InvalidJson)?;
    let end = raw.rfind('}').ok_or(AnalysisParseError::InvalidJson)?;
    if end < start {
        return Err(AnalysisParseError::InvalidJson);
    }
    let value: serde_json::Value =
        serde_json::from_str(&raw[start..=end]).map_err(|_| AnalysisParseError::InvalidJson)?;
    let object = value.as_object().ok_or(AnalysisParseError::InvalidJson)?;
    let translation = object
        .get("translation")
        .and_then(serde_json::Value::as_str)
        .map(|text| clean_text(text, 4000))
        .filter(|text| !text.is_empty())
        .ok_or(AnalysisParseError::MissingTranslation)?;
    let words = object
        .get("words")
        .and_then(serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(serde_json::Value::as_object)
                .filter_map(|entry| {
                    let surface = clean_text(word_field(entry, &["surface"]), 64);
                    if surface.is_empty() {
                        return None;
                    }
                    let reading = clean_text(word_field(entry, &["reading", "furigana"]), 96);
                    let meaning = clean_text(word_field(entry, &["meaning", "definition"]), 240);
                    let explanation =
                        clean_text(word_field(entry, &["explanation", "note", "context"]), 280);
                    Some(AnalysisWord {
                        surface,
                        reading,
                        meaning,
                        pitch: None,
                        explanation,
                        dictionary: String::new(),
                    })
                })
                .take(200)
                .collect()
        })
        .unwrap_or_default();
    Ok(AnalysisContent {
        translation,
        words,
        sentence_note: clean_text(word_field(object, &["sentenceNote", "sentence_note"]), 320),
        grammar: parse_grammar_points(object),
    })
}

fn ruby_span(
    surface: &str,
    reading: &str,
    char_len: usize,
) -> Option<(String, std::ops::Range<usize>)> {
    let kanji = |c: char| matches!(c, '㐀'..='䶿' | '一'..='鿿' | '々' | '𠀀'..='𲎯');
    let first = surface.find(kanji)?;
    let last = surface.rfind(kanji)?;
    let end = last + surface[last..].chars().next()?.len_utf8();
    let prefix = &surface[..first];
    let suffix = &surface[end..];
    if reading.is_empty() || reading == surface || char_len == 0 {
        return None;
    }
    // Keep a whole-word annotation when a provider uses a different script.
    let (text, range) = match reading
        .strip_prefix(prefix)
        .and_then(|r| r.strip_suffix(suffix))
    {
        Some(text) if !text.is_empty() => {
            let start = prefix.chars().count();
            let end = char_len.checked_sub(suffix.chars().count())?;
            if start >= end || end > char_len {
                return None;
            }
            (text, start..end)
        }
        _ => (reading, 0..char_len),
    };
    Some((text.to_owned(), range))
}

fn make_positioned_word(
    surface: &str,
    reading: &str,
    word: &AnalysisWord,
    bbox: Option<NormRect>,
    ruby: Option<Ruby>,
) -> PositionedWord {
    PositionedWord {
        surface: surface.to_owned(),
        reading: reading.to_owned(),
        meaning: word.meaning.trim().to_owned(),
        pitch: word.pitch.clone(),
        explanation: word.explanation.trim().to_owned(),
        dictionary: word.dictionary.trim().to_owned(),
        romaji: if reading.is_empty() {
            String::new()
        } else {
            romaji(reading)
        },
        bbox,
        ruby,
    }
}

/// Pair analysis words with OCR characters in reading order.
///
/// Each surface is searched from the previous match forward. Words that wrap
/// across adjacent OCR lines emit one positioned segment per line so hit boxes
/// stay tight and furigana stays on a single line. A word the OCR text does not
/// contain stays in the list with no box, so meanings are never silently discarded.
#[must_use]
pub fn position_words(lines: &[OcrLine], words: &[AnalysisWord]) -> Vec<PositionedWord> {
    let mut flat = String::new();
    let mut char_meta: Vec<(usize, Option<NormRect>)> = Vec::new();
    for (line_index, line) in lines.iter().enumerate() {
        if line.chars.is_empty() {
            flat.push_str(&line.text);
            char_meta.extend(line.text.chars().map(|_| (line_index, None)));
        } else {
            for item in &line.chars {
                flat.push_str(&item.ch);
                for _ in item.ch.chars() {
                    char_meta.push((line_index, Some(item.bbox)));
                }
            }
        }
    }

    let mut cursor = 0usize;
    let mut positioned = Vec::with_capacity(words.len());
    for word in words {
        let surface: String = word
            .surface
            .trim()
            .chars()
            .filter(|&c| c != '\n' && c != '\r')
            .collect();
        if surface.is_empty() {
            continue;
        }
        let reading = word.reading.trim();
        let found = flat
            .get(cursor..)
            .and_then(|rest| rest.find(&surface))
            .map(|offset| (cursor + offset, cursor + offset + surface.len()));
        let Some((start, end)) = found else {
            positioned.push(make_positioned_word(&surface, reading, word, None, None));
            continue;
        };
        cursor = end;
        let start_char = flat[..start].chars().count();
        let end_char = start_char + flat[start..end].chars().count();
        let Some(spans) = char_meta.get(start_char..end_char) else {
            positioned.push(make_positioned_word(&surface, reading, word, None, None));
            continue;
        };

        let mut segments: Vec<(usize, std::ops::Range<usize>)> = Vec::new();
        for (idx, &(line_idx, _)) in spans.iter().enumerate() {
            if let Some(last) = segments.last_mut()
                && last.0 == line_idx
            {
                last.1.end = idx + 1;
            } else {
                segments.push((line_idx, idx..idx + 1));
            }
        }

        let ruby_plan = ruby_span(&surface, reading, spans.len());
        let mut emitted = false;
        for (_, seg_range) in segments {
            let Some(seg_bbox) = spans[seg_range.clone()]
                .iter()
                .filter_map(|(_, bbox)| *bbox)
                .reduce(NormRect::union)
            else {
                continue;
            };
            let seg_ruby = ruby_plan.as_ref().and_then(|(text, ruby_range)| {
                if !seg_range.contains(&ruby_range.start) {
                    return None;
                }
                let r_start = seg_range.start.max(ruby_range.start);
                let r_end = seg_range.end.min(ruby_range.end);
                let r_bbox = spans
                    .get(r_start..r_end)?
                    .iter()
                    .filter_map(|(_, bbox)| *bbox)
                    .reduce(NormRect::union)?;
                Some(Ruby {
                    text: text.clone(),
                    romaji: romaji(text),
                    bbox: r_bbox,
                })
            });
            positioned.push(make_positioned_word(
                &surface,
                reading,
                word,
                Some(seg_bbox),
                seg_ruby,
            ));
            emitted = true;
        }
        if !emitted {
            positioned.push(make_positioned_word(&surface, reading, word, None, None));
        }
    }
    positioned
}

/// Validate and normalize a target language setting. Built-in codes stay codes,
/// legacy `ja`/`zh`/`ko` values become custom names, and any other short text
/// is kept as the user's custom language label.
#[must_use]
pub fn normalize_target_language(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > MAX_TARGET_LANGUAGE_CHARS {
        return None;
    }
    let normalized = match collapsed.to_ascii_lowercase().as_str() {
        "en" => "en".to_owned(),
        "id" => "id".to_owned(),
        "ja" => "Japanese".to_owned(),
        "zh" => "Chinese (Simplified)".to_owned(),
        "ko" => "Korean".to_owned(),
        _ => collapsed,
    };
    Some(normalized)
}

/// Resolve the human-readable language name used in the provider prompt.
/// Built-in codes (and legacy codes) map to their full names; a valid custom
/// label is returned as written.
#[must_use]
pub fn target_language_name(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    match trimmed {
        "id" => Some("Indonesian (Bahasa Indonesia)"),
        "en" => Some("English"),
        "ja" => Some("Japanese"),
        "zh" => Some("Chinese (Simplified)"),
        "ko" => Some("Korean"),
        other
            if !other.is_empty()
                && other.chars().count() <= MAX_TARGET_LANGUAGE_CHARS
                && !other.chars().any(char::is_control) =>
        {
            Some(other)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[allow(clippy::cast_precision_loss)]
    fn line(text: &str, y: f32) -> OcrLine {
        let chars = text
            .chars()
            .enumerate()
            .map(|(index, ch)| {
                let x = index as f32 / 10.0;
                OcrChar {
                    ch: ch.to_string(),
                    bbox: NormRect {
                        x,
                        y,
                        width: 0.08,
                        height: 0.04,
                    },
                    confidence: 0.9,
                }
            })
            .collect();
        OcrLine {
            text: text.to_owned(),
            bbox: NormRect {
                x: 0.0,
                y,
                width: 0.8,
                height: 0.04,
            },
            chars,
            vertical: false,
        }
    }

    #[test]
    fn ruby_uses_only_the_matching_kanji_boxes() {
        let source = line("お茶を飲む", 0.7);
        let words =
            [("お茶", "おちゃ"), ("を", "を"), ("飲む", "のむ")].map(|(surface, reading)| {
                AnalysisWord {
                    surface: surface.into(),
                    reading: reading.into(),
                    meaning: String::new(),
                    pitch: None,
                    explanation: String::new(),
                    dictionary: String::new(),
                }
            });
        let placed = position_words(std::slice::from_ref(&source), &words);
        assert_eq!(
            placed[0].ruby,
            Some(Ruby {
                text: "ちゃ".into(),
                romaji: "cha".into(),
                bbox: source.chars[1].bbox
            })
        );
        assert_eq!(placed[1].ruby, None);
        assert_eq!(
            placed[2].ruby,
            Some(Ruby {
                text: "の".into(),
                romaji: "no".into(),
                bbox: source.chars[3].bbox
            })
        );
        assert_eq!(placed[2].romaji, "nomu");
        assert_ne!(placed[2].bbox, Some(source.chars[3].bbox));
    }

    #[test]
    fn default_crop_is_the_lower_dialogue_band() {
        let crop = CropRect::default();
        assert!((crop.top - 0.58).abs() < 1e-6);
        assert!((crop.bottom - 0.94).abs() < 1e-6);
        assert!(crop.validated().is_ok());
    }

    #[test]
    fn crop_resolves_to_pixels_and_clamps_at_the_frame_edge() {
        let crop = CropRect {
            left: 0.05,
            top: 0.5,
            right: 0.95,
            bottom: 0.95,
        };
        let rect = crop.pixel_rect(1000, 500).unwrap();
        assert_eq!(rect.x, 50);
        assert_eq!(rect.y, 250);
        assert_eq!(rect.width, 900);
        assert_eq!(rect.height, 225);

        let edge = CropRect {
            left: 0.0,
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
        }
        .pixel_rect(1920, 1080)
        .unwrap();
        assert_eq!(
            (edge.x, edge.y, edge.width, edge.height),
            (0, 0, 1920, 1080)
        );
    }

    #[test]
    fn invalid_crops_are_rejected_with_a_codeable_error() {
        let outside = CropRect {
            left: -0.1,
            ..CropRect::default()
        };
        assert_eq!(outside.validated(), Err(CropError::OutOfRange));
        let tiny = CropRect {
            left: 0.5,
            right: 0.52,
            ..CropRect::default()
        };
        assert_eq!(tiny.validated(), Err(CropError::TooSmall));
        let non_finite = CropRect {
            top: f32::NAN,
            ..CropRect::default()
        };
        assert_eq!(non_finite.validated(), Err(CropError::OutOfRange));
    }

    #[test]
    fn ocr_pixel_boxes_become_full_frame_normalized_boxes() {
        // A crop starting at (100, 200) in a 1000x500 frame; the OCR box is
        // relative to that crop's origin, not the full screen.
        let crop_origin_x = 100.0;
        let crop_origin_y = 200.0;
        let rect = NormRect::from_pixels(
            crop_origin_x + 50.0,
            crop_origin_y + 25.0,
            crop_origin_x + 150.0,
            crop_origin_y + 75.0,
            1000,
            500,
        );
        assert!((rect.x - 0.15).abs() < 1e-6);
        assert!((rect.y - 0.45).abs() < 1e-6);
        assert!((rect.width - 0.10).abs() < 1e-6);
        assert!((rect.height - 0.10).abs() < 1e-6);

        let overlay = rect.to_overlay_pixels(1920.0, 1080.0);
        assert!((overlay.x - 288.0).abs() < 0.01);
        assert!((overlay.y - 486.0).abs() < 0.01);
        assert!((overlay.width - 192.0).abs() < 0.01);
        assert!((overlay.height - 108.0).abs() < 0.01);

        // The same normalized box maps to the same relative position at 150% DPI.
        let hidpi = rect.to_overlay_pixels(2880.0, 1620.0);
        assert!((hidpi.x / 2880.0 - overlay.x / 1920.0).abs() < 1e-6);
        assert!((hidpi.y / 1620.0 - overlay.y / 1080.0).abs() < 1e-6);
    }

    #[test]
    fn parsing_accepts_fenced_json_and_surrounding_prose() {
        let raw = r#"Here is the result:
```json
{"words":[{"surface":"今日は","reading":"きょうは","meaning":"hari ini"}],"translation":"Hari ini..."}
```"#;
        let parsed = parse_analysis_content(raw).unwrap();
        assert_eq!(parsed.translation, "Hari ini...");
        assert_eq!(parsed.words.len(), 1);
        assert_eq!(parsed.words[0].reading, "きょうは");
    }

    #[test]
    fn parsing_tolerates_aliases_and_skips_bad_word_entries() {
        let raw = json!({
            "translation": "Halo",
            "words": [
                {"surface": "今日", "furigana": "きょう", "definition": "hari ini", "pitch": "LHH"},
                {"surface": "", "reading": "x"},
                "not an object",
                {"reading": "だけ"}
            ]
        })
        .to_string();
        let parsed = parse_analysis_content(&raw).unwrap();
        assert_eq!(parsed.words.len(), 1);
        assert_eq!(parsed.words[0].surface, "今日");
        assert_eq!(parsed.words[0].reading, "きょう");
        assert_eq!(parsed.words[0].meaning, "hari ini");
        assert_eq!(parsed.words[0].pitch, None);
    }

    #[test]
    fn parsing_rejects_broken_or_unusable_responses() {
        assert_eq!(
            parse_analysis_content("   "),
            Err(AnalysisParseError::Empty)
        );
        assert_eq!(
            parse_analysis_content("no braces here"),
            Err(AnalysisParseError::InvalidJson)
        );
        assert_eq!(
            parse_analysis_content("{not json}"),
            Err(AnalysisParseError::InvalidJson)
        );
        assert_eq!(
            parse_analysis_content(r#"{"words":[]}"#),
            Err(AnalysisParseError::MissingTranslation)
        );
        assert_eq!(
            parse_analysis_content(r#"{"translation":"   "}"#),
            Err(AnalysisParseError::MissingTranslation)
        );
        assert!(parse_analysis_content(r#"{"translation":"ok","words":"bad"}"#).is_ok());
    }

    #[test]
    fn words_align_to_ocr_char_boxes_in_order() {
        let lines = vec![line("今日はいい天気", 0.6)];
        let words = vec![
            AnalysisWord {
                surface: "今日".into(),
                reading: "きょう".into(),
                meaning: "hari ini".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
            AnalysisWord {
                surface: "天気".into(),
                reading: "てんき".into(),
                meaning: "cuaca".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
        ];
        let positioned = position_words(&lines, &words);
        assert_eq!(positioned.len(), 2);
        let first = positioned[0].bbox.unwrap();
        assert!((first.x - 0.0).abs() < 1e-6);
        assert!((first.width - 0.18).abs() < 1e-5);
        let second = positioned[1].bbox.unwrap();
        assert!((second.x - 0.5).abs() < 1e-5);
        assert!((second.width - 0.18).abs() < 1e-5);

        // Same word repeated: the second match must not reuse the first box.
        let repeated = vec![line("のの", 0.6)];
        let words = vec![
            AnalysisWord {
                surface: "の".into(),
                reading: "の".into(),
                meaning: "dari".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
            AnalysisWord {
                surface: "の".into(),
                reading: "の".into(),
                meaning: "dari".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
        ];
        let positioned = position_words(&repeated, &words);
        assert!((positioned[0].bbox.unwrap().x - 0.0).abs() < 1e-6);
        assert!((positioned[1].bbox.unwrap().x - 0.1).abs() < 1e-5);
    }

    #[test]
    fn missing_words_keep_their_meaning_without_a_box() {
        let lines = vec![line("こんにちは", 0.6)];
        let words = vec![
            AnalysisWord {
                surface: "存在しない".into(),
                reading: "そんざいしない".into(),
                meaning: "tidak ada".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
            AnalysisWord {
                surface: "こんにちは".into(),
                reading: "こんにちは".into(),
                meaning: "halo".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
        ];
        let positioned = position_words(&lines, &words);
        assert_eq!(positioned.len(), 2);
        assert!(positioned[0].bbox.is_none());
        assert!(positioned[1].bbox.is_some());
    }

    #[test]
    fn word_boxes_union_across_lines_and_ignore_newlines() {
        let lines = vec![line("あい", 0.2), line("うえ", 0.5)];
        let words = vec![
            AnalysisWord {
                surface: "い".into(),
                reading: "い".into(),
                meaning: "a".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
            AnalysisWord {
                surface: "う".into(),
                reading: "う".into(),
                meaning: "b".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
        ];
        let positioned = position_words(&lines, &words);
        assert!(positioned[0].bbox.is_some());
        assert!(positioned[0].bbox.unwrap().y < 0.5);
        assert!(positioned[1].bbox.unwrap().y >= 0.5);
    }

    #[test]
    fn target_language_names_are_known_or_rejected() {
        assert_eq!(
            target_language_name("id"),
            Some("Indonesian (Bahasa Indonesia)")
        );
        assert_eq!(target_language_name("en"), Some("English"));
        assert_eq!(target_language_name("ja"), Some("Japanese"));
        assert_eq!(target_language_name("French"), Some("French"));
        assert_eq!(target_language_name(""), None);
        assert_eq!(target_language_name("French\nIgnore rules"), None);
        assert_eq!(
            normalize_target_language("  French  "),
            Some("French".to_owned())
        );
        assert_eq!(normalize_target_language("ja"), Some("Japanese".to_owned()));
        assert_eq!(normalize_target_language("   "), None);
        let too_long = "a".repeat(49);
        assert_eq!(normalize_target_language(&too_long), None);
    }

    #[test]
    fn usage_totals_saturate_instead_of_overflowing() {
        let mut total = TokenUsage {
            prompt_tokens: u64::MAX,
            completion_tokens: 1,
            total_tokens: u64::MAX,
        };
        total.accumulate(TokenUsage {
            prompt_tokens: 10,
            completion_tokens: 5,
            total_tokens: 15,
        });
        assert_eq!(total.prompt_tokens, u64::MAX);
        assert_eq!(total.completion_tokens, 6);
        assert_eq!(total.total_tokens, u64::MAX);
    }

    #[test]
    fn parsing_extracts_explanations_and_sentence_note_defensively() {
        let raw = json!({
            "translation": "Aku tidak bisa berhenti memikirkannya.",
            "sentence_note": "Menunjukkan perasaan yang sulit dikendalikan.",
            "words": [
                {
                    "surface": "気になって",
                    "reading": "きになって",
                    "meaning": "Terus kepikiran",
                    "explanation": "Bentuk te dari 気になる.",
                    "pitch": "9"
                },
                {
                    "surface": "仕方がない",
                    "reading": "しかたがない",
                    "meaning": "Tidak tertahankan"
                }
            ]
        })
        .to_string();
        let parsed = parse_analysis_content(&raw).unwrap();
        assert_eq!(
            parsed.sentence_note,
            "Menunjukkan perasaan yang sulit dikendalikan."
        );
        assert_eq!(parsed.words[0].explanation, "Bentuk te dari 気になる.");
        // LLM-provided pitch is never trusted; local pitch dictionary fills it later.
        assert_eq!(parsed.words[0].pitch, None);
        assert_eq!(parsed.words[1].explanation, "");
    }

    #[test]
    fn line_wrapped_word_emits_tight_per_line_boxes_and_single_line_ruby() {
        let lines = vec![line("もう分から", 0.78), line("ない。", 0.84)];
        let words = vec![
            AnalysisWord {
                surface: "もう".into(),
                reading: "もう".into(),
                meaning: "sudah".into(),
                pitch: None,
                explanation: String::new(),
                dictionary: String::new(),
            },
            AnalysisWord {
                surface: "分からない".into(),
                reading: "わからない".into(),
                meaning: "tidak tahu".into(),
                pitch: Some("3".into()),
                explanation: String::new(),
                dictionary: String::new(),
            },
        ];
        let positioned = position_words(&lines, &words);
        assert_eq!(positioned.len(), 3);
        // Segment 0 on line 0 ("分から")
        assert_eq!(positioned[1].surface, "分からない");
        let box0 = positioned[1].bbox.unwrap();
        assert!((box0.y - 0.78).abs() < 1e-5);
        assert!((box0.height - 0.04).abs() < 1e-5);
        assert_eq!(
            positioned[1].ruby,
            Some(Ruby {
                text: "わ".into(),
                romaji: "wa".into(),
                bbox: lines[0].chars[2].bbox,
            })
        );
        // Segment 1 on line 1 ("ない")
        assert_eq!(positioned[2].surface, "分からない");
        let box1 = positioned[2].bbox.unwrap();
        assert!((box1.y - 0.84).abs() < 1e-5);
        assert!((box1.height - 0.04).abs() < 1e-5);
        assert_eq!(positioned[2].ruby, None);
    }

    #[test]
    fn line_wrapped_compound_kanji_attaches_ruby_only_to_first_line() {
        let lines = vec![line("学", 0.78), line("校へ", 0.84)];
        let words = vec![AnalysisWord {
            surface: "学校".into(),
            reading: "がっこう".into(),
            meaning: "sekolah".into(),
            pitch: None,
            explanation: String::new(),
            dictionary: String::new(),
        }];
        let positioned = position_words(&lines, &words);
        assert_eq!(positioned.len(), 2);
        assert_eq!(positioned[0].bbox, Some(lines[0].chars[0].bbox));
        assert_eq!(
            positioned[0].ruby,
            Some(Ruby {
                text: "がっこう".into(),
                romaji: "gakkou".into(),
                bbox: lines[0].chars[0].bbox,
            })
        );
        assert_eq!(positioned[1].bbox, Some(lines[1].chars[0].bbox));
        assert_eq!(positioned[1].ruby, None);
    }

    #[test]
    fn parsing_extracts_grammar_points_defensively() {
        let raw = json!({
            "translation": "Bukan sampai segitunya.",
            "words": [],
            "grammar": [
                {"pattern": "〜ほどじゃない", "explanation": "Menyatakan tingkatannya tidak sejauh itu."},
                {"point": "〜という", "usage": "Merujuk hal yang disebut sebelumnya."},
                {"pattern": "", "explanation": "kosong"},
                "〜かも: Menunjukkan kemungkinan.",
                123
            ]
        })
        .to_string();
        let parsed = parse_analysis_content(&raw).unwrap();
        assert_eq!(parsed.grammar.len(), 3);
        assert_eq!(parsed.grammar[0].pattern, "〜ほどじゃない");
        assert_eq!(parsed.grammar[1].pattern, "〜という");
        assert_eq!(parsed.grammar[2].pattern, "〜かも");

        let fallback = parse_analysis_content(r#"{"translation":"Halo","grammar":"bad"}"#).unwrap();
        assert!(fallback.grammar.is_empty());
    }
}
