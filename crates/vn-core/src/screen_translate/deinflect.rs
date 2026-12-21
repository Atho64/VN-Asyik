//! Deterministic Japanese deinflection and longest-match segmentation for
//! offline dictionary lookup and pitch-accent lemma fallback.

use std::collections::HashSet;

use super::AnalysisWord;

const MAX_SEGMENT_CHARS: usize = 12;

fn strip_last_char(value: &str) -> Option<(&str, char)> {
    let mut iter = value.char_indices();
    let (idx, ch) = iter.next_back()?;
    Some((&value[..idx], ch))
}

fn godan_i_to_u(stem: &str) -> Option<String> {
    let (prefix, last) = strip_last_char(stem)?;
    let mapped = match last {
        'い' => 'う',
        'き' => 'く',
        'ぎ' => 'ぐ',
        'し' => 'す',
        'ち' => 'つ',
        'に' => 'ぬ',
        'び' => 'ぶ',
        'み' => 'む',
        'り' => 'る',
        _ => return None,
    };
    Some(format!("{prefix}{mapped}"))
}

fn godan_a_to_u(stem: &str) -> Option<String> {
    let (prefix, last) = strip_last_char(stem)?;
    let mapped = match last {
        'わ' => 'う',
        'か' => 'く',
        'が' => 'ぐ',
        'さ' => 'す',
        'た' => 'つ',
        'な' => 'ぬ',
        'ば' => 'ぶ',
        'ま' => 'む',
        'ら' => 'る',
        _ => return None,
    };
    Some(format!("{prefix}{mapped}"))
}

fn godan_e_to_u(stem: &str) -> Option<String> {
    let (prefix, last) = strip_last_char(stem)?;
    let mapped = match last {
        'え' => 'う',
        'け' => 'く',
        'げ' => 'ぐ',
        'せ' => 'す',
        'て' => 'つ',
        'ね' => 'ぬ',
        'べ' => 'ぶ',
        'め' => 'む',
        'れ' => 'る',
        _ => return None,
    };
    Some(format!("{prefix}{mapped}"))
}

fn godan_o_to_u(stem: &str) -> Option<String> {
    let (prefix, last) = strip_last_char(stem)?;
    let mapped = match last {
        'お' => 'う',
        'こ' => 'く',
        'ご' => 'ぐ',
        'そ' => 'す',
        'と' => 'つ',
        'の' => 'ぬ',
        'ぼ' => 'ぶ',
        'も' => 'む',
        'ろ' => 'る',
        _ => return None,
    };
    Some(format!("{prefix}{mapped}"))
}

fn expand_irregular_and_suru(word: &str, push: &mut impl FnMut(String)) {
    match word {
        "いい" | "よかった" | "よくない" | "よくなかった" => {
            push("よい".to_owned());
        }
        "した" | "して" | "しない" | "しなかった" | "します" | "しました" | "しません"
        | "しよう" => push("する".to_owned()),
        "きた" | "きて" | "こない" | "こなかった" | "きます" | "きました" | "こよう" =>
        {
            push("くる".to_owned());
            push("来る".to_owned());
        }
        "来た" | "来て" | "来ない" | "来なかった" | "来ます" | "来ました" | "来よう" =>
        {
            push("来る".to_owned());
        }
        "ない" | "なかった" => push("ある".to_owned()),
        "行った" | "行って" => push("行く".to_owned()),
        "いった" | "いって" => {
            push("いく".to_owned());
            push("いう".to_owned());
        }
        _ => {}
    }

    for suffix in [
        "しませんでした",
        "しなかった",
        "しました",
        "しません",
        "しない",
        "します",
        "しよう",
        "できる",
        "した",
        "して",
    ] {
        if let Some(stem) = word.strip_suffix(suffix)
            && !stem.is_empty()
        {
            push(format!("{stem}する"));
            push(stem.to_owned());
        }
    }
}

fn expand_te_auxiliaries(word: &str, push: &mut impl FnMut(String)) {
    for (suffix, replacement) in [
        ("ていました", "て"),
        ("ています", "て"),
        ("ていません", "て"),
        ("ていた", "て"),
        ("ている", "て"),
        ("てた", "て"),
        ("てる", "て"),
        ("てしまう", "て"),
        ("てしまった", "て"),
        ("ちゃう", "て"),
        ("ちゃった", "て"),
        ("てみる", "て"),
        ("てみた", "て"),
        ("ておく", "て"),
        ("とく", "て"),
        ("てくる", "て"),
        ("てきた", "て"),
        ("ていく", "て"),
        ("ていった", "て"),
        ("ては", "て"),
        ("でいました", "で"),
        ("でいます", "で"),
        ("でいません", "で"),
        ("でいた", "で"),
        ("でいる", "で"),
        ("でた", "で"),
        ("でる", "で"),
        ("でしまう", "で"),
        ("でしまった", "で"),
        ("じゃう", "で"),
        ("じゃった", "で"),
        ("では", "で"),
    ] {
        if let Some(stem) = word.strip_suffix(suffix)
            && !stem.is_empty()
        {
            push(format!("{stem}{replacement}"));
        }
    }
}

