//! Local offline dictionary (`JMdict` Common, CC BY-SA 4.0) and pitch accent
//! index (Kanjium, CC BY-SA 4.0). Downloaded once on explicit user action,
//! checksum-verified, and queried locally with zero network calls.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use serde::Deserialize;
use vn_core::screen_translate::{
    AnalysisWord, deinflect_candidates, hiragana, pitch_contour, segment_offline_line,
};

use super::models::{ModelError, ModelSpec, download_one, http_client, verify_file};

/// Pinned `jmdict-simplified` common English dictionary (EDRDG, CC BY-SA 4.0).
pub const JMDICT_SPEC: ModelSpec = ModelSpec {
    file_name: "jmdict-eng-common-3.6.2+20261208010459.json.tgz",
    url: "https://github.com/scriptin/jmdict-simplified/releases/download/3.6.2%2B20261208010459/jmdict-eng-common-3.6.2%2B20261208010459.json.tgz",
    sha256: "89b3388629102753d9b548f2415affdd26c2dbcaed49d8652dc7efebf3f036cf",
    size: 1_463_091,
};

/// Pinned Kanjium pitch accent TSV (`mifunetoshiro/kanjium`, CC BY-SA 4.0).
pub const KANJIUM_SPEC: ModelSpec = ModelSpec {
    file_name: "kanjium-accents.txt",
    url: "https://raw.githubusercontent.com/mifunetoshiro/kanjium/9ebca4589565c696e7c39e089e2e928ad65f678c/data/source_files/raw/accents.txt",
    sha256: "8bd0dd127dab32ceec94cb03ab1ba6b68858ea73421dfa1731af2f373deb4f20",
    size: 3_226_405,
};

pub const TOTAL_LOCAL_DATA_BYTES: u64 = JMDICT_SPEC.size + KANJIUM_SPEC.size;

#[must_use]
pub fn dictionary_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("screen-translate").join("dictionaries")
}

#[derive(Debug, Clone)]
pub struct LocalDataPaths {
    pub jmdict: PathBuf,
    pub kanjium: PathBuf,
}

impl LocalDataPaths {
    #[must_use]
    pub fn from_dir(dir: &Path) -> Self {
        Self {
            jmdict: dir.join(JMDICT_SPEC.file_name),
            kanjium: dir.join(KANJIUM_SPEC.file_name),
        }
    }

    #[must_use]
    pub fn present_bytes(&self) -> u64 {
        [
            (&self.jmdict, JMDICT_SPEC.size),
            (&self.kanjium, KANJIUM_SPEC.size),
        ]
        .into_iter()
        .filter(|(path, size)| std::fs::metadata(path).is_ok_and(|meta| meta.len() == *size))
        .map(|(_, size)| size)
        .sum()
    }

    #[must_use]
    pub fn all_sized(&self) -> bool {
        self.present_bytes() == TOTAL_LOCAL_DATA_BYTES
    }
}

/// Download and checksum-verify both local dictionary datasets.
///
/// # Errors
/// Returns [`ModelError`] when download, checksum, or write fails.
pub async fn ensure_local_data(data_dir: &Path) -> Result<LocalDataPaths, ModelError> {
    let dir = dictionary_dir(data_dir);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| ModelError::Io(err.to_string()))?;
    let paths = LocalDataPaths::from_dir(&dir);
    let client = http_client()?;
    for (spec, path) in [(JMDICT_SPEC, &paths.jmdict), (KANJIUM_SPEC, &paths.kanjium)] {
        if verify_file(path, &spec).await {
            continue;
        }
        download_one(&client, &dir, path, &spec).await?;
    }
    Ok(paths)
}

#[derive(Debug, Clone)]
struct DictEntry {
    reading: String,
    gloss: String,
}

/// Loaded offline `JMdict` + Kanjium pitch accent index.
#[derive(Debug, Default)]
pub struct LocalDictionary {
    /// Headword (kanji or kana) -> list of `(hiragana_reading, concise_english_gloss)`.
    jmdict: HashMap<String, Vec<DictEntry>>,
    /// `(surface_or_kanji, hiragana_reading)` -> validated downstep list (e.g. `"2"` or `"0, 2"`).
    pitch_exact: HashMap<(String, String), String>,
    /// Unambiguous kana-only reading -> downstep list (omits homophones with conflicting pitches).
    pitch_kana_unique: HashMap<String, Option<String>>,
}

