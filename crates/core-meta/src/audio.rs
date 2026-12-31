use crate::error::{MetaError, Result};
use crate::model::{
    AudioProperties, CoverArt, CoverArtPatch, Id3v2WriteVersion, MediaFormat, MediaMetadata,
    TagFields, TagKind, TagPatch, TagVersionDetail, WriteOptions, MAX_COVER_ART_BYTES,
};
use crate::timestamp::FileTimestamps;
use lofty::config::{ParseOptions, WriteOptions as LoftyWriteOptions};
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, ItemValue, Tag, TagItem, TagType};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub fn read_audio_file(path: &Path, format_hint: MediaFormat) -> Result<MediaMetadata> {
    let file_size = std::fs::metadata(path)?.len();
    let id3v2_header_ver = detect_id3v2_header_version_from_file(path);
    let parse_opts = ParseOptions::new().max_junk_bytes(64 * 1024);
    let tagged = Probe::open(path)
        .map_err(|e| MetaError::TagLib(e.to_string()))?
        .options(parse_opts)
        .guess_file_type()
        .map_err(|e| MetaError::InvalidFormat(e.to_string()))?
        .read()
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    Ok(extract_from_tagged_file(
        &tagged,
        format_hint,
        file_size,
        id3v2_header_ver,
    ))
}

pub fn read_audio_reader<R: Read + Seek>(
    mut reader: R,
    format_hint: MediaFormat,
    file_size: u64,
) -> Result<MediaMetadata> {
    let id3v2_header_ver = detect_id3v2_header_version(&mut reader);
    let _ = reader.seek(SeekFrom::Start(0));

    let parse_opts = ParseOptions::new().max_junk_bytes(64 * 1024);
    let mut probe =
        Probe::with_file_type(reader, format_to_lofty_type(format_hint)).options(parse_opts);
    if matches!(format_hint, MediaFormat::Unknown) {
        probe = probe
            .guess_file_type()
            .map_err(|e| MetaError::InvalidFormat(e.to_string()))?;
    }
    let tagged = probe
        .read()
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    Ok(extract_from_tagged_file(
        &tagged,
        format_hint,
        file_size,
        id3v2_header_ver,
    ))
}

/// Inspect raw leading 10 bytes for exact ID3v2 major/minor version (2.2 / 2.3 / 2.4).
fn detect_id3v2_header_version<R: Read + Seek>(reader: &mut R) -> Option<(u8, u8)> {
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut hdr = [0u8; 10];
    reader.read_exact(&mut hdr).ok()?;
    if &hdr[0..3] == b"ID3" && hdr[3] != 0xFF && hdr[4] != 0xFF {
        Some((hdr[3], hdr[4]))
    } else {
        None
    }
}

fn detect_id3v2_header_version_from_file(path: &Path) -> Option<(u8, u8)> {
    let mut f = std::fs::File::open(path).ok()?;
    detect_id3v2_header_version(&mut f)
}

fn format_to_lofty_type(fmt: MediaFormat) -> FileType {
    match fmt {
        MediaFormat::Mp3 => FileType::Mpeg,
        MediaFormat::Flac => FileType::Flac,
        MediaFormat::M4a | MediaFormat::Mp4 => FileType::Mp4,
        MediaFormat::Wav => FileType::Wav,
        MediaFormat::Ogg => FileType::Vorbis,
        MediaFormat::Opus => FileType::Opus,
        MediaFormat::Ape => FileType::Ape,
        _ => FileType::Mpeg,
    }
}

fn lofty_type_to_format(ft: FileType, hint: MediaFormat) -> MediaFormat {
    match ft {
        FileType::Mpeg => MediaFormat::Mp3,
        FileType::Flac => MediaFormat::Flac,
        FileType::Mp4 => {
            if hint == MediaFormat::Mp4 {
                MediaFormat::Mp4
            } else {
                MediaFormat::M4a
            }
        }
        FileType::Wav => MediaFormat::Wav,
        FileType::Vorbis => MediaFormat::Ogg,
        FileType::Opus => MediaFormat::Opus,
        FileType::Ape => MediaFormat::Ape,
        _ => hint,
    }
}

