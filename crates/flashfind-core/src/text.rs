//! Text normalisation shared by the file-name index and the content tokenizer.
//!
//! Search in FlashFind is case-insensitive and accent-insensitive by default.
//! Both indexes store a *folded* form of the text and queries are folded the
//! same way, so `resume` finds `Résumé.pdf` and `strasse` finds `Straße`.

use unicode_normalization::char::{decompose_compatible, is_combining_mark};

/// Append the folded form of `c` to `out`.
///
/// Folding lower-cases, strips diacritics, expands ligatures and maps
/// compatibility forms (full-width letters, superscripts, …) to their plain
/// equivalents. Combining marks fold to nothing.
#[inline]
pub fn fold_char(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    fold_char_slow(c, out);
}

#[cold]
fn fold_char_slow(c: char, out: &mut String) {
    // Strip Arabic Tatweel / Kashida (`ـ`) so stretched words match plain ones.
    if c == '\u{0640}' {
        return;
    }
    for lower in c.to_lowercase() {
        match lower {
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ø' => out.push('o'),
            'đ' | 'ð' => out.push('d'),
            'ł' => out.push('l'),
            'ı' => out.push('i'),
            'þ' => out.push_str("th"),
            // Arabic orthographic unification: Alif Wasla, Taa Marbuta, Alif Maqsura, digits.
            '\u{0671}' => out.push('\u{0627}'),
            '\u{0629}' => out.push('\u{0647}'),
            '\u{0649}' => out.push('\u{064a}'),
            '\u{0660}'..='\u{0669}' => {
                out.push((b'0' + (lower as u32 - 0x0660) as u8) as char);
            }
            '\u{06F0}'..='\u{06F9}' => {
                out.push((b'0' + (lower as u32 - 0x06F0) as u8) as char);
            }
            _ if lower.is_ascii() => out.push(lower),
            _ => decompose_compatible(lower, |d| {
                if !is_combining_mark(d) && d != '\u{0640}' {
                    // Decomposition can surface upper-case or ASCII pieces
                    // (e.g. "㎏" -> "kg", "Ａ" -> "A") or Arabic presentation forms.
                    match d {
                        '\u{0671}' => out.push('\u{0627}'),
                        '\u{0629}' => out.push('\u{0647}'),
                        '\u{0649}' => out.push('\u{064a}'),
                        _ => {
                            for l in d.to_lowercase() {
                                out.push(l);
                            }
                        }
                    }
                }
            }),
        }
    }
}

/// Strip common Arabic clitic/article prefixes (`ال`, `وال`, `بال`, `لل`, …)
/// from an already-folded token, keeping at least 3 characters in the stem.
pub fn arabic_light_stem(folded: &str) -> Option<&str> {
    let first = folded.chars().next()?;
    if !('\u{0600}'..='\u{06FF}').contains(&first) {
        return None;
    }
    let char_count = folded.chars().count();
    if char_count < 4 {
        return None;
    }
    for prefix in [
        "\u{0648}\u{0627}\u{0644}", // وال
        "\u{0628}\u{0627}\u{0644}", // بال
        "\u{0643}\u{0627}\u{0644}", // كال
        "\u{0641}\u{0627}\u{0644}", // فال
        "\u{0644}\u{0644}",         // لل
        "\u{0627}\u{0644}",         // ال
    ] {
        if let Some(rest) = folded.strip_prefix(prefix) {
            if rest.chars().count() >= 3 {
                return Some(rest);
            }
        }
    }
    if char_count >= 5 {
        for prefix in [
            "\u{0648}", // و
            "\u{0628}", // ب
            "\u{0644}", // ل
            "\u{0641}", // ف
            "\u{0643}", // ك
        ] {
            if let Some(rest) = folded.strip_prefix(prefix) {
                if rest.chars().count() >= 3 {
                    return Some(rest);
                }
            }
        }
    }
    None
}

/// Fold a whole string. See [`fold_char`].
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    fold_into(s, &mut out);
    out
}

/// Fold `s`, appending to `out`.
pub fn fold_into(s: &str, out: &mut String) {
    if s.is_ascii() {
        // Fast path: the overwhelmingly common case for file names.
        let start = out.len();
        out.push_str(s);
        // SAFETY: ASCII lower-casing keeps the bytes valid UTF-8.
        unsafe { out.as_bytes_mut()[start..].make_ascii_lowercase() };
        return;
    }
    for c in s.chars() {
        fold_char(c, out);
    }
}

/// True for characters that are indexed as single-character tokens
/// (CJK ideographs, kana and hangul), because those scripts do not separate
/// words with spaces.
#[inline]
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF      // Hiragana, Katakana
        | 0x3400..=0x4DBF    // CJK Extension A
        | 0x4E00..=0x9FFF    // CJK Unified Ideographs
        | 0xAC00..=0xD7AF    // Hangul syllables
        | 0xF900..=0xFAFF    // CJK Compatibility Ideographs
        | 0xFF66..=0xFF9F    // Half-width katakana
        | 0x20000..=0x2FA1F  // CJK Extensions B..F, supplement
    )
}

/// True for characters that can be part of a word token.
#[inline]
pub fn is_word_char(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric()
    } else {
        c.is_alphanumeric() || is_combining_mark(c) || c == '\u{0640}'
    }
}

/// Human readable byte size, e.g. `1.4 MB`.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

/// Group digits with thin separators: `1234567` -> `1,234,567`.
pub fn format_count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_case_and_diacritics() {
        assert_eq!(fold("Résumé"), "resume");
        assert_eq!(fold("ZÜRICH"), "zurich");
        assert_eq!(fold("Straße"), "strasse");
        assert_eq!(fold("naïve café"), "naive cafe");
        assert_eq!(fold("Ærøskøbing"), "aeroskobing");
        assert_eq!(fold("İstanbul"), "istanbul");
        assert_eq!(fold("Łódź"), "lodz");
    }

    #[test]
    fn folds_compatibility_forms() {
        assert_eq!(fold("ﬁle ﬂow"), "file flow");
        assert_eq!(fold("ＡＢＣ１２３"), "abc123");
        // Decomposed input (NFD) folds like precomposed input.
        assert_eq!(fold("e\u{301}cole"), "ecole");
    }

    #[test]
    fn keeps_non_latin_scripts() {
        assert_eq!(fold("Ελληνικά"), "ελληνικα");
        assert_eq!(fold("日本語"), "日本語");
        assert_eq!(fold("ПРИВЕТ"), "привет");
    }

    #[test]
    fn normalizes_arabic_orthography_and_stems() {
        // Diacritics, Tatweel, Alif variants, Taa Marbuta, Alif Maqsura, digits.
        assert_eq!(fold("اَلْكِـتَابُ"), "الكتاب");
        assert_eq!(fold("أحمد إسلام آلة ٱبن"), "احمد اسلام اله ابن");
        assert_eq!(fold("مدرسة مستشفى"), fold("مدرسه مستشفي"));
        assert_eq!(fold("تقرير ٢٠٢٦"), "تقرير 2026");
        assert_eq!(arabic_light_stem(&fold("الكتاب")), Some("كتاب"));
        assert_eq!(arabic_light_stem(&fold("والشركات")), Some("شركات"));
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.00 KB");
        assert_eq!(format_size(1536), "1.50 KB");
        assert_eq!(format_size(10 * 1024 * 1024), "10.0 MB");
        assert_eq!(format_size(250 * 1024 * 1024), "250 MB");
        assert_eq!(format_count(1234567), "1,234,567");
        assert_eq!(format_count(999), "999");
    }
}
