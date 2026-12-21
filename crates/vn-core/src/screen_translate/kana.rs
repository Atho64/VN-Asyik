//! Deterministic display-only romanization and mora/pitch helpers.
//! Keep original kana for dictionary lookup, pitch matching, and speech.

/// Convert katakana characters in `text` to hiragana, leaving other characters intact.
#[must_use]
pub fn hiragana(text: &str) -> String {
    text.chars()
        .map(|c| {
            if ('ァ'..='ヶ').contains(&c) {
                char::from_u32(u32::from(c) - 96).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

/// Split kana text into Japanese morae (small combining kana stay attached to the preceding mora).
#[must_use]
pub fn morae(text: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for c in hiragana(text).chars() {
        if "ゃゅょぁぃぅぇぉゎ".contains(c)
            && let Some(last) = parts.last_mut()
        {
            last.push(c);
        } else {
            parts.push(c.to_string());
        }
    }
    parts
}

/// Per-mora pitch contour for a word reading and a Tokyo-accent downstep index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PitchContour {
    pub morae: Vec<String>,
    pub high: Vec<bool>,
    pub particle_high: bool,
}

/// Compute the pitch contour (L/H per mora plus following particle) from a kana reading
/// and a standard downstep number (`0` = heiban, `1` = atamadaka, `k` = drop after mora `k`).
/// Returns `None` if there are no morae or the downstep exceeds the mora count.
#[must_use]
pub fn pitch_contour(reading: &str, downstep: u8) -> Option<PitchContour> {
    let units = morae(reading);
    if units.is_empty() {
        return None;
    }
    let drop = usize::from(downstep);
    if drop > units.len() {
        return None;
    }
    let mut high = Vec::with_capacity(units.len());
    for idx in 0..units.len() {
        let is_high = match drop {
            0 => idx > 0,
            1 => idx == 0,
            k => idx > 0 && idx < k,
        };
        high.push(is_high);
    }
    let particle_high = drop == 0;
    Some(PitchContour {
        morae: units,
        high,
        particle_high,
    })
}

fn syllable(s: &str) -> String {
    const KANA: &str = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわゐゑをんがぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽゔぁぃぅぇぉゃゅょ";
    const LATIN: &str = "a i u e o ka ki ku ke ko sa shi su se so ta chi tsu te to na ni nu ne no ha hi fu he ho ma mi mu me mo ya yu yo ra ri ru re ro wa i e o n ga gi gu ge go za ji zu ze zo da ji zu de do ba bi bu be bo pa pi pu pe po vu a i u e o ya yu yo";
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let Some(base) = KANA
        .chars()
        .zip(LATIN.split_whitespace())
        .find_map(|(k, r)| (k == first).then_some(r))
    else {
        return s.to_owned();
    };
    let Some(next) = chars.next() else {
        return base.into();
    };
    let suffix = syllable(&next.to_string());
    let mut stem = &base[..base.len() - 1];
    if matches!(s, "てぃ" | "とぅ") {
        stem = "t";
    }
    if matches!(s, "でぃ" | "どぅ") {
        stem = "d";
    }
    if first == 'う' {
        stem = "w";
    }
    let tail = if matches!(stem, "sh" | "ch" | "j") {
        suffix.trim_start_matches('y')
    } else {
        &suffix
    };
    format!("{stem}{tail}")
}

/// Deterministically romanize Japanese kana using plain ASCII Hepburn rules
/// without macrons or diacritics (e.g. `おう`/`おお` -> `ou`/`oo`, `ー` doubles the vowel).
#[must_use]
pub fn romaji(text: &str) -> String {
    let parts = morae(text);
    let mut out = String::new();
    let mut geminate = false;
    for part in parts {
        if part == "っ" {
            geminate = true;
            continue;
        }
        if part == "ー" {
            geminate = false;
            if let Some(last) = out.chars().last()
                && matches!(last, 'a' | 'i' | 'u' | 'e' | 'o')
            {
                out.push(last);
            }
            continue;
        }
        let latin = syllable(&part);
        if let Some(first) = latin.chars().next() {
            if out.ends_with('n') && "aiueoy".contains(first) {
                out.push('\'');
            }
            if geminate && first.is_ascii_alphabetic() {
                out.push(if latin.starts_with("ch") { 't' } else { first });
            }
        }
        geminate = false;
        out.push_str(&latin);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_examples() {
        for (kana, latin) in [
            ("ありがとう", "arigatou"),
            ("がっこう", "gakkou"),
            ("きょう", "kyou"),
            ("かききゅうか", "kakikyuuka"),
            ("おおきい", "ookii"),
            ("しんぶん", "shinbun"),
            ("ちょっと", "chotto"),
            ("コーヒー", "koohii"),
            ("しんよう", "shin'you"),
            ("ティー", "tii"),
            ("まっちゃ", "matcha"),
        ] {
            assert_eq!(romaji(kana), latin, "failed for {kana}");
        }
    }

    #[test]
    fn pitch_units_and_contours() {
        assert_eq!(morae("キュッシュ"), ["きゅ", "っ", "しゅ"]);

        // Heiban [0]: L H H H + H particle
        let heiban = pitch_contour("がっこう", 0).expect("heiban");
        assert_eq!(heiban.high, [false, true, true, true]);
        assert!(heiban.particle_high);

        // Atamadaka [1]: H L + L particle
        let atamadaka = pitch_contour("あめ", 1).expect("atamadaka");
        assert_eq!(atamadaka.high, [true, false]);
        assert!(!atamadaka.particle_high);

        // Odaka [2]: L H + L particle
        let odaka = pitch_contour("はし", 2).expect("odaka");
        assert_eq!(odaka.high, [false, true]);
        assert!(!odaka.particle_high);

        // Nakadaka [2] on 3 morae: L H L + L particle
        let nakadaka = pitch_contour("こころ", 2).expect("nakadaka");
        assert_eq!(nakadaka.high, [false, true, false]);
        assert!(!nakadaka.particle_high);

        assert!(pitch_contour("はし", 3).is_none());
        assert!(pitch_contour("", 0).is_none());
    }
}