fn expand_adjectives_and_polite(word: &str, push: &mut impl FnMut(String)) {
    for suffix in [
        "くなかった",
        "くありません",
        "くなかったら",
        "かったら",
        "かったり",
        "かった",
        "くない",
        "くなく",
        "くなる",
        "くなった",
        "くて",
        "ければ",
        "すぎる",
        "すぎた",
        "そう",
        "く",
        "さ",
    ] {
        if let Some(stem) = word.strip_suffix(suffix)
            && !stem.is_empty()
        {
            push(format!("{stem}い"));
        }
    }

    for suffix in [
        "ませんでした",
        "なかった",
        "ません",
        "ました",
        "ます",
        "たくない",
        "たくなかった",
        "たかった",
        "たい",
        "ない",
        "ず",
        "ぬ",
    ] {
        if let Some(stem) = word.strip_suffix(suffix)
            && !stem.is_empty()
        {
            push(format!("{stem}る"));
            if suffix.starts_with("ま") || suffix.starts_with("た") {
                if let Some(u_form) = godan_i_to_u(stem) {
                    push(u_form);
                }
            } else if let Some(u_form) = godan_a_to_u(stem) {
                push(u_form);
            }
        }
    }
}

fn expand_past_and_voice(word: &str, push: &mut impl FnMut(String)) {
    for suffix in [
        "られる",
        "られた",
        "られない",
        "させる",
        "させた",
        "させない",
    ] {
        if let Some(stem) = word.strip_suffix(suffix)
            && !stem.is_empty()
        {
            push(format!("{stem}る"));
        }
    }
    for suffix in ["れる", "れた", "れない", "せる", "せた", "せない"] {
        if let Some(stem) = word.strip_suffix(suffix)
            && !stem.is_empty()
        {
            if let Some(u_form) = godan_a_to_u(stem) {
                push(u_form);
            }
            if suffix.starts_with('れ')
                && let Some(u_form) = godan_e_to_u(stem)
            {
                push(u_form);
            }
        }
    }
    if let Some(stem) = word.strip_suffix("よう")
        && !stem.is_empty()
    {
        push(format!("{stem}る"));
    }
    if let Some(stem) = word.strip_suffix('う')
        && let Some(u_form) = godan_o_to_u(stem)
    {
        push(u_form);
    }
    if let Some(stem) = word.strip_suffix("れば")
        && !stem.is_empty()
    {
        push(format!("{stem}る"));
    }
    if let Some(stem) = word.strip_suffix('ば')
        && let Some(u_form) = godan_e_to_u(stem)
    {
        push(u_form);
    }

    for (suffixes, endings) in [
        (
            &["って", "った", "ったら", "ったり"][..],
            &['う', 'つ', 'る'][..],
        ),
        (&["いて", "いた", "いたら", "いたり"][..], &['く'][..]),
        (&["いで", "いだ", "いだら", "いだり"][..], &['ぐ'][..]),
        (
            &["んで", "んだ", "んだら", "んだり"][..],
            &['む', 'ぶ', 'ぬ'][..],
        ),
        (&["して", "した", "したら", "したり"][..], &['す'][..]),
        (&["て", "た", "たら", "たり"][..], &['る'][..]),
    ] {
        for suffix in suffixes {
            if let Some(stem) = word.strip_suffix(suffix)
                && !stem.is_empty()
            {
                for end in endings {
                    push(format!("{stem}{end}"));
                }
            }
        }
    }
}

fn expand_step(word: &str) -> Vec<String> {
    let mut next = Vec::new();
    let mut push = |candidate: String| {
        if !candidate.is_empty() && candidate != word {
            next.push(candidate);
        }
    };
    expand_irregular_and_suru(word, &mut push);
    expand_te_auxiliaries(word, &mut push);
    expand_adjectives_and_polite(word, &mut push);
    expand_past_and_voice(word, &mut push);
    next
}

/// Generate candidate dictionary headwords for a Japanese surface string,
/// starting with `surface` itself and expanding through up to 3 deinflection steps.
#[must_use]
pub fn deinflect_candidates(surface: &str) -> Vec<String> {
    let trimmed = surface.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut ordered = Vec::new();
    let mut frontier = Vec::new();
    seen.insert(trimmed.to_owned());
    ordered.push(trimmed.to_owned());
    frontier.push(trimmed.to_owned());

    for _depth in 0..3 {
        let mut next_frontier = Vec::new();
        for item in frontier {
            for candidate in expand_step(&item) {
                if seen.insert(candidate.clone()) {
                    ordered.push(candidate.clone());
                    next_frontier.push(candidate);
                }
            }
        }
        if next_frontier.is_empty() {
            break;
        }
        frontier = next_frontier;
    }
    ordered
}

