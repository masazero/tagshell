pub mod audio;
pub mod batch;
pub mod config;
pub mod error;
pub mod filename_ops;
pub mod model;
pub mod mojibake;
pub mod timestamp;
pub mod updater;
pub mod video;
pub mod wma;

pub use audio::{copy_id3v1_to_id3v2, copy_id3v2_to_id3v1, remove_tag_container};
pub use batch::{apply_batch_patch, BatchField, BatchTagView, BatchWriteReport};
pub use config::{AppConfig, HoverPopupMode, ThemeMode};
pub use error::{MetaError, Result};
pub use filename_ops::{
    auto_number_tracks, extract_tags_from_filename, format_filename_from_tags,
    rename_file_from_tags, sanitize_windows_filename,
};
pub use model::{
    AudioProperties, CoverArt, CoverArtPatch, Id3v2WriteVersion, MediaFormat, MediaMetadata,
    TagFields, TagKind, TagPatch, TagVersionDetail, VideoProperties, WavInfoEncoding, WriteOptions,
};
pub use mojibake::{repair_shift_jis_mojibake, repair_tag_fields};
pub use updater::{
    is_newer_version, is_trusted_github_url, parse_github_release_json, parse_semver, ReleaseInfo,
};

use std::io::{Read, Seek};
use std::path::Path;

/// Read metadata (tags, audio/video technical properties, cover art) from a media file path.
pub fn read_metadata(path: &Path) -> Result<MediaMetadata> {
    let format = MediaFormat::from_path(path);
    let file_size = std::fs::metadata(path)?.len();

    match format {
        MediaFormat::Wma => wma::read_wma_file(path),
        MediaFormat::Mkv => {
            let f = std::fs::File::open(path)?;
            video::read_mkv_video(f, file_size, false)
        }
        MediaFormat::Webm => {
            let f = std::fs::File::open(path)?;
            video::read_mkv_video(f, file_size, true)
        }
        MediaFormat::Avi => {
            let f = std::fs::File::open(path)?;
            video::read_avi_video(f, file_size)
        }
        MediaFormat::Mp4 => {
            let f = std::fs::File::open(path)?;
            let mut meta = video::read_mp4_video(f, file_size)?;
            if let Ok(a_meta) = audio::read_audio_file(path, MediaFormat::Mp4) {
                if meta.tags.title.is_none() {
                    meta.tags = a_meta.tags;
                }
                if meta.cover_art.is_none() {
                    meta.cover_art = a_meta.cover_art;
                }
                if meta.audio.is_none() {
                    meta.audio = a_meta.audio;
                }
            }
            Ok(meta)
        }
        MediaFormat::Mp3
        | MediaFormat::Flac
        | MediaFormat::M4a
        | MediaFormat::Wav
        | MediaFormat::Ogg
        | MediaFormat::Opus
        | MediaFormat::Ape => audio::read_audio_file(path, format),
        MediaFormat::Unknown => audio::read_audio_file(path, MediaFormat::Unknown),
    }
}

/// Read metadata from an arbitrary `Read + Seek` stream (used by Windows `IInitializeWithStream`
/// inside sandboxed Property Handler / Thumbnail Provider processes).
pub fn read_metadata_from_reader<R: Read + Seek>(
    mut reader: R,
    format_hint: MediaFormat,
    file_size: u64,
) -> Result<MediaMetadata> {
    match format_hint {
        MediaFormat::Wma => wma::read_wma_reader(reader, file_size),
        MediaFormat::Mkv => video::read_mkv_video(reader, file_size, false),
        MediaFormat::Webm => video::read_mkv_video(reader, file_size, true),
        MediaFormat::Avi => video::read_avi_video(reader, file_size),
        MediaFormat::Mp4 => video::read_mp4_video(reader, file_size),
        MediaFormat::Mp3
        | MediaFormat::Flac
        | MediaFormat::M4a
        | MediaFormat::Wav
        | MediaFormat::Ogg
        | MediaFormat::Opus
        | MediaFormat::Ape
        | MediaFormat::Unknown => {
            reader.seek(std::io::SeekFrom::Start(0))?;
            audio::read_audio_reader(reader, format_hint, file_size)
        }
    }
}