#[derive(Deserialize)]
struct JmdictFile {
    #[serde(default)]
    words: Vec<JmdictWord>,
}

#[derive(Deserialize)]
struct JmdictWord {
    #[serde(default)]
    kanji: Vec<JmdictText>,
    #[serde(default)]
    kana: Vec<JmdictText>,
    #[serde(default)]
    sense: Vec<JmdictSense>,
}

#[derive(Deserialize)]
struct JmdictText {
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct JmdictSense {
    #[serde(default)]
    gloss: Vec<JmdictGloss>,
}

#[derive(Deserialize)]
struct JmdictGloss {
    #[serde(default)]
    lang: String,
    #[serde(default)]
    text: String,
}

fn format_glosses(word: &JmdictWord) -> String {
    let mut parts = Vec::new();
    for sense in &word.sense {
        for gloss in &sense.gloss {
            if (gloss.lang.is_empty() || gloss.lang == "eng") && !gloss.text.trim().is_empty() {
                let text = gloss.text.trim();
                if !parts.iter().any(|existing: &String| existing == text) {
                    parts.push(text.to_owned());
                    if parts.len() >= 4 {
                        return parts.join("; ");
                    }
                }
            }
        }
    }
    parts.join("; ")
}

fn extract_tar_json(tgz_bytes: &[u8]) -> Result<JmdictFile, String> {
    let mut decoder = GzDecoder::new(tgz_bytes);
    let mut header = [0_u8; 512];
    loop {
        match decoder.read_exact(&mut header) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(err) => return Err(err.to_string()),
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let size_str = std::str::from_utf8(&header[124..136])
            .unwrap_or("")
            .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
        let size = u64::from_str_radix(size_str, 8).unwrap_or(0);
        let name_end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = std::str::from_utf8(&header[..name_end]).unwrap_or("");
        let typeflag = header[156];
        let is_file = typeflag == 0 || typeflag == b'0';

        let is_json = std::path::Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
        if is_file && is_json && size > 0 {
            let mut limited = (&mut decoder).take(size);
            let parsed: JmdictFile =
                serde_json::from_reader(&mut limited).map_err(|err| err.to_string())?;
            return Ok(parsed);
        }

        let padded = size.div_ceil(512) * 512;
        if padded > 0 {
            std::io::copy(&mut (&mut decoder).take(padded), &mut std::io::sink())
                .map_err(|err| err.to_string())?;
        }
    }
    Err("No JSON dictionary file found inside archive".to_owned())
}

fn parse_downsteps(raw: &str, reading_kana: &str) -> Option<String> {
    let mut valid = Vec::new();
    for token in raw.split([',', ';', ' ']) {
        let digits: String = token
            .trim()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if digits.is_empty() {
            continue;
        }
        if let Ok(num) = digits.parse::<u8>()
            && pitch_contour(reading_kana, num).is_some()
        {
            let label = num.to_string();
            if !valid.contains(&label) {
                valid.push(label);
            }
        }
    }
    if valid.is_empty() {
        None
    } else {
        Some(valid.join(", "))
    }
}

impl LocalDictionary {
    /// Load both datasets from verified files on disk.
    ///
    /// # Errors
    /// Returns an error string when reading or parsing fails.
    pub fn load(paths: &LocalDataPaths) -> Result<Self, String> {
        let jmdict_bytes = std::fs::read(&paths.jmdict).map_err(|err| err.to_string())?;
        let jmdict_file = extract_tar_json(&jmdict_bytes)?;
        let kanjium_text =
            std::fs::read_to_string(&paths.kanjium).map_err(|err| err.to_string())?;
        Ok(Self::from_parsed(jmdict_file, &kanjium_text))
    }

