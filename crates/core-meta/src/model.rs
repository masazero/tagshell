use serde::{Deserialize, Serialize};
use std::path::Path;

/// Maximum embedded cover art size we will load into memory (16 MiB).
pub const MAX_COVER_ART_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MediaFormat {
    Mp3,
    Flac,
    M4a,
    Wav,
    Ogg,
    Opus,
    Ape,
    Wma,
    Mp4,
    Mkv,
    Webm,
    Avi,
    Unknown,
}

impl MediaFormat {
    pub fn from_extension(ext: &str) -> Self {
        match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "mp3" => Self::Mp3,
            "flac" => Self::Flac,
            "m4a" | "aac" | "m4b" => Self::M4a,
            "wav" | "wave" => Self::Wav,
            "ogg" | "oga" => Self::Ogg,
            "opus" => Self::Opus,
            "ape" => Self::Ape,
            "wma" | "asf" => Self::Wma,
            "mp4" | "m4v" | "mov" => Self::Mp4,
            "mkv" | "mka" => Self::Mkv,
            "webm" => Self::Webm,
            "avi" => Self::Avi,
            _ => Self::Unknown,
        }
    }

    pub fn from_path(path: &Path) -> Self {
        path.extension()
            .and_then(|e| e.to_str())
            .map(Self::from_extension)
            .unwrap_or(Self::Unknown)
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Mp3 => "MP3 Audio",
            Self::Flac => "FLAC Lossless Audio",
            Self::M4a => "MP4 / M4A Audio",
            Self::Wav => "WAV (RIFF WAVE)",
            Self::Ogg => "Ogg Vorbis",
            Self::Opus => "Opus Audio",
            Self::Ape => "Monkey's Audio (APE)",
            Self::Wma => "Windows Media Audio (WMA)",
            Self::Mp4 => "MP4 Video",
            Self::Mkv => "Matroska (MKV)",
            Self::Webm => "WebM Video",
            Self::Avi => "AVI (RIFF)",
            Self::Unknown => "Unknown Media",
        }
    }

    pub fn is_video_container(self) -> bool {
        matches!(self, Self::Mp4 | Self::Mkv | Self::Webm | Self::Avi)
    }

    pub fn is_writable(self) -> bool {
        matches!(
            self,
            Self::Mp3
                | Self::Flac
                | Self::M4a
                | Self::Wav
                | Self::Ogg
                | Self::Opus
                | Self::Ape
                | Self::Wma
                | Self::Mp4
        )
    }

    /// All supported file extensions (lowercase, without leading dot).
    pub fn all_extensions() -> &'static [&'static str] {
        &[
            "mp3", "flac", "m4a", "m4b", "wav", "ogg", "oga", "opus", "ape", "wma", "mp4", "m4v",
            "mkv", "mka", "webm", "avi",
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TagKind {
    Id3v1,
    Id3v2,
    Ape,
    VorbisComments,
    Mp4Ilst,
    RiffInfo,
    Asf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagVersionDetail {
    pub kind: TagKind,
    pub version_label: String,
    pub encoding_hint: Option<String>,
}

impl TagVersionDetail {
    pub fn display_text(&self) -> String {
        match &self.encoding_hint {
            Some(enc) if !enc.is_empty() => format!("{} ({enc})", self.version_label),
            _ => self.version_label.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Id3v2WriteVersion {
    /// ID3v2.3 with UTF-16 encoding — highest compatibility with Windows Explorer, DAPs, car stereos.
    #[default]
    V23Utf16,
    /// ID3v2.4 with UTF-8 encoding — modern standard, compact and native UTF-8.
    V24Utf8,
    /// Preserve whichever ID3v2 version is already present in the file (defaults to v2.3 if absent).
    Preserve,
}

impl Id3v2WriteVersion {
    pub fn label(self) -> &'static str {
        match self {
            Self::V23Utf16 => "ID3v2.3 (UTF-16・Windows/機器互換重視・推奨)",
            Self::V24Utf8 => "ID3v2.4 (UTF-8・最新規格)",
            Self::Preserve => "既存バージョンを維持 (新規時は v2.3)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WavInfoEncoding {
    #[default]
    Utf8,
    ShiftJis,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagFields {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<String>,
    pub track: Option<u32>,
    pub track_total: Option<u32>,
    pub disc: Option<u32>,
    pub disc_total: Option<u32>,
    pub genre: Option<String>,
    pub comment: Option<String>,
    pub composer: Option<String>,
    pub copyright: Option<String>,
    pub encoder: Option<String>,

    // Extended fields (v0.2.0)
    pub title_sort: Option<String>,
    pub artist_sort: Option<String>,
    pub album_sort: Option<String>,
    pub bpm: Option<String>,
    pub replay_gain: Option<String>,
    pub lyrics: Option<String>,

    /// Arbitrary custom tags (`TXXX`, Vorbis Comments, MP4 custom atoms) as `(Key, Value)`.
    pub custom_tags: Vec<(String, String)>,

    /// Short human-readable tag container labels (e.g. ["ID3v2.3 (UTF-16)", "ID3v1.1"]).
    pub tag_types: Vec<String>,

    /// Structured tag container & version metadata.
    pub tag_details: Vec<TagVersionDetail>,
}

impl TagFields {
    pub fn track_display(&self) -> String {
        match (self.track, self.track_total) {
            (Some(t), Some(tot)) if tot > 0 => format!("{t}/{tot}"),
            (Some(t), _) => t.to_string(),
            _ => String::new(),
        }
    }

    pub fn disc_display(&self) -> String {
        match (self.disc, self.disc_total) {
            (Some(d), Some(tot)) if tot > 0 => format!("{d}/{tot}"),
            (Some(d), _) => d.to_string(),
            _ => String::new(),
        }
    }

    pub fn format_custom_tags_text(&self) -> String {
        self.custom_tags
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("\r\n")
    }

    pub fn parse_custom_tags_text(text: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim().to_string();
                let val = v.trim().to_string();
                if !key.is_empty() {
                    out.push((key, val));
                }
            }
        }
        out
    }

    pub fn tag_versions_summary(&self) -> String {
        if !self.tag_details.is_empty() {
            self.tag_details
                .iter()
                .map(TagVersionDetail::display_text)
                .collect::<Vec<_>>()
                .join(", ")
        } else if !self.tag_types.is_empty() {
            self.tag_types.join(", ")
        } else {
            "タグなし".to_string()
        }
    }

    /// Parse strings like "3" or "3/12" into `(Option<u32>, Option<u32>)`.
    pub fn parse_number_pair(input: &str) -> (Option<u32>, Option<u32>) {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return (None, None);
        }
        if let Some((a, b)) = trimmed.split_once('/') {
            let num = a.trim().parse::<u32>().ok();
            let tot = b.trim().parse::<u32>().ok();
            (num, tot)
        } else {
            (trimmed.parse::<u32>().ok(), None)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioProperties {
    pub duration_ms: u64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
    pub bit_depth: Option<u8>,
    pub codec: String,
}

impl AudioProperties {
    pub fn format_duration(&self) -> String {
        format_duration_ms(self.duration_ms)
    }

    pub fn format_channels(&self) -> String {
        match self.channels {
            Some(1) => "Mono (1ch)".to_string(),
            Some(2) => "Stereo (2ch)".to_string(),
            Some(6) => "5.1 (6ch)".to_string(),
            Some(8) => "7.1 (8ch)".to_string(),
            Some(n) => format!("{n}ch"),
            None => "-".to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoProperties {
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    pub codec: String,
    pub duration_ms: u64,
    pub bitrate_kbps: Option<u32>,
}

impl VideoProperties {
    pub fn format_resolution(&self) -> String {
        if self.width > 0 && self.height > 0 {
            format!("{}x{}", self.width, self.height)
        } else {
            "-".to_string()
        }
    }

    pub fn format_fps(&self) -> String {
        match self.fps {
            Some(f) if f > 0.0 => format!("{f:.2} fps"),
            _ => "-".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverArt {
    pub mime_type: String,
    pub data: Vec<u8>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub description: Option<String>,
}

impl CoverArt {
    pub fn from_bytes(data: Vec<u8>, mime_hint: Option<&str>) -> Self {
        let mime_type = detect_image_mime(&data)
            .map(str::to_string)
            .or_else(|| mime_hint.map(str::to_string))
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let (width, height) = detect_image_dimensions(&data);
        Self {
            mime_type,
            data,
            width,
            height,
            description: None,
        }
    }

    pub fn summary(&self) -> String {
        let kb = self.data.len() as f64 / 1024.0;
        match (self.width, self.height) {
            (Some(w), Some(h)) => format!("{} ({w}x{h}, {kb:.1} KB)", self.mime_type),
            _ => format!("{} ({kb:.1} KB)", self.mime_type),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MediaMetadata {
    pub format: MediaFormat,
    pub tags: TagFields,
    pub audio: Option<AudioProperties>,
    pub video: Option<VideoProperties>,
    pub cover_art: Option<CoverArt>,
    pub writable: bool,
    pub file_size: u64,
}

impl MediaMetadata {
    pub fn duration_ms(&self) -> u64 {
        self.video
            .as_ref()
            .map(|v| v.duration_ms)
            .filter(|&d| d > 0)
            .or_else(|| self.audio.as_ref().map(|a| a.duration_ms))
            .unwrap_or(0)
    }

    /// Concise multi-line tooltip / InfoTip string (classic mp3infp spirit, Windows 11 upgraded).
    pub fn format_infotip(&self) -> String {
        let mut lines = Vec::new();
        if let Some(ref t) = self.tags.title {
            if !t.is_empty() {
                lines.push(format!("タイトル: {t}"));
            }
        }
        if let Some(ref a) = self.tags.artist {
            if !a.is_empty() {
                lines.push(format!("アーティスト: {a}"));
            }
        }
        if let Some(ref al) = self.tags.album {
            if !al.is_empty() {
                let mut line = format!("アルバム: {al}");
                if let Some(ref y) = self.tags.year {
                    if !y.is_empty() {
                        line.push_str(&format!(" ({y})"));
                    }
                }
                lines.push(line);
            }
        }
        let trk = self.tags.track_display();
        if !trk.is_empty() || self.tags.genre.is_some() {
            let mut parts = Vec::new();
            if !trk.is_empty() {
                parts.push(format!("トラック: {trk}"));
            }
            if let Some(ref g) = self.tags.genre {
                if !g.is_empty() {
                    parts.push(format!("ジャンル: {g}"));
                }
            }
            if !parts.is_empty() {
                lines.push(parts.join(" / "));
            }
        }
        if let Some(ref v) = self.video {
            let mut vline = format!("映像: {}", v.codec);
            if v.width > 0 && v.height > 0 {
                vline.push_str(&format!(" {}x{}", v.width, v.height));
            }
            if let Some(fps) = v.fps {
                if fps > 0.0 {
                    vline.push_str(&format!(" {fps:.2}fps"));
                }
            }
            lines.push(vline);
        }
        if let Some(ref a) = self.audio {
            let mut parts = Vec::new();
            if !a.codec.is_empty() {
                parts.push(a.codec.clone());
            }
            if let Some(br) = a.bitrate_kbps {
                parts.push(format!("{br} kbps"));
            }
            if let Some(sr) = a.sample_rate_hz {
                parts.push(format!("{sr} Hz"));
            }
            if let Some(bd) = a.bit_depth {
                parts.push(format!("{bd}-bit"));
            }
            if a.channels.is_some() {
                parts.push(a.format_channels());
            }
            if !parts.is_empty() {
                lines.push(format!("音声: {}", parts.join(" / ")));
            }
        }
        let dur = self.duration_ms();
        if dur > 0 {
            lines.push(format!("長さ: {}", format_duration_ms(dur)));
        }
        lines.push(format!("タグ: {}", self.tags.tag_versions_summary()));
        if let Some(ref art) = self.cover_art {
            lines.push(format!("ジャケット: {}", art.summary()));
        }
        lines.join("\r\n")
    }

    /// Detailed technical info string for display in property sheets and editor.
    pub fn format_technical_info(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!("形式: {}", self.format.display_name()));
        lines.push(format!("タグ: {}", self.tags.tag_versions_summary()));
        if self.file_size > 0 {
            lines.push(format!(
                "サイズ: {:.2} MB ({} bytes)",
                self.file_size as f64 / (1024.0 * 1024.0),
                self.file_size
            ));
        }
        let dur = self.duration_ms();
        if dur > 0 {
            lines.push(format!("再生時間: {}", format_duration_ms(dur)));
        }
        if let Some(ref v) = self.video {
            lines.push(format!(
                "映像: {} / {} / {}",
                v.codec,
                v.format_resolution(),
                v.format_fps()
            ));
            if let Some(br) = v.bitrate_kbps {
                lines.push(format!("総ビットレート: {br} kbps"));
            }
        }
        if let Some(ref a) = self.audio {
            let mut details = vec![a.codec.clone()];
            if let Some(br) = a.bitrate_kbps {
                details.push(format!("{br} kbps"));
            }
            if let Some(sr) = a.sample_rate_hz {
                details.push(format!("{sr} Hz"));
            }
            if let Some(bd) = a.bit_depth {
                details.push(format!("{bd}-bit"));
            }
            details.push(a.format_channels());
            lines.push(format!("音声: {}", details.join(" / ")));
        }
        if let Some(ref art) = self.cover_art {
            lines.push(format!("カバーアート: {}", art.summary()));
        }
        lines.join("\r\n")
    }
}

#[derive(Debug, Clone, Default)]
pub enum CoverArtPatch {
    #[default]
    Keep,
    Replace(CoverArt),
    Remove,
}

/// Patch describing tag changes. `None` means "leave untouched" (useful for batch editing);
/// `Some(None)` means "clear field"; `Some(Some(v))` means "set to v".
#[derive(Debug, Clone, Default)]
pub struct TagPatch {
    pub title: Option<Option<String>>,
    pub artist: Option<Option<String>>,
    pub album: Option<Option<String>>,
    pub album_artist: Option<Option<String>>,
    pub year: Option<Option<String>>,
    pub track: Option<Option<u32>>,
    pub track_total: Option<Option<u32>>,
    pub disc: Option<Option<u32>>,
    pub disc_total: Option<Option<u32>>,
    pub genre: Option<Option<String>>,
    pub comment: Option<Option<String>>,
    pub composer: Option<Option<String>>,
    pub copyright: Option<Option<String>>,

    // Extended fields (v0.2.0)
    pub title_sort: Option<Option<String>>,
    pub artist_sort: Option<Option<String>>,
    pub album_sort: Option<Option<String>>,
    pub bpm: Option<Option<String>>,
    pub replay_gain: Option<Option<String>>,
    pub lyrics: Option<Option<String>>,
    pub custom_tags: Option<Vec<(String, String)>>,

    pub cover_art: CoverArtPatch,
}

impl TagPatch {
    pub fn from_full_tags(tags: &TagFields, cover_art: CoverArtPatch) -> Self {
        fn norm(opt: &Option<String>) -> Option<Option<String>> {
            match opt {
                Some(s) if !s.is_empty() => Some(Some(s.clone())),
                _ => Some(None),
            }
        }
        Self {
            title: norm(&tags.title),
            artist: norm(&tags.artist),
            album: norm(&tags.album),
            album_artist: norm(&tags.album_artist),
            year: norm(&tags.year),
            track: Some(tags.track),
            track_total: Some(tags.track_total),
            disc: Some(tags.disc),
            disc_total: Some(tags.disc_total),
            genre: norm(&tags.genre),
            comment: norm(&tags.comment),
            composer: norm(&tags.composer),
            copyright: norm(&tags.copyright),
            title_sort: norm(&tags.title_sort),
            artist_sort: norm(&tags.artist_sort),
            album_sort: norm(&tags.album_sort),
            bpm: norm(&tags.bpm),
            replay_gain: norm(&tags.replay_gain),
            lyrics: norm(&tags.lyrics),
            custom_tags: None,
            cover_art,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.album.is_none()
            && self.album_artist.is_none()
            && self.year.is_none()
            && self.track.is_none()
            && self.track_total.is_none()
            && self.disc.is_none()
            && self.disc_total.is_none()
            && self.genre.is_none()
            && self.comment.is_none()
            && self.composer.is_none()
            && self.copyright.is_none()
            && self.title_sort.is_none()
            && self.artist_sort.is_none()
            && self.album_sort.is_none()
            && self.bpm.is_none()
            && self.replay_gain.is_none()
            && self.lyrics.is_none()
            && self.custom_tags.is_none()
            && matches!(self.cover_art, CoverArtPatch::Keep)
    }
}

#[derive(Debug, Clone)]
pub struct WriteOptions {
    /// Preserve file creation / access / last-write timestamps (classic mp3infp feature).
    pub preserve_timestamps: bool,
    /// For MP3 files, also mirror basic fields into ID3v1 if ID3v1 already exists.
    pub sync_id3v1: bool,
    /// Target ID3v2 version & text encoding for MP3 writes.
    pub id3v2_version: Id3v2WriteVersion,
    /// Text encoding for WAV RIFF INFO chunks.
    pub wav_info_encoding: WavInfoEncoding,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            preserve_timestamps: true,
            sync_id3v1: true,
            id3v2_version: Id3v2WriteVersion::V23Utf16,
            wav_info_encoding: WavInfoEncoding::Utf8,
        }
    }
}

pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

pub fn detect_image_mime(data: &[u8]) -> Option<&'static str> {
    if data.len() >= 3 && data[0] == 0xFF && data[1] == 0xD8 && data[2] == 0xFF {
        Some("image/jpeg")
    } else if data.len() >= 8 && &data[0..8] == b"\x89PNG\r\n\x1a\n" {
        Some("image/png")
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else if data.len() >= 6 && (&data[0..6] == b"GIF87a" || &data[0..6] == b"GIF89a") {
        Some("image/gif")
    } else if data.len() >= 2 && &data[0..2] == b"BM" {
        Some("image/bmp")
    } else {
        None
    }
}

/// Lightweight, zero-dependency image dimension parser for PNG / JPEG / GIF / BMP / WebP.
pub fn detect_image_dimensions(data: &[u8]) -> (Option<u32>, Option<u32>) {
    if data.len() >= 24 && &data[0..8] == b"\x89PNG\r\n\x1a\n" && &data[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        return (Some(w), Some(h));
    }
    if data.len() >= 10 && (&data[0..6] == b"GIF87a" || &data[0..6] == b"GIF89a") {
        let w = u16::from_le_bytes([data[6], data[7]]) as u32;
        let h = u16::from_le_bytes([data[8], data[9]]) as u32;
        return (Some(w), Some(h));
    }
    if data.len() >= 26 && &data[0..2] == b"BM" {
        let w = i32::from_le_bytes([data[18], data[19], data[20], data[21]]).unsigned_abs();
        let h = i32::from_le_bytes([data[22], data[23], data[24], data[25]]).unsigned_abs();
        return (Some(w), Some(h));
    }
    if data.len() >= 4 && data[0] == 0xFF && data[1] == 0xD8 {
        let mut i = 2usize;
        while i + 4 < data.len() {
            if data[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < data.len() && data[i] == 0xFF {
                i += 1;
            }
            if i >= data.len() {
                break;
            }
            let marker = data[i];
            i += 1;
            if marker == 0xD8 || marker == 0xD9 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
                continue;
            }
            if i + 2 > data.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > data.len() {
                break;
            }
            if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) && seg_len >= 7 {
                let h = u16::from_be_bytes([data[i + 3], data[i + 4]]) as u32;
                let w = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
                return (Some(w), Some(h));
            }
            i += seg_len;
        }
    }
    (None, None)
}