fn codec_name_for_file_type(ft: FileType) -> &'static str {
    match ft {
        FileType::Mpeg => "MPEG Audio (MP3)",
        FileType::Flac => "FLAC",
        FileType::Mp4 => "AAC / ALAC (MP4)",
        FileType::Wav => "PCM (WAV)",
        FileType::Vorbis => "Ogg Vorbis",
        FileType::Opus => "Opus",
        FileType::Ape => "Monkey's Audio (APE)",
        FileType::Aiff => "AIFF",
        FileType::WavPack => "WavPack",
        _ => "Audio",
    }
}

fn build_tag_detail(tt: TagType, id3v2_ver: Option<(u8, u8)>) -> TagVersionDetail {
    match tt {
        TagType::Id3v1 => TagVersionDetail {
            kind: TagKind::Id3v1,
            version_label: "ID3v1 / v1.1".to_string(),
            encoding_hint: Some("ASCII / Legacy".to_string()),
        },
        TagType::Id3v2 => {
            let (label, enc) = match id3v2_ver {
                Some((2, _)) => ("ID3v2.2", "ISO-8859-1 / UCS-2"),
                Some((3, _)) => ("ID3v2.3", "UTF-16 / Latin-1"),
                Some((4, _)) => ("ID3v2.4", "UTF-8"),
                _ => ("ID3v2", "Unicode"),
            };
            TagVersionDetail {
                kind: TagKind::Id3v2,
                version_label: label.to_string(),
                encoding_hint: Some(enc.to_string()),
            }
        }
        TagType::Ape => TagVersionDetail {
            kind: TagKind::Ape,
            version_label: "APEv2".to_string(),
            encoding_hint: Some("UTF-8".to_string()),
        },
        TagType::VorbisComments => TagVersionDetail {
            kind: TagKind::VorbisComments,
            version_label: "Vorbis Comments".to_string(),
            encoding_hint: Some("UTF-8".to_string()),
        },
        TagType::Mp4Ilst => TagVersionDetail {
            kind: TagKind::Mp4Ilst,
            version_label: "MP4 iTunes (ilst)".to_string(),
            encoding_hint: Some("UTF-8".to_string()),
        },
        TagType::RiffInfo => TagVersionDetail {
            kind: TagKind::RiffInfo,
            version_label: "RIFF INFO".to_string(),
            encoding_hint: Some("UTF-8 / CP932".to_string()),
        },
        _ => TagVersionDetail {
            kind: TagKind::Id3v2,
            version_label: format!("{tt:?}"),
            encoding_hint: None,
        },
    }
}

fn extract_from_tagged_file(
    tagged: &TaggedFile,
    format_hint: MediaFormat,
    file_size: u64,
    id3v2_header_ver: Option<(u8, u8)>,
) -> MediaMetadata {
    let format = lofty_type_to_format(tagged.file_type(), format_hint);
    let props = tagged.properties();

    let audio = AudioProperties {
        duration_ms: props.duration().as_millis() as u64,
        bitrate_kbps: props.audio_bitrate().or_else(|| props.overall_bitrate()),
        sample_rate_hz: props.sample_rate(),
        channels: props.channels(),
        bit_depth: props.bit_depth(),
        codec: codec_name_for_file_type(tagged.file_type()).to_string(),
    };

    let mut tags = TagFields::default();
    for t in tagged.tags() {
        let detail = build_tag_detail(t.tag_type(), id3v2_header_ver);
        let disp = detail.display_text();
        if !tags.tag_types.contains(&disp) {
            tags.tag_types.push(disp);
            tags.tag_details.push(detail);
        }
    }

    let mut cover_art: Option<CoverArt> = None;

    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        populate_tag_fields(tag, &mut tags);
        cover_art = extract_best_cover_art(tag);
    }

    // Fallback: if primary tag lacks cover art or core fields, inspect secondary tags.
    for tag in tagged.tags() {
        if tags.title.is_none() {
            tags.title = tag.title().map(|s| s.into_owned());
        }
        if tags.artist.is_none() {
            tags.artist = tag.artist().map(|s| s.into_owned());
        }
        if tags.album.is_none() {
            tags.album = tag.album().map(|s| s.into_owned());
        }
        if cover_art.is_none() {
            cover_art = extract_best_cover_art(tag);
        }
    }

    MediaMetadata {
        format,
        tags,
        audio: Some(audio),
        video: None,
        cover_art,
        writable: format.is_writable(),
        file_size,
    }
}