    fn from_parsed(jmdict_file: JmdictFile, kanjium_text: &str) -> Self {
        let mut jmdict: HashMap<String, Vec<DictEntry>> = HashMap::new();
        for word in jmdict_file.words {
            let gloss = format_glosses(&word);
            if gloss.is_empty() {
                continue;
            }
            let primary_reading = word
                .kana
                .first()
                .map(|k| hiragana(k.text.trim()))
                .unwrap_or_default();
            if primary_reading.is_empty() {
                continue;
            }
            let mut keys = HashSet::new();
            for k in &word.kanji {
                let text = k.text.trim();
                if !text.is_empty() {
                    keys.insert(text.to_owned());
                }
            }
            for k in &word.kana {
                let text = k.text.trim();
                if !text.is_empty() {
                    keys.insert(text.to_owned());
                }
            }
            for key in keys {
                let list = jmdict.entry(key).or_default();
                if list.len() < 4 {
                    list.push(DictEntry {
                        reading: primary_reading.clone(),
                        gloss: gloss.clone(),
                    });
                }
            }
        }

        let mut pitch_exact: HashMap<(String, String), String> = HashMap::new();
        let mut pitch_kana_unique: HashMap<String, Option<String>> = HashMap::new();

        for line in kanjium_text.lines() {
            let mut cols = line.split('\t');
            let Some(surface) = cols.next().map(str::trim) else {
                continue;
            };
            let Some(reading_raw) = cols.next().map(str::trim) else {
                continue;
            };
            let Some(accent_raw) = cols.next().map(str::trim) else {
                continue;
            };
            if surface.is_empty() || accent_raw.is_empty() {
                continue;
            }
            let reading_kana = if reading_raw.is_empty() {
                hiragana(surface)
            } else {
                hiragana(reading_raw)
            };
            let Some(accent) = parse_downsteps(accent_raw, &reading_kana) else {
                continue;
            };

            pitch_exact
                .entry((surface.to_owned(), reading_kana.clone()))
                .or_insert_with(|| accent.clone());

            match pitch_kana_unique.get(&reading_kana) {
                None => {
                    pitch_kana_unique.insert(reading_kana, Some(accent));
                }
                Some(Some(existing)) if existing != &accent => {
                    // Homophones with distinct pitch patterns make reading-only lookup ambiguous.
                    pitch_kana_unique.insert(reading_kana, None);
                }
                _ => {}
            }
        }

        Self {
            jmdict,
            pitch_exact,
            pitch_kana_unique,
        }
    }

    /// Look up English dictionary gloss for a candidate word, preferring an entry
    /// whose reading matches `reading` when provided.
    #[must_use]
    pub fn lookup_gloss(&self, surface: &str, reading: &str) -> Option<(String, String)> {
        let reading_kana = hiragana(reading.trim());
        for candidate in deinflect_candidates(surface) {
            if let Some(entries) = self.jmdict.get(&candidate) {
                if !reading_kana.is_empty()
                    && let Some(exact) = entries.iter().find(|entry| entry.reading == reading_kana)
                {
                    return Some((exact.reading.clone(), exact.gloss.clone()));
                }
                if let Some(first) = entries.first() {
                    return Some((first.reading.clone(), first.gloss.clone()));
                }
            }
        }
        None
    }

    /// Look up pitch accent downstep(s) using spelling + reading + base form.
    /// Returns `None` when absent or ambiguous (never guesses).
    #[must_use]
    pub fn lookup_pitch(&self, surface: &str, reading: &str) -> Option<String> {
        let surface = surface.trim();
        if surface.is_empty() {
            return None;
        }
        let reading_kana = hiragana(reading.trim());
        let candidates = deinflect_candidates(surface);

        // 1. Exact (surface, reading) match
        if !reading_kana.is_empty() {
            if let Some(accent) = self
                .pitch_exact
                .get(&(surface.to_owned(), reading_kana.clone()))
            {
                return Some(accent.clone());
            }
            // 2. Deinflected base lemma paired with dictionary reading if unambiguous
            for lemma in candidates.iter().skip(1) {
                if let Some(entries) = self.jmdict.get(lemma) {
                    for entry in entries {
                        if let Some(accent) = self
                            .pitch_exact
                            .get(&(lemma.clone(), entry.reading.clone()))
                        {
                            // Ensure the inflected reading starts with the same kana prefix or matches.
                            if reading_kana == entry.reading
                                || reading_kana
                                    .chars()
                                    .next()
                                    .is_some_and(|c| entry.reading.starts_with(c))
                            {
                                return Some(accent.clone());
                            }
                        }
                    }
                }
                if let Some(accent) = self.pitch_exact.get(&(lemma.clone(), reading_kana.clone())) {
                    return Some(accent.clone());
                }
            }
        }

        // 3. Exact kanji headword without reading only if Kanjium has a unique reading for it
        let mut matched_for_surface: Option<&str> = None;
        for ((k_surface, _), accent) in &self.pitch_exact {
            if k_surface == surface {
                match matched_for_surface {
                    None => matched_for_surface = Some(accent.as_str()),
                    Some(prev) if prev != accent => return None,
                    _ => {}
                }
            }
        }
        if let Some(accent) = matched_for_surface {
            return Some(accent.to_owned());
        }

        // 4. Kana-only unambiguous fallback
        if !reading_kana.is_empty()
            && hiragana(surface) == reading_kana
            && let Some(Some(accent)) = self.pitch_kana_unique.get(&reading_kana)
        {
            return Some(accent.clone());
        }

        None
    }

