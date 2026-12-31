use crate::error::{MetaError, Result};
use crate::model::{
    AudioProperties, CoverArt, CoverArtPatch, MediaFormat, MediaMetadata, TagFields, TagPatch,
    WriteOptions, MAX_COVER_ART_BYTES,
};
use crate::timestamp::FileTimestamps;
use lofty::config::{ParseOptions, WriteOptions as LoftyWriteOptions};
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag, TagType};
use std::io::{Read, Seek};
use std::path::Path;

pub fn read_audio_file(path: &Path, format_hint: MediaFormat) -> Result<MediaMetadata> {
    let file_size = std::fs::metadata(path)?.len();
    let parse_opts = ParseOptions::new().max_junk_bytes(64 * 1024);
    let tagged = Probe::open(path)
        .map_err(|e| MetaError::TagLib(e.to_string()))?
        .options(parse_opts)
        .guess_file_type()
        .map_err(|e| MetaError::InvalidFormat(e.to_string()))?
        .read()
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    Ok(extract_from_tagged_file(&tagged, format_hint, file_size))
}

pub fn read_audio_reader<R: Read + Seek>(
    reader: R,
    format_hint: MediaFormat,
    file_size: u64,
) -> Result<MediaMetadata> {
    let parse_opts = ParseOptions::new().max_junk_bytes(64 * 1024);
    let mut probe = Probe::with_file_type(reader, format_to_lofty_type(format_hint))
        .options(parse_opts);
    if matches!(format_hint, MediaFormat::Unknown) {
        probe = probe
            .guess_file_type()
            .map_err(|e| MetaError::InvalidFormat(e.to_string()))?;
    }
    let tagged = probe
        .read()
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

    Ok(extract_from_tagged_file(&tagged, format_hint, file_size))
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

fn tag_type_label(tt: TagType) -> &'static str {
    match tt {
        TagType::Id3v1 => "ID3v1",
        TagType::Id3v2 => "ID3v2",
        TagType::Ape => "APEv2",
        TagType::VorbisComments => "Vorbis Comments",
        TagType::Mp4Ilst => "MP4 iTunes",
        TagType::RiffInfo => "RIFF INFO",
        TagType::AiffText => "AIFF Text",
        _ => "Tag",
    }
}

fn extract_from_tagged_file(
    tagged: &TaggedFile,
    format_hint: MediaFormat,
    file_size: u64,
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
        let label = tag_type_label(t.tag_type()).to_string();
        if !tags.tag_types.contains(&label) {
            tags.tag_types.push(label);
        }
    }

    let mut cover_art: Option<CoverArt> = None;

    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        populate_tag_fields(tag, &mut tags);
        cover_art = extract_best_cover_art(tag);
    }

    // Fallback: if primary tag lacks cover art or some fields, inspect secondary tags.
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

pub fn write_audio_tags(path: &Path, patch: &TagPatch, options: &WriteOptions) -> Result<()> {
    if patch.is_empty() {
        return Ok(());
    }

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

    tagged
        .save_to_path(path, LoftyWriteOptions::default())
        .map_err(|e| MetaError::TagLib(e.to_string()))?;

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