fn populate_tag_fields(tag: &Tag, out: &mut TagFields) {
    out.title = tag.title().map(|s| s.into_owned());
    out.artist = tag.artist().map(|s| s.into_owned());
    out.album = tag.album().map(|s| s.into_owned());
    out.album_artist = tag.get_string(&ItemKey::AlbumArtist).map(str::to_string);
    out.year = tag
        .year()
        .map(|y| y.to_string())
        .or_else(|| tag.get_string(&ItemKey::RecordingDate).map(str::to_string))
        .or_else(|| tag.get_string(&ItemKey::Year).map(str::to_string));
    out.track = tag.track();
    out.track_total = tag.track_total();
    out.disc = tag.disk();
    out.disc_total = tag.disk_total();
    out.genre = tag.genre().map(|s| s.into_owned());
    out.comment = tag.comment().map(|s| s.into_owned());
    out.composer = tag.get_string(&ItemKey::Composer).map(str::to_string);
    out.copyright = tag
        .get_string(&ItemKey::CopyrightMessage)
        .map(str::to_string);
    out.encoder = tag
        .get_string(&ItemKey::EncoderSoftware)
        .or_else(|| tag.get_string(&ItemKey::EncoderSettings))
        .map(str::to_string);

    // Extended fields (v0.2.0)
    out.title_sort = tag.get_string(&ItemKey::TrackTitleSortOrder).map(str::to_string);
    out.artist_sort = tag.get_string(&ItemKey::TrackArtistSortOrder).map(str::to_string);
    out.album_sort = tag.get_string(&ItemKey::AlbumTitleSortOrder).map(str::to_string);
    out.bpm = tag
        .get_string(&ItemKey::Bpm)
        .or_else(|| tag.get_string(&ItemKey::IntegerBpm))
        .map(str::to_string);
    out.replay_gain = tag
        .get_string(&ItemKey::ReplayGainTrackGain)
        .map(str::to_string);
    out.lyrics = tag.get_string(&ItemKey::Lyrics).map(str::to_string);

    // Custom / unknown tags
    for item in tag.items() {
        if let ItemKey::Unknown(ref key_name) = item.key() {
            if let Some(val) = item.value().text() {
                out.custom_tags.push((key_name.clone(), val.to_string()));
            }
        }
    }
}

fn extract_best_cover_art(tag: &Tag) -> Option<CoverArt> {
    let pics = tag.pictures();
    let best = pics
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pics.first())?;

    if best.data().is_empty() || best.data().len() > MAX_COVER_ART_BYTES {
        return None;
    }
    let mime_hint = best.mime_type().map(|m| m.as_str());
    let mut art = CoverArt::from_bytes(best.data().to_vec(), mime_hint);
    art.description = best.description().map(str::to_string);
    Some(art)
}

fn lofty_write_options_for(
    options: &WriteOptions,
    existing_id3v2_ver: Option<(u8, u8)>,
) -> LoftyWriteOptions {
    let use_v23 = match options.id3v2_version {
        Id3v2WriteVersion::V23Utf16 => true,
        Id3v2WriteVersion::V24Utf8 => false,
        Id3v2WriteVersion::Preserve => !matches!(existing_id3v2_ver, Some((4, _))),
    };
    LoftyWriteOptions::new().use_id3v23(use_v23)
}

