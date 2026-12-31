//! Filename <-> Tag conversion and batch auto-track-numbering utilities.
//!
//! Supports familiar placeholders:
//! `%title%`, `%artist%`, `%album%`, `%album_artist%`, `%year%`, `%track%`, `%disc%`, `%genre%`.

use crate::batch::BatchWriteReport;
use crate::error::{MetaError, Result};
use crate::model::{MediaFormat, TagFields, TagPatch, WriteOptions};
use crate::timestamp::FileTimestamps;
use std::path::{Path, PathBuf};

const PLACEHOLDERS: &[&str] = &[
    "%title%",
    "%artist%",
    "%album%",
    "%album_artist%",
    "%year%",
    "%track%",
    "%disc%",
    "%genre%",
];

#[derive(Debug, Clone)]
enum PatternToken {
    Literal(String),
    Field(&'static str),
}

fn tokenize_pattern(pattern: &str) -> Vec<PatternToken> {
    let mut tokens = Vec::new();
    let mut pos = 0usize;
    let mut lit_buf = String::new();

    while pos < pattern.len() {
        let rest = &pattern[pos..];
        if let Some(&ph) = PLACEHOLDERS.iter().find(|&&p| rest.starts_with(p)) {
            if !lit_buf.is_empty() {
                tokens.push(PatternToken::Literal(std::mem::take(&mut lit_buf)));
            }
            tokens.push(PatternToken::Field(ph));
            pos += ph.len();
        } else {
            let ch = rest.chars().next().unwrap();
            lit_buf.push(ch);
            pos += ch.len_utf8();
        }
    }
    if !lit_buf.is_empty() {
        tokens.push(PatternToken::Literal(lit_buf));
    }
    tokens
}

/// Extract tags from a file stem (filename without extension) using a pattern such as
/// `%track% - %artist% - %title%`.
pub fn extract_tags_from_filename(stem: &str, pattern: &str) -> TagPatch {
    let tokens = tokenize_pattern(pattern);
    let mut patch = TagPatch::default();
    let mut cursor = stem;

    let mut i = 0usize;
    while i < tokens.len() {
        match &tokens[i] {
            PatternToken::Literal(lit) => {
                if let Some(after) = cursor.strip_prefix(lit.as_str()) {
                    cursor = after;
                } else if let Some(idx) = cursor.find(lit.as_str()) {
                    cursor = &cursor[idx + lit.len()..];
                } else {
                    break;
                }
            }
            PatternToken::Field(ph) => {
                let value = if let Some(PatternToken::Literal(next_lit)) = tokens.get(i + 1) {
                    if let Some(idx) = cursor.find(next_lit.as_str()) {
                        let val = &cursor[..idx];
                        cursor = &cursor[idx..];
                        val
                    } else {
                        let val = cursor;
                        cursor = "";
                        val
                    }
                } else {
                    let val = cursor;
                    cursor = "";
                    val
                };

                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    match *ph {
                        "%title%" => patch.title = Some(Some(trimmed.to_string())),
                        "%artist%" => patch.artist = Some(Some(trimmed.to_string())),
                        "%album%" => patch.album = Some(Some(trimmed.to_string())),
                        "%album_artist%" => patch.album_artist = Some(Some(trimmed.to_string())),
                        "%year%" => patch.year = Some(Some(trimmed.to_string())),
                        "%genre%" => patch.genre = Some(Some(trimmed.to_string())),
                        "%track%" => {
                            let (t, tot) = TagFields::parse_number_pair(trimmed);
                            if t.is_some() {
                                patch.track = Some(t);
                            }
                            if tot.is_some() {
                                patch.track_total = Some(tot);
                            }
                        }
                        "%disc%" => {
                            let (d, tot) = TagFields::parse_number_pair(trimmed);
                            if d.is_some() {
                                patch.disc = Some(d);
                            }
                            if tot.is_some() {
                                patch.disc_total = Some(tot);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        i += 1;
    }
    patch
}

/// Sanitize a string for safe use as a Windows filename component.
pub fn sanitize_windows_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        let mapped = match c {
            '\\' => '￥',
            '/' => '／',
            ':' => '：',
            '*' => '＊',
            '?' => '？',
            '"' => '”',
            '<' => '＜',
            '>' => '＞',
            '|' => '｜',
            c if c.is_control() => ' ',
            other => other,
        };
        out.push(mapped);
    }
    out.trim().trim_end_matches('.').to_string()
}

/// Build a new filename stem from `TagFields` using a pattern like `%track% - %artist% - %title%`.
pub fn format_filename_from_tags(tags: &TagFields, pattern: &str) -> String {
    let tokens = tokenize_pattern(pattern);
    let mut out = String::new();

    for tok in tokens {
        match tok {
            PatternToken::Literal(lit) => out.push_str(&lit),
            PatternToken::Field(ph) => {
                let val = match ph {
                    "%title%" => tags.title.clone().unwrap_or_default(),
                    "%artist%" => tags.artist.clone().unwrap_or_default(),
                    "%album%" => tags.album.clone().unwrap_or_default(),
                    "%album_artist%" => tags.album_artist.clone().unwrap_or_default(),
                    "%year%" => tags.year.clone().unwrap_or_default(),
                    "%genre%" => tags.genre.clone().unwrap_or_default(),
                    "%track%" => tags.track.map(|t| format!("{t:02}")).unwrap_or_default(),
                    "%disc%" => tags.disc.map(|d| d.to_string()).unwrap_or_default(),
                    _ => String::new(),
                };
                out.push_str(&val);
            }
        }
    }

    sanitize_windows_filename(&out)
}

/// Rename a file on disk based on its tags and pattern, keeping its extension and directory.
pub fn rename_file_from_tags(
    path: &Path,
    tags: &TagFields,
    pattern: &str,
    preserve_timestamps: bool,
) -> Result<PathBuf> {
    let new_stem = format_filename_from_tags(tags, pattern);
    if new_stem.is_empty() {
        return Err(MetaError::InvalidFormat(
            "変換後のファイル名が空になるためリネームできません".into(),
        ));
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let file_name = if ext.is_empty() {
        new_stem
    } else {
        format!("{new_stem}.{ext}")
    };
    let dest = path
        .parent()
        .map(|p| p.join(&file_name))
        .unwrap_or_else(|| PathBuf::from(&file_name));

    if dest == path {
        return Ok(dest);
    }
    if dest.exists() {
        return Err(MetaError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("同名のファイルが既に存在します: {}", dest.display()),
        )));
    }

    let ts = if preserve_timestamps {
        Some(FileTimestamps::capture(path)?)
    } else {
        None
    };

    std::fs::rename(path, &dest)?;

    if let Some(t) = ts {
        let _ = t.restore(&dest);
    }
    Ok(dest)
}

/// Assign sequential track numbers (`start_at`, `start_at + 1`, ...) across a list of files.
pub fn auto_number_tracks(
    paths: &[PathBuf],
    start_at: u32,
    set_total: bool,
    options: &WriteOptions,
) -> BatchWriteReport {
    let mut report = BatchWriteReport::default();
    let total = paths.len() as u32;

    for (idx, path) in paths.iter().enumerate() {
        if !MediaFormat::from_path(path).is_writable() {
            report.skipped_readonly.push(path.clone());
            continue;
        }
        let patch = TagPatch {
            track: Some(Some(start_at + idx as u32)),
            track_total: if set_total { Some(Some(total)) } else { None },
            ..Default::default()
        };
        match crate::write_metadata(path, &patch, options) {
            Ok(()) => report.succeeded.push(path.clone()),
            Err(e) => report.failed.push((path.clone(), e.to_string())),
        }
    }
    report
}