    /// Enrich AI-segmented words with offline dictionary glosses and verified pitch accents.
    pub fn enrich_words(&self, words: &mut [AnalysisWord]) {
        for word in words {
            if word.dictionary.is_empty()
                && let Some((_, gloss)) = self.lookup_gloss(&word.surface, &word.reading)
            {
                word.dictionary = gloss;
            }
            word.pitch = self.lookup_pitch(&word.surface, &word.reading);
        }
    }

    /// Segment OCR text offline without an AI provider.
    #[must_use]
    pub fn analyze_offline(&self, source_text: &str) -> Vec<AnalysisWord> {
        self.analyze_offline_with_glossary(source_text, &[])
    }

    /// Segment OCR text offline while giving per-game glossary names priority
    /// over general dictionary splits.
    #[must_use]
    pub fn analyze_offline_with_glossary(
        &self,
        source_text: &str,
        glossary: &[vn_core::screen_translate::GlossaryEntry],
    ) -> Vec<AnalysisWord> {
        let compact: String = source_text
            .chars()
            .filter(|&c| c != '\n' && c != '\r')
            .collect();
        let glossary_map: HashMap<String, &vn_core::screen_translate::GlossaryEntry> = glossary
            .iter()
            .filter_map(|entry| {
                let key = vn_core::screen_translate::normalize_glossary_key(&entry.source);
                (!key.is_empty()).then_some((key, entry))
            })
            .collect();
        let mut words = segment_offline_line(&compact, |cand| {
            if !glossary_map.is_empty()
                && !cand.starts_with(char::is_whitespace)
                && !cand.ends_with(char::is_whitespace)
            {
                let key = vn_core::screen_translate::normalize_glossary_key(cand);
                if let Some(entry) = glossary_map.get(&key) {
                    return Some((entry.reading.clone(), entry.target.clone()));
                }
            }
            self.jmdict
                .get(cand)
                .and_then(|list| list.first())
                .map(|entry| (entry.reading.clone(), entry.gloss.clone()))
        });
        for word in &mut words {
            word.pitch = self.lookup_pitch(&word.surface, &word.reading);
        }
        words
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    fn sample_dict() -> LocalDictionary {
        let jmdict = JmdictFile {
            words: vec![
                JmdictWord {
                    kanji: vec![JmdictText {
                        text: "食べる".into(),
                    }],
                    kana: vec![JmdictText {
                        text: "たべる".into(),
                    }],
                    sense: vec![JmdictSense {
                        gloss: vec![JmdictGloss {
                            lang: "eng".into(),
                            text: "to eat".into(),
                        }],
                    }],
                },
                JmdictWord {
                    kanji: vec![JmdictText { text: "橋".into() }],
                    kana: vec![JmdictText {
                        text: "はし".into(),
                    }],
                    sense: vec![JmdictSense {
                        gloss: vec![JmdictGloss {
                            lang: "eng".into(),
                            text: "bridge".into(),
                        }],
                    }],
                },
                JmdictWord {
                    kanji: vec![JmdictText { text: "箸".into() }],
                    kana: vec![JmdictText {
                        text: "はし".into(),
                    }],
                    sense: vec![JmdictSense {
                        gloss: vec![JmdictGloss {
                            lang: "eng".into(),
                            text: "chopsticks".into(),
                        }],
                    }],
                },
                JmdictWord {
                    kanji: vec![JmdictText {
                        text: "分かる".into(),
                    }],
                    kana: vec![JmdictText {
                        text: "わかる".into(),
                    }],
                    sense: vec![JmdictSense {
                        gloss: vec![JmdictGloss {
                            lang: "eng".into(),
                            text: "to understand".into(),
                        }],
                    }],
                },
            ],
        };
        let kanjium = "\
雨\tあめ\t1
飴\tあめ\t0
橋\tはし\t2
箸\tはし\t1
食べる\tたべる\t2
分かる\tわかる\t2
";
        LocalDictionary::from_parsed(jmdict, kanjium)
    }

    #[test]
    fn distinguishes_homophone_pitch_accents_and_refuses_ambiguous_kana() {
        let dict = sample_dict();
        assert_eq!(dict.lookup_pitch("雨", "あめ").as_deref(), Some("1"));
        assert_eq!(dict.lookup_pitch("飴", "あめ").as_deref(), Some("0"));
        assert_eq!(dict.lookup_pitch("橋", "はし").as_deref(), Some("2"));
        assert_eq!(dict.lookup_pitch("箸", "はし").as_deref(), Some("1"));
        // Kana-only はし is ambiguous between 2 and 1, so return None rather than guessing.
        assert_eq!(dict.lookup_pitch("はし", "はし"), None);
        // Unambiguous reading returns its verified accent.
        assert_eq!(dict.lookup_pitch("たべる", "たべる").as_deref(), Some("2"));
    }

    #[test]
    fn offline_analysis_deinflects_and_attaches_pitch() {
        let dict = sample_dict();
        let words = dict.analyze_offline("食べなかった");
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].dictionary, "to eat");
        assert_eq!(words[0].pitch.as_deref(), Some("2"));
    }