pub fn write_audio_tags(path: &Path, patch: &TagPatch, options: &WriteOptions) -> Result<()> {
    if patch.is_empty() {
        return Ok(());
    }

    let existing_id3v2_ver = detect_id3v2_header_version_from_file(path);
    let timestamps = if options.preserve_timestamps {
        Some(FileTimestamps::capture(path)?)
    } else {
        None
    };

    let mut tagged = Probe::open(path)
        .map_err(|e| MetaError::TagLib(e.to_string()))?
        .guess_file_type()
        .map_err(|e| MetaError::InvalidFormat(e.to_string()))?
        .read()
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    let primary_type = tagged.primary_tag_type();
    if tagged.tag(primary_type).is_none() {
        tagged.insert_tag(Tag::new(primary_type));
    }

    if let Some(tag) = tagged.tag_mut(primary_type) {
        apply_patch_to_tag(tag, patch);
    }

    // For MP3: if ID3v1 already exists and sync_id3v1 is enabled, mirror core fields to ID3v1.
    if options.sync_id3v1 && tagged.file_type() == FileType::Mpeg {
        if let Some(id3v1) = tagged.tag_mut(TagType::Id3v1) {
            apply_basic_patch_to_id3v1(id3v1, patch);
        }
    }

    let lofty_opts = lofty_write_options_for(options, existing_id3v2_ver);
    tagged
        .save_to_path(path, lofty_opts)
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    if let Some(ts) = timestamps {
        ts.restore(path)?;
    }

    Ok(())
}

/// Classic mp3infp feature: Copy ID3v2 core fields into ID3v1 (creating ID3v1 if absent).
pub fn copy_id3v2_to_id3v1(path: &Path, options: &WriteOptions) -> Result<()> {
    let existing_ver = detect_id3v2_header_version_from_file(path);
    let timestamps = if options.preserve_timestamps {
        Some(FileTimestamps::capture(path)?)
    } else {
        None
    };

    let mut tagged = Probe::open(path)
        .map_err(|e| MetaError::TagLib(e.to_string()))?
        .guess_file_type()
        .map_err(|e| MetaError::InvalidFormat(e.to_string()))?
        .read()
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    let Some(v2) = tagged.tag(TagType::Id3v2) else {
        return Err(MetaError::InvalidFormat(
            "コピー元の ID3v2 タグが見つかりません".into(),
        ));
    };
    let mut fields = TagFields::default();
    populate_tag_fields(v2, &mut fields);
    let patch = TagPatch::from_full_tags(&fields, CoverArtPatch::Keep);

    if tagged.tag(TagType::Id3v1).is_none() {
        tagged.insert_tag(Tag::new(TagType::Id3v1));
    }
    if let Some(v1) = tagged.tag_mut(TagType::Id3v1) {
        apply_basic_patch_to_id3v1(v1, &patch);
    }

    tagged
        .save_to_path(path, lofty_write_options_for(options, existing_ver))
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    if let Some(ts) = timestamps {
        ts.restore(path)?;
    }
    Ok(())
}

/// Classic mp3infp feature: Copy ID3v1 fields into ID3v2 (creating ID3v2 if absent).
pub fn copy_id3v1_to_id3v2(path: &Path, options: &WriteOptions) -> Result<()> {
    let existing_ver = detect_id3v2_header_version_from_file(path);
    let timestamps = if options.preserve_timestamps {
        Some(FileTimestamps::capture(path)?)
    } else {
        None
    };

    let mut tagged = Probe::open(path)
        .map_err(|e| MetaError::TagLib(e.to_string()))?
        .guess_file_type()
        .map_err(|e| MetaError::InvalidFormat(e.to_string()))?
        .read()
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    let Some(v1) = tagged.tag(TagType::Id3v1) else {
        return Err(MetaError::InvalidFormat(
            "コピー元の ID3v1 タグが見つかりません".into(),
        ));
    };
    let mut fields = TagFields::default();
    populate_tag_fields(v1, &mut fields);
    let patch = TagPatch::from_full_tags(&fields, CoverArtPatch::Keep);

    if tagged.tag(TagType::Id3v2).is_none() {
        tagged.insert_tag(Tag::new(TagType::Id3v2));
    }
    if let Some(v2) = tagged.tag_mut(TagType::Id3v2) {
        apply_patch_to_tag(v2, &patch);
    }

    tagged
        .save_to_path(path, lofty_write_options_for(options, existing_ver))
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    if let Some(ts) = timestamps {
        ts.restore(path)?;
    }
    Ok(())
}

