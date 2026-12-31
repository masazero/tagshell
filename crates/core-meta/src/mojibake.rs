//! Mojibake (character garbling) rescue for legacy Japanese MP3 / WAV tags.
//!
//! Legacy rippers and ID3v1/v2.3 tools often wrote raw Shift_JIS (CP932) bytes while marking
//! the frame as ISO-8859-1 (Latin-1) or Windows-1252. This module safely detects those
//! misdecoded strings and restores the original Japanese text without touching already-valid
//! Japanese or ASCII text.

use crate::model::{TagFields, TagPatch};

/// Reverse Windows-1252 special code points (0x80..=0x9F) back to their single-byte values.
fn cp1252_char_to_byte(c: char) -> Option<u8> {
    let code = c as u32;
    if code <= 0xFF {
        return Some(code as u8);
    }
    let mapped = match c {
        '\u{20AC}' => 0x80, // €
        '\u{201A}' => 0x82, // ‚
        '\u{0192}' => 0x83, // ƒ
        '\u{201E}' => 0x84, // „
        '\u{2026}' => 0x85, // …
        '\u{2020}' => 0x86, // †
        '\u{2021}' => 0x87, // ‡
        '\u{02C6}' => 0x88, // ˆ
        '\u{2030}' => 0x89, // ‰
        '\u{0160}' => 0x8A, // Š
        '\u{2039}' => 0x8B, // ‹
        '\u{0152}' => 0x8C, // Œ
        '\u{017D}' => 0x8E, // Ž
        '\u{2018}' => 0x91, // ‘
        '\u{2019}' => 0x92, // ’
        '\u{201C}' => 0x93, // “
        '\u{201D}' => 0x94, // ”
        '\u{2022}' => 0x95, // •
        '\u{2013}' => 0x96, // –
        '\u{2014}' => 0x97, // —
        '\u{02DC}' => 0x98, // ˜
        '\u{2122}' => 0x99, // ™
        '\u{0161}' => 0x9A, // š
        '\u{203A}' => 0x9B, // ›
        '\u{0153}' => 0x9C, // œ
        '\u{017E}' => 0x9E, // ž
        '\u{0178}' => 0x9F, // Ÿ
        _ => return None,
    };
    Some(mapped)
}

fn is_japanese_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x303F // CJK symbols & punctuation
        | 0x3040..=0x309F // Hiragana
        | 0x30A0..=0x30FF // Katakana
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xFF01..=0xFF9F // Fullwidth & halfwidth katakana
    )
}

/// Attempt to repair a Shift_JIS string that was mistakenly decoded as Latin-1 / Windows-1252.
/// Returns `Some(repaired)` only when recovery is unambiguous and produces valid Japanese text.
pub fn repair_shift_jis_mojibake(input: &str) -> Option<String> {
    if input.is_empty() || input.is_ascii() {
        return None;
    }
    // If it already contains normal Japanese characters, never touch it.
    if input.chars().any(is_japanese_char) {
        return None;
    }

    // Reconstruct the underlying 8-bit byte sequence (supports both pure ISO-8859-1 and Windows-1252).
    let mut raw = Vec::with_capacity(input.len());
    for c in input.chars() {
        raw.push(cp1252_char_to_byte(c)?);
    }

    // Decode as Shift_JIS (CP932) — require zero decode errors.
    let (decoded, _, had_errors) = encoding_rs::SHIFT_JIS.decode(&raw);
    if had_errors {
        return None;
    }

    let repaired = decoded.into_owned();
    if repaired == input {
        return None;
    }

    // Require at least one Japanese character so valid French/German/Spanish Latin-1 text
    // (like "Café", "Über") is never accidentally mangled into Shift_JIS.
    let jp_count = repaired.chars().filter(|&c| is_japanese_char(c)).count();
    let non_ascii_in = input.chars().filter(|c| !c.is_ascii()).count();
    if jp_count == 0 || (non_ascii_in >= 2 && jp_count == 0) {
        return None;
    }

    // Ensure no replacement characters or C0 control garbage appeared.
    if repaired.chars().any(|c| c == '\u{FFFD}' || (c.is_control() && c != '\n' && c != '\r' && c != '\t')) {
        return None;
    }

    Some(repaired)
}

/// Inspect all text fields in `TagFields` and build a `TagPatch` containing repaired fields
/// along with a human-readable preview list `(field_label, before, after)`.
pub fn repair_tag_fields(tags: &TagFields) -> (TagPatch, Vec<(String, String, String)>) {
    let mut patch = TagPatch::default();
    let mut changes = Vec::new();

    macro_rules! try_field {
        ($field:ident, $label:expr) => {
            if let Some(ref orig) = tags.$field {
                if let Some(fixed) = repair_shift_jis_mojibake(orig) {
                    changes.push(($label.to_string(), orig.clone(), fixed.clone()));
                    patch.$field = Some(Some(fixed));
                }
            }
        };
    }

    try_field!(title, "タイトル");
    try_field!(artist, "アーティスト");
    try_field!(album, "アルバム");
    try_field!(album_artist, "アルバムアーティスト");
    try_field!(genre, "ジャンル");
    try_field!(comment, "コメント");
    try_field!(composer, "作曲者");
    try_field!(copyright, "著作権");
    try_field!(title_sort, "タイトル読み");
    try_field!(artist_sort, "アーティスト読み");
    try_field!(album_sort, "アルバム読み");
    try_field!(lyrics, "歌詞");

    (patch, changes)
}

/// Encode a UTF-8 string into Shift_JIS (CP932) bytes for legacy WAV RIFF INFO compatibility.
pub fn encode_shift_jis(s: &str) -> Vec<u8> {
    let (cow, _, _) = encoding_rs::SHIFT_JIS.encode(s);
    cow.into_owned()
}