/// Write tag changes to a media file, honoring `WriteOptions` (including timestamp preservation).
pub fn write_metadata(path: &Path, patch: &TagPatch, options: &WriteOptions) -> Result<()> {
    let format = MediaFormat::from_path(path);
    if !format.is_writable() {
        return Err(MetaError::ReadOnlyFormat(format.display_name().to_string()));
    }
    match format {
        MediaFormat::Wma => wma::write_wma_tags(path, patch, options),
        _ => audio::write_audio_tags(path, patch, options),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    fn create_minimal_wav() -> NamedTempFile {
        let mut tmp = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        let data_len: u32 = 88200;
        let riff_size: u32 = 36 + data_len;
        tmp.write_all(b"RIFF").unwrap();
        tmp.write_all(&riff_size.to_le_bytes()).unwrap();
        tmp.write_all(b"WAVE").unwrap();
        tmp.write_all(b"fmt ").unwrap();
        tmp.write_all(&16u32.to_le_bytes()).unwrap();
        tmp.write_all(&1u16.to_le_bytes()).unwrap();
        tmp.write_all(&1u16.to_le_bytes()).unwrap();
        tmp.write_all(&44100u32.to_le_bytes()).unwrap();
        tmp.write_all(&88200u32.to_le_bytes()).unwrap();
        tmp.write_all(&2u16.to_le_bytes()).unwrap();
        tmp.write_all(&16u16.to_le_bytes()).unwrap();
        tmp.write_all(b"data").unwrap();
        tmp.write_all(&data_len.to_le_bytes()).unwrap();
        tmp.write_all(&vec![0u8; data_len as usize]).unwrap();
        tmp.flush().unwrap();
        tmp
    }

    fn set_test_mtime(path: &Path, unix_secs: u64) -> std::time::SystemTime {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(unix_secs);
        let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        let times = std::fs::FileTimes::new().set_accessed(t).set_modified(t);
        f.set_times(times).unwrap();
        t
    }

    #[test]
    fn wav_tag_roundtrip_preserves_timestamps() {
        let tmp = create_minimal_wav();
        let path = tmp.path();
        let old_time = set_test_mtime(path, 1_577_836_800);

        let patch = TagPatch {
            title: Some(Some("日本語タイトルテスト".into())),
            artist: Some(Some("TagShell Artist".into())),
            album: Some(Some("Windows 11 Album".into())),
            year: Some(Some("2026".into())),
            genre: Some(Some("Electronic".into())),
            comment: Some(Some("mp3infp successor".into())),
            ..Default::default()
        };

        write_metadata(path, &patch, &WriteOptions::default()).unwrap();

        let after_mtime = std::fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(after_mtime, old_time);

        let read_back = read_metadata(path).unwrap();
        assert_eq!(read_back.format, MediaFormat::Wav);
        assert_eq!(read_back.tags.title.as_deref(), Some("日本語タイトルテスト"));
        assert_eq!(read_back.tags.artist.as_deref(), Some("TagShell Artist"));
        assert_eq!(read_back.tags.album.as_deref(), Some("Windows 11 Album"));
        assert_eq!(read_back.audio.as_ref().unwrap().sample_rate_hz, Some(44100));
    }

    #[test]
    fn wma_header_roundtrip_with_timestamps() {
        let mut tmp = tempfile::Builder::new().suffix(".wma").tempfile().unwrap();
        let guid_header: [u8; 16] = [
            0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62,
            0xCE, 0x6C,
        ];
        let guid_data: [u8; 16] = [
            0x36, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62,
            0xCE, 0x6C,
        ];
        tmp.write_all(&guid_header).unwrap();
        tmp.write_all(&30u64.to_le_bytes()).unwrap();
        tmp.write_all(&0u32.to_le_bytes()).unwrap();
        tmp.write_all(&[0x01, 0x02]).unwrap();
        tmp.write_all(&guid_data).unwrap();
        tmp.write_all(&50u64.to_le_bytes()).unwrap();
        tmp.write_all(&[0u8; 26]).unwrap();
        tmp.flush().unwrap();

        let path = tmp.path();
        let old_time = set_test_mtime(path, 1_600_000_000);

        let patch = TagPatch {
            title: Some(Some("WMAテスト曲".into())),
            artist: Some(Some("テストアーティスト".into())),
            album: Some(Some("WMAアルバム".into())),
            track: Some(Some(3)),
            track_total: Some(Some(10)),
            year: Some(Some("2026".into())),
            ..Default::default()
        };
        write_metadata(path, &patch, &WriteOptions::default()).unwrap();

        let after_mtime = std::fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(after_mtime, old_time);

        let meta = read_metadata(path).unwrap();
        assert_eq!(meta.format, MediaFormat::Wma);
        assert_eq!(meta.tags.title.as_deref(), Some("WMAテスト曲"));
        assert_eq!(meta.tags.track, Some(3));
        assert_eq!(meta.tags.track_total, Some(10));
    }

    #[test]
    fn mojibake_repairs_latin1_and_cp1252_garbled_shift_jis() {
        // Encode "テスト曲名" as Shift_JIS, then misinterpret raw bytes as ISO-8859-1
        let (sjis_bytes, _, _) = encoding_rs::SHIFT_JIS.encode("テスト曲名");
        let garbled_latin1: String = sjis_bytes.iter().map(|&b| b as char).collect();
        assert_eq!(
            repair_shift_jis_mojibake(&garbled_latin1).as_deref(),
            Some("テスト曲名")
        );

        // Already valid Japanese must NEVER be altered
        assert_eq!(repair_shift_jis_mojibake("テスト曲名"), None);
        // Valid Western accented text (Café) must NEVER be altered
        assert_eq!(repair_shift_jis_mojibake("Café"), None);
        // Pure ASCII must NEVER be altered
        assert_eq!(repair_shift_jis_mojibake("Hello World"), None);
    }

    #[test]
    fn filename_tag_extraction_and_formatting() {
        let patch = extract_tags_from_filename(
            "03 - Yonezu Kenshi - Lemon",
            "%track% - %artist% - %title%",
        );
        assert_eq!(patch.track, Some(Some(3)));
        assert_eq!(patch.artist, Some(Some("Yonezu Kenshi".into())));
        assert_eq!(patch.title, Some(Some("Lemon".into())));

        let tags = TagFields {
            track: Some(5),
            artist: Some("A/B:Test".into()),
            title: Some("Song?".into()),
            ..Default::default()
        };
        let formatted = format_filename_from_tags(&tags, "%track% - %artist% - %title%");
        assert_eq!(formatted, "05 - A／B：Test - Song？");
    }

    #[test]
    fn batch_view_merges_same_and_mixed_fields() {
        let mut m1 = MediaMetadata {
            format: MediaFormat::Mp3,
            tags: TagFields {
                title: Some("Track 1".into()),
                artist: Some("Shared Artist".into()),
                album: Some("Shared Album".into()),
                artist_sort: Some("シエアード".into()),
                ..Default::default()
            },
            audio: None,
            video: None,
            cover_art: None,
            writable: true,
            file_size: 100,
        };
        let m2 = MediaMetadata {
            tags: TagFields {
                title: Some("Track 2".into()),
                artist: Some("Shared Artist".into()),
                album: Some("Shared Album".into()),
                artist_sort: Some("シエアード".into()),
                ..Default::default()
            },
            ..m1.clone()
        };
        m1.tags.year = Some("2026".into());

        let view = BatchTagView::from_items(&[m1, m2]);
        assert_eq!(view.title, BatchField::Mixed);
        assert_eq!(view.artist, BatchField::Same("Shared Artist".into()));
        assert_eq!(view.artist_sort, BatchField::Same("シエアード".into()));
        assert_eq!(view.year, BatchField::Mixed);
    }

    #[test]
    fn image_dimension_detection_png() {
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&16u32.to_be_bytes());
        png.extend_from_slice(&32u32.to_be_bytes());
        let art = CoverArt::from_bytes(png, None);
        assert_eq!(art.mime_type, "image/png");
        assert_eq!(art.width, Some(16));
        assert_eq!(art.height, Some(32));
    }

    #[test]
    fn config_roundtrip_v02() {
        let tmp = NamedTempFile::new().unwrap();
        let mut cfg = AppConfig::default();
        cfg.preserve_timestamps = false;
        cfg.id3v2_version = Id3v2WriteVersion::V24Utf8;
        cfg.hover_popup_mode = HoverPopupMode::HoldShift;
        cfg.cover_art_max_edge = 800;
        cfg.save_to(tmp.path()).unwrap();

        let loaded = AppConfig::load_from(tmp.path()).unwrap();
        assert!(!loaded.preserve_timestamps);
        assert_eq!(loaded.id3v2_version, Id3v2WriteVersion::V24Utf8);
        assert_eq!(loaded.hover_popup_mode, HoverPopupMode::HoldShift);
        assert_eq!(loaded.cover_art_max_edge, 800);
    }

    #[test]
    fn avi_and_mkv_video_parsers() {
        // Minimal AVI
        let mut avih = vec![0u8; 56];
        avih[0..4].copy_from_slice(&33333u32.to_le_bytes());
        avih[16..20].copy_from_slice(&300u32.to_le_bytes());
        avih[32..36].copy_from_slice(&1920u32.to_le_bytes());
        avih[36..40].copy_from_slice(&1080u32.to_le_bytes());
        let mut hdrl = Vec::new();
        hdrl.extend_from_slice(b"hdrl");
        hdrl.extend_from_slice(b"avih");
        hdrl.extend_from_slice(&(avih.len() as u32).to_le_bytes());
        hdrl.extend_from_slice(&avih);
        let mut body = Vec::new();
        body.extend_from_slice(b"AVI ");
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&(hdrl.len() as u32).to_le_bytes());
        body.extend_from_slice(&hdrl);
        let mut avi = Vec::new();
        avi.extend_from_slice(b"RIFF");
        avi.extend_from_slice(&(body.len() as u32).to_le_bytes());
        avi.extend_from_slice(&body);
        let size = avi.len() as u64;
        let meta = read_metadata_from_reader(std::io::Cursor::new(avi), MediaFormat::Avi, size).unwrap();
        assert_eq!(meta.video.unwrap().width, 1920);
    }

    #[test]
    fn updater_semver_and_release_json_parsing() {
        assert!(is_newer_version("0.2.0", "v0.3.0"));
        assert!(is_newer_version("0.2.0", "v0.10.0"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));

        assert!(is_trusted_github_url("https://github.com/masazero/tagshell/releases/download/v0.3.0/TagShell-Setup-v0.3.0-x64.exe"));
        assert!(!is_trusted_github_url("http://github.com/foo"));
        assert!(!is_trusted_github_url("https://evil.example.com/setup.exe"));

        let sample = r#"{
            "tag_name": "v0.3.0",
            "name": "TagShell v0.3.0",
            "html_url": "https://github.com/masazero/tagshell/releases/tag/v0.3.0",
            "body": "Added built-in auto-updater",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "TagShell-x64.zip",
                    "browser_download_url": "https://github.com/masazero/tagshell/releases/download/v0.3.0/TagShell-x64.zip"
                },
                {
                    "name": "TagShell-Setup-v0.3.0-x64.exe",
                    "browser_download_url": "https://github.com/masazero/tagshell/releases/download/v0.3.0/TagShell-Setup-v0.3.0-x64.exe"
                },
                {
                    "name": "TagShell-arm64.zip",
                    "browser_download_url": "https://github.com/masazero/tagshell/releases/download/v0.3.0/TagShell-arm64.zip"
                }
            ]
        }"#;

        let x64 = parse_github_release_json(sample, "x64").unwrap();
        assert_eq!(x64.tag_name, "v0.3.0");
        assert_eq!(x64.installer_name.as_deref(), Some("TagShell-Setup-v0.3.0-x64.exe"));

        let arm64 = parse_github_release_json(sample, "arm64").unwrap();
        assert_eq!(arm64.installer_name.as_deref(), Some("TagShell-arm64.zip"));
    }
}