/// Remove a specific tag container (e.g., legacy `ID3v1` or `APEv2`) from an audio file.
pub fn remove_tag_container(path: &Path, kind: TagKind, options: &WriteOptions) -> Result<()> {
    let timestamps = if options.preserve_timestamps {
        Some(FileTimestamps::capture(path)?)
    } else {
        None
    };

    let target_type = match kind {
        TagKind::Id3v1 => TagType::Id3v1,
        TagKind::Id3v2 => TagType::Id3v2,
        TagKind::Ape => TagType::Ape,
        TagKind::RiffInfo => TagType::RiffInfo,
        TagKind::VorbisComments => TagType::VorbisComments,
        TagKind::Mp4Ilst => TagType::Mp4Ilst,
        TagKind::Asf => {
            return Err(MetaError::ReadOnlyFormat(
                "ASF ヘッダ自体の削除は非対応です".into(),
            ))
        }
    };

    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    lofty::tag::TagExt::remove_from(&Tag::new(target_type), &mut file)
        .map_err(|e| MetaError::TagLib(e.to_string()))?;
    drop(file);

    if let Some(ts) = timestamps {
        ts.restore(path)?;
    }
    Ok(())
}

fn apply_patch_to_tag(tag: &mut Tag, patch: &TagPatch) {
    if let Some(ref v) = patch.title {
        match v {
            Some(s) => tag.set_title(s.clone()),
            None => tag.remove_title(),
        }
    }
    if let Some(ref v) = patch.artist {
        match v {
            Some(s) => tag.set_artist(s.clone()),
            None => tag.remove_artist(),
        }
    }
    if let Some(ref v) = patch.album {
        match v {
            Some(s) => tag.set_album(s.clone()),
            None => tag.remove_album(),
        }
    }
    if let Some(ref v) = patch.album_artist {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::AlbumArtist, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::AlbumArtist);
            }
        }
    }
    if let Some(ref v) = patch.year {
        match v {
            Some(s) => {
                if let Ok(y) = s.trim().chars().take(4).collect::<String>().parse::<u32>() {
                    tag.set_year(y);
                } else {
                    tag.insert_text(ItemKey::RecordingDate, s.clone());
                }
            }
            None => {
                tag.remove_year();
                tag.remove_key(&ItemKey::RecordingDate);
            }
        }
    }
    if let Some(v) = patch.track {
        match v {
            Some(n) => tag.set_track(n),
            None => tag.remove_track(),
        }
    }
    if let Some(v) = patch.track_total {
        match v {
            Some(n) => tag.set_track_total(n),
            None => tag.remove_track_total(),
        }
    }
    if let Some(v) = patch.disc {
        match v {
            Some(n) => tag.set_disk(n),
            None => tag.remove_disk(),
        }
    }
    if let Some(v) = patch.disc_total {
        match v {
            Some(n) => tag.set_disk_total(n),
            None => tag.remove_disk_total(),
        }
    }
    if let Some(ref v) = patch.genre {
        match v {
            Some(s) => tag.set_genre(s.clone()),
            None => tag.remove_genre(),
        }
    }
    if let Some(ref v) = patch.comment {
        match v {
            Some(s) => tag.set_comment(s.clone()),
            None => tag.remove_comment(),
        }
    }
    if let Some(ref v) = patch.composer {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::Composer, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::Composer);
            }
        }
    }
    if let Some(ref v) = patch.copyright {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::CopyrightMessage, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::CopyrightMessage);
            }
        }
    }

    // Extended fields (v0.2.0)
    if let Some(ref v) = patch.title_sort {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::TrackTitleSortOrder, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::TrackTitleSortOrder);
            }
        }
    }
    if let Some(ref v) = patch.artist_sort {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::TrackArtistSortOrder, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::TrackArtistSortOrder);
            }
        }
    }
    if let Some(ref v) = patch.album_sort {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::AlbumTitleSortOrder, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::AlbumTitleSortOrder);
            }
        }
    }
    if let Some(ref v) = patch.bpm {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::Bpm, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::Bpm);
                tag.remove_key(&ItemKey::IntegerBpm);
            }
        }
    }
    if let Some(ref v) = patch.replay_gain {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::ReplayGainTrackGain, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::ReplayGainTrackGain);
            }
        }
    }
    if let Some(ref v) = patch.lyrics {
        match v {
            Some(s) => {
                tag.insert_text(ItemKey::Lyrics, s.clone());
            }
            None => {
                tag.remove_key(&ItemKey::Lyrics);
            }
        }
    }
    if let Some(ref custom_list) = patch.custom_tags {
        // Remove existing unknown custom items and replace with updated list
        let existing_keys: Vec<ItemKey> = tag
            .items()
            .filter(|i| matches!(i.key(), ItemKey::Unknown(_)))
            .map(|i| i.key().clone())
            .collect();
        for k in existing_keys {
            tag.remove_key(&k);
        }
        for (k, v) in custom_list {
            if !k.is_empty() && !v.is_empty() {
                tag.insert_unchecked(TagItem::new(
                    ItemKey::Unknown(k.clone()),
                    ItemValue::Text(v.clone()),
                ));
            }
        }
    }

    match &patch.cover_art {
        CoverArtPatch::Keep => {}
        CoverArtPatch::Remove => {
            tag.remove_picture_type(PictureType::CoverFront);
            while !tag.pictures().is_empty() {
                tag.remove_picture(0);
            }
        }
        CoverArtPatch::Replace(art) => {
            let mime = match art.mime_type.as_str() {
                "image/jpeg" | "image/jpg" => Some(MimeType::Jpeg),
                "image/png" => Some(MimeType::Png),
                "image/gif" => Some(MimeType::Gif),
                "image/bmp" => Some(MimeType::Bmp),
                other => Some(MimeType::Unknown(other.to_string())),
            };
            let pic = Picture::new_unchecked(
                PictureType::CoverFront,
                mime,
                art.description.clone(),
                art.data.clone(),
            );
            tag.remove_picture_type(PictureType::CoverFront);
            tag.push_picture(pic);
        }
    }
}

