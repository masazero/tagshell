pub mod audio;
pub mod batch;
pub mod config;
pub mod error;
pub mod model;
pub mod timestamp;
pub mod video;
pub mod wma;

pub use batch::{apply_batch_patch, BatchField, BatchTagView, BatchWriteReport};
pub use config::{AppConfig, ThemeMode};
pub use error::{MetaError, Result};
pub use model::{
    AudioProperties, CoverArt, CoverArtPatch, MediaFormat, MediaMetadata, TagFields, TagPatch,
    VideoProperties, WriteOptions,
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
            // Enrich with lofty tags/audio if available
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
        MediaFormat::Unknown => {
            // Best-effort probe via lofty
            audio::read_audio_file(path, MediaFormat::Unknown)
        }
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

    /// Build a minimal valid WAV file (1 second of 44.1kHz 16-bit mono PCM silence) for real tag roundtrip tests.
    fn create_minimal_wav() -> NamedTempFile {
        let mut tmp = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        let data_len: u32 = 88200; // 1 sec @ 44100 Hz * 2 bytes
        let riff_size: u32 = 36 + data_len;
        tmp.write_all(b"RIFF").unwrap();
        tmp.write_all(&riff_size.to_le_bytes()).unwrap();
        tmp.write_all(b"WAVE").unwrap();
        tmp.write_all(b"fmt ").unwrap();
        tmp.write_all(&16u32.to_le_bytes()).unwrap();
        tmp.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
        tmp.write_all(&1u16.to_le_bytes()).unwrap(); // mono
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

        // Set a known old timestamp (2020-01-01 00:00:00 UTC)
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

        write_metadata(
            path,
            &patch,
            &WriteOptions {
                preserve_timestamps: true,
                sync_id3v1: true,
            },
        )
        .unwrap();

        // Verify timestamp was preserved
        let after_mtime = std::fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(after_mtime, old_time);

        // Verify tags were written and readable back
        let read_back = read_metadata(path).unwrap();
        assert_eq!(read_back.format, MediaFormat::Wav);
        assert_eq!(read_back.tags.title.as_deref(), Some("日本語タイトルテスト"));
        assert_eq!(read_back.tags.artist.as_deref(), Some("TagShell Artist"));
        assert_eq!(read_back.tags.album.as_deref(), Some("Windows 11 Album"));
        assert_eq!(read_back.audio.as_ref().unwrap().sample_rate_hz, Some(44100));
    }

    #[test]
    fn wma_header_roundtrip_with_timestamps() {
        // Build a minimal valid ASF/WMA container (Header Object + empty Data Object)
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
        tmp.write_all(&30u64.to_le_bytes()).unwrap(); // header size
        tmp.write_all(&0u32.to_le_bytes()).unwrap(); // 0 children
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
        assert_eq!(meta.tags.artist.as_deref(), Some("テストアーティスト"));
        assert_eq!(meta.tags.album.as_deref(), Some("WMAアルバム"));
        assert_eq!(meta.tags.track, Some(3));
        assert_eq!(meta.tags.track_total, Some(10));
    }

    #[test]
    fn batch_view_merges_same_and_mixed_fields() {
        let mut m1 = MediaMetadata {
            format: MediaFormat::Mp3,
            tags: TagFields {
                title: Some("Track 1".into()),
                artist: Some("Shared Artist".into()),
                album: Some("Shared Album".into()),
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
                ..Default::default()
            },
            ..m1.clone()
        };
        m1.tags.year = Some("2026".into());

        let view = BatchTagView::from_items(&[m1, m2]);
        assert_eq!(view.title, BatchField::Mixed);
        assert_eq!(view.artist, BatchField::Same("Shared Artist".into()));
        assert_eq!(view.album, BatchField::Same("Shared Album".into()));
        assert_eq!(view.year, BatchField::Mixed);
        assert!(batch::field_patch_from_ui(&view.title, BatchField::MIXED_PLACEHOLDER).is_none());
        assert_eq!(
            batch::field_patch_from_ui(&view.title, "New Title"),
            Some(Some("New Title".into()))
        );
    }

    #[test]
    fn image_dimension_detection_png() {
        // Minimal 16x32 PNG header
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
    fn config_roundtrip() {
        let tmp = NamedTempFile::new().unwrap();
        let mut cfg = AppConfig::default();
        cfg.preserve_timestamps = false;
        cfg.theme = ThemeMode::Dark;
        cfg.save_to(tmp.path()).unwrap();

        let loaded = AppConfig::load_from(tmp.path()).unwrap();
        assert!(!loaded.preserve_timestamps);
        assert_eq!(loaded.theme, ThemeMode::Dark);
    }

    #[test]
    fn avi_video_metadata_and_riff_info_parsing() {
        // Synthesize minimal RIFF AVI with avih + LIST INFO
        let mut avih = vec![0u8; 56];
        avih[0..4].copy_from_slice(&33333u32.to_le_bytes()); // ~30 fps
        avih[16..20].copy_from_slice(&300u32.to_le_bytes()); // 300 frames -> ~10s
        avih[32..36].copy_from_slice(&1920u32.to_le_bytes());
        avih[36..40].copy_from_slice(&1080u32.to_le_bytes());

        let mut hdrl = Vec::new();
        hdrl.extend_from_slice(b"hdrl");
        hdrl.extend_from_slice(b"avih");
        hdrl.extend_from_slice(&(avih.len() as u32).to_le_bytes());
        hdrl.extend_from_slice(&avih);

        let title_bytes = b"Sample AVI Clip\0";
        let mut info = Vec::new();
        info.extend_from_slice(b"INFO");
        info.extend_from_slice(b"INAM");
        info.extend_from_slice(&(title_bytes.len() as u32).to_le_bytes());
        info.extend_from_slice(title_bytes);

        let mut body = Vec::new();
        body.extend_from_slice(b"AVI ");
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&(hdrl.len() as u32).to_le_bytes());
        body.extend_from_slice(&hdrl);
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&(info.len() as u32).to_le_bytes());
        body.extend_from_slice(&info);

        let mut avi = Vec::new();
        avi.extend_from_slice(b"RIFF");
        avi.extend_from_slice(&(body.len() as u32).to_le_bytes());
        avi.extend_from_slice(&body);

        let size = avi.len() as u64;
        let meta = read_metadata_from_reader(std::io::Cursor::new(avi), MediaFormat::Avi, size)
            .unwrap();
        assert_eq!(meta.format, MediaFormat::Avi);
        assert_eq!(meta.tags.title.as_deref(), Some("Sample AVI Clip"));
        let v = meta.video.unwrap();
        assert_eq!(v.width, 1920);
        assert_eq!(v.height, 1080);
        assert!(v.fps.unwrap() > 29.0 && v.fps.unwrap() < 31.0);
        assert!(!meta.writable);
    }

    #[test]
    fn mkv_ebml_header_and_tracks_parsing() {
        // Synthesize minimal EBML + Segment (Info + Tracks)
        fn el(id: &[u8], data: &[u8]) -> Vec<u8> {
            assert!(data.len() < 127);
            let mut v = Vec::new();
            v.extend_from_slice(id);
            v.push(0x80 | (data.len() as u8));
            v.extend_from_slice(data);
            v
        }
        let ebml_hdr = el(&[0x1A, 0x45, 0xDF, 0xA3], &[]);
        let mut info_body = Vec::new();
        info_body.extend_from_slice(&el(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()));
        info_body.extend_from_slice(&el(&[0x44, 0x89], &12000.0f32.to_be_bytes())); // 12s
        info_body.extend_from_slice(&el(&[0x7B, 0xA9], b"MKV Demo"));
        let info_el = el(&[0x15, 0x49, 0xA9, 0x66], &info_body);

        let mut vid_body = Vec::new();
        vid_body.extend_from_slice(&el(&[0xB0], &2560u16.to_be_bytes()));
        vid_body.extend_from_slice(&el(&[0xBA], &1440u16.to_be_bytes()));
        let mut track_entry = Vec::new();
        track_entry.extend_from_slice(&el(&[0x83], &[1])); // video
        track_entry.extend_from_slice(&el(&[0x86], b"V_AV1"));
        track_entry.extend_from_slice(&el(&[0xE0], &vid_body));
        let tracks_el = el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &track_entry));

        let mut seg_body = Vec::new();
        seg_body.extend_from_slice(&info_el);
        seg_body.extend_from_slice(&tracks_el);
        let seg_el = el(&[0x18, 0x53, 0x80, 0x67], &seg_body);

        let mut mkv = Vec::new();
        mkv.extend_from_slice(&ebml_hdr);
        mkv.extend_from_slice(&seg_el);
        let size = mkv.len() as u64;

        let meta = read_metadata_from_reader(std::io::Cursor::new(mkv), MediaFormat::Mkv, size)
            .unwrap();
        assert_eq!(meta.format, MediaFormat::Mkv);
        assert_eq!(meta.tags.title.as_deref(), Some("MKV Demo"));
        let v = meta.video.unwrap();
        assert_eq!(v.codec, "AV1");
        assert_eq!(v.width, 2560);
        assert_eq!(v.height, 1440);
        assert_eq!(v.duration_ms, 12000);
    }
}
