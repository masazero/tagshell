use crate::model::{CoverArt, MediaMetadata, TagPatch, WriteOptions};
use std::path::{Path, PathBuf};

/// Represents the merged state of a single tag field across one or more files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchField {
    Empty,
    Same(String),
    Mixed,
}

impl BatchField {
    pub const MIXED_PLACEHOLDER: &'static str = "<複数の値>";

    pub fn display_value(&self) -> &str {
        match self {
            Self::Empty => "",
            Self::Same(s) => s.as_str(),
            Self::Mixed => Self::MIXED_PLACEHOLDER,
        }
    }

    pub fn merge<I: IntoIterator<Item = Option<String>>>(values: I) -> Self {
        let mut iter = values.into_iter().map(|o| o.unwrap_or_default());
        let Some(first) = iter.next() else {
            return Self::Empty;
        };
        for next in iter {
            if next != first {
                return Self::Mixed;
            }
        }
        if first.is_empty() {
            Self::Empty
        } else {
            Self::Same(first)
        }
    }
}

#[derive(Debug, Clone)]
pub struct BatchTagView {
    pub file_count: usize,
    pub writable_count: usize,
    pub title: BatchField,
    pub artist: BatchField,
    pub album: BatchField,
    pub album_artist: BatchField,
    pub year: BatchField,
    pub track: BatchField,
    pub disc: BatchField,
    pub genre: BatchField,
    pub comment: BatchField,
    pub composer: BatchField,
    pub copyright: BatchField,

    // Extended fields (v0.2.0)
    pub title_sort: BatchField,
    pub artist_sort: BatchField,
    pub album_sort: BatchField,
    pub bpm: BatchField,
    pub replay_gain: BatchField,
    pub lyrics: BatchField,
    pub custom_tags: BatchField,

    pub shared_cover_art: Option<CoverArt>,
    pub cover_art_mixed: bool,
}

impl BatchTagView {
    pub fn from_items(items: &[MediaMetadata]) -> Self {
        let file_count = items.len();
        let writable_count = items.iter().filter(|m| m.writable).count();

        let title = BatchField::merge(items.iter().map(|m| m.tags.title.clone()));
        let artist = BatchField::merge(items.iter().map(|m| m.tags.artist.clone()));
        let album = BatchField::merge(items.iter().map(|m| m.tags.album.clone()));
        let album_artist = BatchField::merge(items.iter().map(|m| m.tags.album_artist.clone()));
        let year = BatchField::merge(items.iter().map(|m| m.tags.year.clone()));
        let track = BatchField::merge(items.iter().map(|m| {
            let s = m.tags.track_display();
            if s.is_empty() { None } else { Some(s) }
        }));
        let disc = BatchField::merge(items.iter().map(|m| {
            let s = m.tags.disc_display();
            if s.is_empty() { None } else { Some(s) }
        }));
        let genre = BatchField::merge(items.iter().map(|m| m.tags.genre.clone()));
        let comment = BatchField::merge(items.iter().map(|m| m.tags.comment.clone()));
        let composer = BatchField::merge(items.iter().map(|m| m.tags.composer.clone()));
        let copyright = BatchField::merge(items.iter().map(|m| m.tags.copyright.clone()));

        let title_sort = BatchField::merge(items.iter().map(|m| m.tags.title_sort.clone()));
        let artist_sort = BatchField::merge(items.iter().map(|m| m.tags.artist_sort.clone()));
        let album_sort = BatchField::merge(items.iter().map(|m| m.tags.album_sort.clone()));
        let bpm = BatchField::merge(items.iter().map(|m| m.tags.bpm.clone()));
        let replay_gain = BatchField::merge(items.iter().map(|m| m.tags.replay_gain.clone()));
        let lyrics = BatchField::merge(items.iter().map(|m| m.tags.lyrics.clone()));
        let custom_tags = BatchField::merge(items.iter().map(|m| {
            let s = m.tags.format_custom_tags_text();
            if s.is_empty() { None } else { Some(s) }
        }));

        let first_art = items.first().and_then(|m| m.cover_art.as_ref());
        let cover_art_mixed = items.iter().skip(1).any(|m| {
            match (first_art, m.cover_art.as_ref()) {
                (None, None) => false,
                (Some(a), Some(b)) => a.data != b.data,
                _ => true,
            }
        });
        let shared_cover_art = if !cover_art_mixed {
            first_art.cloned()
        } else {
            None
        };

        Self {
            file_count,
            writable_count,
            title,
            artist,
            album,
            album_artist,
            year,
            track,
            disc,
            genre,
            comment,
            composer,
            copyright,
            title_sort,
            artist_sort,
            album_sort,
            bpm,
            replay_gain,
            lyrics,
            custom_tags,
            shared_cover_art,
            cover_art_mixed,
        }
    }
}

#[derive(Debug, Default)]
pub struct BatchWriteReport {
    pub succeeded: Vec<PathBuf>,
    pub skipped_readonly: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

/// Apply a `TagPatch` across multiple files, isolating failures per file so
/// one broken or read-only file never aborts the rest of the batch.
pub fn apply_batch_patch(
    paths: &[PathBuf],
    patch: &TagPatch,
    options: &WriteOptions,
) -> BatchWriteReport {
    let mut report = BatchWriteReport::default();
    for path in paths {
        let fmt = crate::MediaFormat::from_path(path);
        if !fmt.is_writable() {
            report.skipped_readonly.push(path.clone());
            continue;
        }
        match crate::write_metadata(path, patch, options) {
            Ok(()) => report.succeeded.push(path.clone()),
            Err(e) => report.failed.push((path.clone(), e.to_string())),
        }
    }
    report
}

/// Helper to convert a UI text box value into a `TagPatch` field update.
/// If the user left the `<複数の値>` placeholder untouched, returns `None` (no change).
pub fn field_patch_from_ui(original: &BatchField, edited: &str) -> Option<Option<String>> {
    if matches!(original, BatchField::Mixed) && edited == BatchField::MIXED_PLACEHOLDER {
        return None;
    }
    if original.display_value() == edited {
        return None;
    }
    if edited.is_empty() {
        Some(None)
    } else {
        Some(Some(edited.to_string()))
    }
}

pub fn load_batch(paths: &[PathBuf]) -> (Vec<(PathBuf, MediaMetadata)>, Vec<(PathBuf, String)>) {
    let mut loaded = Vec::new();
    let mut errors = Vec::new();
    for p in paths {
        match crate::read_metadata(p.as_path()) {
            Ok(m) => loaded.push((p.clone(), m)),
            Err(e) => errors.push((p.clone(), e.to_string())),
        }
    }
    (loaded, errors)
}

pub fn validate_path_exists(path: &Path) -> bool {
    path.is_file()
}