fn apply_basic_patch_to_id3v1(tag: &mut Tag, patch: &TagPatch) {
    if let Some(ref v) = patch.title {
        match v {
            Some(s) => tag.set_title(s.clone()),
            None => tag.remove_title(),
        }
    }
    if let Some(ref v) = patch.artist {
        match v {
            Some(s) => tag.set_artist(s.clone()),
            None => tag.remove_artist(),
        }
    }
    if let Some(ref v) = patch.album {
        match v {
            Some(s) => tag.set_album(s.clone()),
            None => tag.remove_album(),
        }
    }
    if let Some(ref v) = patch.year {
        match v {
            Some(s) => {
                if let Ok(y) = s.trim().chars().take(4).collect::<String>().parse::<u32>() {
                    tag.set_year(y);
                }
            }
            None => tag.remove_year(),
        }
    }
    if let Some(v) = patch.track {
        match v {
            Some(n) => tag.set_track(n),
            None => tag.remove_track(),
        }
    }
    if let Some(ref v) = patch.genre {
        match v {
            Some(s) => tag.set_genre(s.clone()),
            None => tag.remove_genre(),
        }
    }
    if let Some(ref v) = patch.comment {
        match v {
            Some(s) => tag.set_comment(s.clone()),
            None => tag.remove_comment(),
        }
    }
}