fn is_skip_punctuation(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '。' | '、'
                | '「'
                | '」'
                | '『'
                | '』'
                | '（'
                | '）'
                | '！'
                | '？'
                | '…'
                | '・'
                | 'ー'
                | '.'
                | ','
                | '!'
                | '?'
                | '"'
                | '\''
                | '('
                | ')'
                | '['
                | ']'
                | '　'
        )
}

fn derive_surface_reading(surface: &str, lemma: &str, lemma_reading: &str) -> String {
    if surface == lemma {
        return lemma_reading.to_owned();
    }
    // Preserve kanji stem reading when surface and lemma share a kanji prefix and kana suffix.
    let shared_prefix_chars = surface
        .chars()
        .zip(lemma.chars())
        .take_while(|(a, b)| a == b)
        .count();
    if shared_prefix_chars > 0 {
        let lemma_tail: String = lemma.chars().skip(shared_prefix_chars).collect();
        let surface_tail: String = surface.chars().skip(shared_prefix_chars).collect();
        if !lemma_tail.is_empty()
            && let Some(reading_stem) = lemma_reading.strip_suffix(&lemma_tail)
        {
            return format!("{reading_stem}{surface_tail}");
        }
    }
    lemma_reading.to_owned()
}

/// Segment Japanese OCR text locally using longest-match dictionary lookup with
/// deinflection fallback. `lookup(candidate)` returns `(lemma_reading, gloss)`.
pub fn segment_offline_line<F>(text: &str, mut lookup: F) -> Vec<AnalysisWord>
where
    F: FnMut(&str) -> Option<(String, String)>,
{
    let chars: Vec<char> = text.chars().collect();
    let mut words = Vec::new();
    let mut idx = 0usize;

    while idx < chars.len() {
        if is_skip_punctuation(chars[idx]) {
            idx += 1;
            continue;
        }

        let max_len = (chars.len() - idx).min(MAX_SEGMENT_CHARS);
        let mut matched = None;

        for len in (1..=max_len).rev() {
            if chars[idx..idx + len]
                .iter()
                .any(|ch| *ch == '\n' || *ch == '\r')
            {
                continue;
            }
            let slice: String = chars[idx..idx + len].iter().collect();
            if slice.trim().is_empty() {
                continue;
            }
            // Prefer exact match before deinflection so short conjugated forms do not
            // lose to unrelated longer candidates, while still checking longest span first.
            let candidates = deinflect_candidates(&slice);
            if let Some((lemma, reading, gloss)) = candidates
                .into_iter()
                .find_map(|cand| lookup(&cand).map(|(reading, gloss)| (cand, reading, gloss)))
            {
                matched = Some((len, slice, lemma, reading, gloss));
                break;
            }
        }

        if let Some((len, surface, lemma, lemma_reading, gloss)) = matched {
            let reading = derive_surface_reading(&surface, &lemma, &lemma_reading);
            words.push(AnalysisWord {
                surface,
                reading,
                meaning: gloss.clone(),
                pitch: None,
                explanation: String::new(),
                dictionary: gloss,
            });
            idx += len;
        } else {
            idx += 1;
        }
    }

    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deinflects_common_verbs_and_adjectives() {
        assert!(
            deinflect_candidates("食べなかった")
                .iter()
                .any(|c| c == "食べる")
        );
        assert!(deinflect_candidates("行きたい").iter().any(|c| c == "行く"));
        assert!(
            deinflect_candidates("読んでいる")
                .iter()
                .any(|c| c == "読む")
        );
        assert!(
            deinflect_candidates("美しかった")
                .iter()
                .any(|c| c == "美しい")
        );
        assert!(
            deinflect_candidates("諦めたくない")
                .iter()
                .any(|c| c == "諦める")
        );
        assert_eq!(
            deinflect_candidates("約束").first().map(String::as_str),
            Some("約束")
        );
    }

    #[test]
    fn offline_segmentation_prefers_longest_match_and_preserves_reading() {
        let words = segment_offline_line("「食べなかった。」", |cand| match cand {
            "食べる" => Some(("たべる".into(), "to eat".into())),
            "食" => Some(("しょく".into(), "food".into())),
            _ => None,
        });
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].surface, "食べなかった");
        assert_eq!(words[0].reading, "たべなかった");
        assert_eq!(words[0].dictionary, "to eat");
    }
}