    #[test]
    fn offline_analysis_joins_line_wrapped_words() {
        let dict = sample_dict();
        let words = dict.analyze_offline("分から\nない");
        assert!(!words.is_empty());
        assert_eq!(words[0].surface, "分からない");
        assert_eq!(words[0].dictionary, "to understand");
    }

    #[test]
    fn offline_analysis_prioritizes_per_game_glossary_names() {
        let dict = sample_dict();
        let glossary = vec![vn_core::screen_translate::GlossaryEntry {
            source: "神戸小鳥".into(),
            target: "Kanbe Kotori".into(),
            reading: "かんべことり".into(),
        }];
        let words = dict.analyze_offline_with_glossary("神戸小鳥を食べる", &glossary);
        assert_eq!(words[0].surface, "神戸小鳥");
        assert_eq!(words[0].reading, "かんべことり");
        assert_eq!(words[0].meaning, "Kanbe Kotori");
    }

    #[test]
    fn extracts_jmdict_json_from_tar_gzip() {
        let json_payload = r#"{"words":[{"kanji":[{"text":"約束"}],"kana":[{"text":"やくそく"}],"sense":[{"gloss":[{"lang":"eng","text":"promise"}]}]}]}"#.as_bytes();
        let mut tar_data = Vec::new();
        let mut header = [0_u8; 512];
        let name = b"jmdict-eng-common.json";
        header[..name.len()].copy_from_slice(name);
        let size_octal = format!("{:011o}\0", json_payload.len());
        header[124..136].copy_from_slice(size_octal.as_bytes());
        header[156] = b'0';
        tar_data.extend_from_slice(&header);
        tar_data.extend_from_slice(json_payload);
        let rem = json_payload.len() % 512;
        if rem != 0 {
            tar_data.extend(std::iter::repeat_n(0_u8, 512 - rem));
        }
        tar_data.extend(std::iter::repeat_n(0_u8, 1024));

        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&tar_data).expect("write tar");
        let tgz = gz.finish().expect("finish gz");

        let parsed = extract_tar_json(&tgz).expect("parse tgz");
        assert_eq!(parsed.words.len(), 1);
        assert_eq!(parsed.words[0].kanji[0].text, "約束");
    }
}
