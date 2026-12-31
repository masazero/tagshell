//! Pure-Rust ASF / WMA metadata reader and writer.
//!
//! Parses ASF Header Object, File Properties, Stream Properties, Content Description,
//! Extended Content Description, and Header Extension (Metadata Library) objects safely
//! without external native codec dependencies.

use crate::error::{MetaError, Result};
use crate::model::{
    AudioProperties, CoverArt, CoverArtPatch, MediaFormat, MediaMetadata, TagFields, TagPatch,
    WriteOptions, MAX_COVER_ART_BYTES,
};
use crate::timestamp::FileTimestamps;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const MAX_ASF_HEADER_BYTES: u64 = 32 * 1024 * 1024;

// Standard ASF GUIDs (little-endian wire layout)
const GUID_HEADER: [u8; 16] = [
    0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
const GUID_FILE_PROPS: [u8; 16] = [
    0xA1, 0xDC, 0xAB, 0x8C, 0x47, 0xA9, 0xCF, 0x11, 0x8E, 0xE4, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const GUID_STREAM_PROPS: [u8; 16] = [
    0x91, 0x07, 0xDC, 0xB7, 0xB7, 0xA9, 0xCF, 0x11, 0x8E, 0xE6, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const GUID_AUDIO_MEDIA: [u8; 16] = [
    0x40, 0x9E, 0x69, 0xF8, 0x4D, 0x5B, 0xCF, 0x11, 0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B,
];
const GUID_CONTENT_DESC: [u8; 16] = [
    0x33, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
const GUID_EXT_CONTENT_DESC: [u8; 16] = [
    0x40, 0xA4, 0xD0, 0xD2, 0x07, 0xE3, 0xD2, 0x11, 0x97, 0xF0, 0x00, 0xA0, 0xC9, 0x5E, 0xA8, 0x50,
];
const GUID_HEADER_EXT: [u8; 16] = [
    0xB5, 0x03, 0xBF, 0x5F, 0x2E, 0xA9, 0xCF, 0x11, 0x8E, 0xE3, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const GUID_METADATA_LIB: [u8; 16] = [
    0x94, 0x1C, 0x23, 0x44, 0x98, 0x94, 0xD1, 0x49, 0xA1, 0x41, 0x1D, 0x13, 0x4E, 0x45, 0x70, 0x54,
];

pub fn read_wma_file(path: &Path) -> Result<MediaMetadata> {
    let file_size = std::fs::metadata(path)?.len();
    let file = std::fs::File::open(path)?;
    read_wma_reader(file, file_size)
}

pub fn read_wma_reader<R: Read + Seek>(mut reader: R, file_size: u64) -> Result<MediaMetadata> {
    reader.seek(SeekFrom::Start(0))?;
    let mut top = [0u8; 30];
    reader.read_exact(&mut top)?;
    if top[0..16] != GUID_HEADER {
        return Err(MetaError::InvalidFormat(
            "Missing ASF Header Object GUID".into(),
        ));
    }
    let header_size = u64::from_le_bytes(top[16..24].try_into().unwrap());
    if header_size < 30 || header_size > MAX_ASF_HEADER_BYTES {
        return Err(MetaError::SizeLimitExceeded(header_size));
    }

    let payload_len = (header_size - 30) as usize;
    let mut header_buf = vec![0u8; payload_len];
    reader.read_exact(&mut header_buf)?;

    let mut tags = TagFields::default();
    tags.tag_types.push("ASF / WMA".to_string());

    let mut audio = AudioProperties {
        codec: "Windows Media Audio".to_string(),
        ..Default::default()
    };
    let mut cover_art: Option<CoverArt> = None;

    let mut pos = 0usize;
    while pos + 24 <= header_buf.len() {
        let guid: [u8; 16] = header_buf[pos..pos + 16].try_into().unwrap();
        let obj_size = u64::from_le_bytes(header_buf[pos + 16..pos + 24].try_into().unwrap()) as usize;
        if obj_size < 24 || pos + obj_size > header_buf.len() {
            break;
        }
        let body = &header_buf[pos + 24..pos + obj_size];

        if guid == GUID_FILE_PROPS && body.len() >= 80 {
            let play_duration_100ns = u64::from_le_bytes(body[40..48].try_into().unwrap());
            let preroll_ms = u64::from_le_bytes(body[56..64].try_into().unwrap());
            let dur_ms = (play_duration_100ns / 10_000).saturating_sub(preroll_ms);
            audio.duration_ms = dur_ms;
            let max_bitrate = u32::from_le_bytes(body[76..80].try_into().unwrap());
            if max_bitrate > 0 && audio.bitrate_kbps.is_none() {
                audio.bitrate_kbps = Some(max_bitrate / 1000);
            }
        } else if guid == GUID_STREAM_PROPS && body.len() >= 54 {
            if body[0..16] == GUID_AUDIO_MEDIA {
                let type_specific_len =
                    u32::from_le_bytes(body[40..44].try_into().unwrap()) as usize;
                let wfx_start = 54;
                if wfx_start + 16 <= body.len() && type_specific_len >= 16 {
                    let wfx = &body[wfx_start..];
                    let fmt_tag = u16::from_le_bytes([wfx[0], wfx[1]]);
                    let channels = u16::from_le_bytes([wfx[2], wfx[3]]);
                    let sample_rate = u32::from_le_bytes(wfx[4..8].try_into().unwrap());
                    let avg_bytes_per_sec = u32::from_le_bytes(wfx[8..12].try_into().unwrap());
                    let bits_per_sample = u16::from_le_bytes([wfx[14], wfx[15]]);

                    audio.channels = u8::try_from(channels).ok();
                    if sample_rate > 0 {
                        audio.sample_rate_hz = Some(sample_rate);
                    }
                    if avg_bytes_per_sec > 0 {
                        audio.bitrate_kbps = Some((avg_bytes_per_sec * 8) / 1000);
                    }
                    if bits_per_sample > 0 {
                        audio.bit_depth = u8::try_from(bits_per_sample).ok();
                    }
                    audio.codec = match fmt_tag {
                        0x0161 => "WMA Standard".to_string(),
                        0x0162 => "WMA Pro".to_string(),
                        0x0163 => "WMA Lossless".to_string(),
                        0x000A => "WMA Voice".to_string(),
                        _ => format!("WMA (0x{fmt_tag:04X})"),
                    };
                }
            }
        } else if guid == GUID_CONTENT_DESC {
            parse_content_description(body, &mut tags);
        } else if guid == GUID_EXT_CONTENT_DESC {
            parse_ext_content_description(body, &mut tags, &mut cover_art);
        } else if guid == GUID_HEADER_EXT && body.len() >= 22 {
            let ext_data_size =
                u32::from_le_bytes(body[18..22].try_into().unwrap()) as usize;
            let ext_slice = &body[22..body.len().min(22 + ext_data_size)];
            parse_header_extension(ext_slice, &mut cover_art);
        }

        pos += obj_size;
    }

    Ok(MediaMetadata {
        format: MediaFormat::Wma,
        tags,
        audio: Some(audio),
        video: None,
        cover_art,
        writable: true,
        file_size,
    })
}

fn decode_utf16le_nul(bytes: &[u8]) -> String {
    let u16s: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let trimmed = match u16s.iter().position(|&c| c == 0) {
        Some(idx) => &u16s[..idx],
        None => &u16s[..],
    };
    String::from_utf16_lossy(trimmed)
}

fn encode_utf16le_nul(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((s.len() + 1) * 2);
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn parse_content_description(body: &[u8], tags: &mut TagFields) {
    if body.len() < 10 {
        return;
    }
    let title_len = u16::from_le_bytes([body[0], body[1]]) as usize;
    let author_len = u16::from_le_bytes([body[2], body[3]]) as usize;
    let copy_len = u16::from_le_bytes([body[4], body[5]]) as usize;
    let desc_len = u16::from_le_bytes([body[6], body[7]]) as usize;
    let _rating_len = u16::from_le_bytes([body[8], body[9]]) as usize;

    let mut off = 10usize;
    let mut take = |len: usize| -> Option<String> {
        if len == 0 || off + len > body.len() {
            off = (off + len).min(body.len());
            return None;
        }
        let s = decode_utf16le_nul(&body[off..off + len]);
        off += len;
        if s.is_empty() { None } else { Some(s) }
    };

    if let Some(t) = take(title_len) {
        tags.title = Some(t);
    }
    if let Some(a) = take(author_len) {
        tags.artist = Some(a);
    }
    if let Some(c) = take(copy_len) {
        tags.copyright = Some(c);
    }
    if let Some(d) = take(desc_len) {
        tags.comment = Some(d);
    }
}

fn parse_ext_content_description(
    body: &[u8],
    tags: &mut TagFields,
    cover_art: &mut Option<CoverArt>,
) {
    if body.len() < 2 {
        return;
    }
    let count = u16::from_le_bytes([body[0], body[1]]) as usize;
    let mut off = 2usize;

    for _ in 0..count {
        if off + 2 > body.len() {
            break;
        }
        let name_len = u16::from_le_bytes([body[off], body[off + 1]]) as usize;
        off += 2;
        if off + name_len + 4 > body.len() {
            break;
        }
        let name = decode_utf16le_nul(&body[off..off + name_len]);
        off += name_len;
        let val_type = u16::from_le_bytes([body[off], body[off + 1]]);
        let val_len = u16::from_le_bytes([body[off + 2], body[off + 3]]) as usize;
        off += 4;
        if off + val_len > body.len() {
            break;
        }
        let val_bytes = &body[off..off + val_len];
        off += val_len;

        apply_asf_attribute(&name, val_type, val_bytes, tags, cover_art);
    }
}

fn parse_header_extension(ext_slice: &[u8], cover_art: &mut Option<CoverArt>) {
    let mut pos = 0usize;
    while pos + 24 <= ext_slice.len() {
        let guid: [u8; 16] = ext_slice[pos..pos + 16].try_into().unwrap();
        let obj_size =
            u64::from_le_bytes(ext_slice[pos + 16..pos + 24].try_into().unwrap()) as usize;
        if obj_size < 24 || pos + obj_size > ext_slice.len() {
            break;
        }
        let body = &ext_slice[pos + 24..pos + obj_size];
        if guid == GUID_METADATA_LIB && body.len() >= 2 {
            let count = u16::from_le_bytes([body[0], body[1]]) as usize;
            let mut off = 2usize;
            for _ in 0..count {
                if off + 12 > body.len() {
                    break;
                }
                let name_len = u16::from_le_bytes([body[off + 4], body[off + 5]]) as usize;
                let data_type = u16::from_le_bytes([body[off + 6], body[off + 7]]);
                let data_len =
                    u32::from_le_bytes(body[off + 8..off + 12].try_into().unwrap()) as usize;
                off += 12;
                if off + name_len + data_len > body.len() {
                    break;
                }
                let name = decode_utf16le_nul(&body[off..off + name_len]);
                off += name_len;
                let data = &body[off..off + data_len];
                off += data_len;
                if name == "WM/Picture" && data_type == 1 && cover_art.is_none() {
                    *cover_art = parse_wm_picture(data);
                }
            }
        }
        pos += obj_size;
    }
}

fn apply_asf_attribute(
    name: &str,
    val_type: u16,
    val_bytes: &[u8],
    tags: &mut TagFields,
    cover_art: &mut Option<CoverArt>,
) {
    let as_string = || -> Option<String> {
        match val_type {
            0 => {
                let s = decode_utf16le_nul(val_bytes);
                if s.is_empty() { None } else { Some(s) }
            }
            3 if val_bytes.len() >= 4 => {
                Some(u32::from_le_bytes(val_bytes[0..4].try_into().unwrap()).to_string())
            }
            _ => None,
        }
    };

    match name {
        "WM/AlbumTitle" => tags.album = as_string(),
        "WM/AlbumArtist" => tags.album_artist = as_string(),
        "WM/Year" => tags.year = as_string(),
        "WM/Genre" => tags.genre = as_string(),
        "WM/Composer" => tags.composer = as_string(),
        "WM/ToolName" => tags.encoder = as_string(),
        "WM/TrackNumber" => {
            if let Some(s) = as_string() {
                let (t, tot) = TagFields::parse_number_pair(&s);
                tags.track = t;
                if tot.is_some() {
                    tags.track_total = tot;
                }
            }
        }
        "WM/PartOfSet" => {
            if let Some(s) = as_string() {
                let (d, tot) = TagFields::parse_number_pair(&s);
                tags.disc = d;
                tags.disc_total = tot;
            }
        }
        "WM/Picture" if val_type == 1 && cover_art.is_none() => {
            *cover_art = parse_wm_picture(val_bytes);
        }
        _ => {}
    }
}

fn parse_wm_picture(data: &[u8]) -> Option<CoverArt> {
    // WM/Picture layout:
    // 1 byte picture type, 4 bytes picture data len (LE),
    // UTF-16LE NUL-terminated MIME string, UTF-16LE NUL-terminated description, raw image bytes.
    if data.len() < 9 {
        return None;
    }
    let _pic_type = data[0];
    let pic_len = u32::from_le_bytes(data[1..5].try_into().unwrap()) as usize;
    if pic_len == 0 || pic_len > MAX_COVER_ART_BYTES {
        return None;
    }
    let mut off = 5usize;
    let mime = read_utf16le_zstr(data, &mut off)?;
    let desc = read_utf16le_zstr(data, &mut off)?;
    if off + pic_len > data.len() {
        return None;
    }
    let img_bytes = data[off..off + pic_len].to_vec();
    let mut art = CoverArt::from_bytes(img_bytes, if mime.is_empty() { None } else { Some(&mime) });
    if !desc.is_empty() {
        art.description = Some(desc);
    }
    Some(art)
}

fn read_utf16le_zstr(data: &[u8], off: &mut usize) -> Option<String> {
    let mut u16s = Vec::new();
    while *off + 2 <= data.len() {
        let ch = u16::from_le_bytes([data[*off], data[*off + 1]]);
        *off += 2;
        if ch == 0 {
            return Some(String::from_utf16_lossy(&u16s));
        }
        u16s.push(ch);
    }
    None
}

/// Write tags to an ASF/WMA file by safely rebuilding the ASF Header Object
/// and streaming the untouched media Data Object afterwards.
pub fn write_wma_tags(path: &Path, patch: &TagPatch, options: &WriteOptions) -> Result<()> {
    if patch.is_empty() {
        return Ok(());
    }

    let timestamps = if options.preserve_timestamps {
        Some(FileTimestamps::capture(path)?)
    } else {
        None
    };

    let current = read_wma_file(path)?;
    let mut new_tags = current.tags.clone();
    apply_patch_to_tag_fields(&mut new_tags, patch);

    let mut file = std::fs::File::open(path)?;
    let mut top = [0u8; 30];
    file.read_exact(&mut top)?;
    if top[0..16] != GUID_HEADER {
        return Err(MetaError::InvalidFormat("Not a valid ASF/WMA file".into()));
    }
    let old_header_size = u64::from_le_bytes(top[16..24].try_into().unwrap());
    if old_header_size < 30 || old_header_size > MAX_ASF_HEADER_BYTES {
        return Err(MetaError::SizeLimitExceeded(old_header_size));
    }

    let mut old_children_buf = vec![0u8; (old_header_size - 30) as usize];
    file.read_exact(&mut old_children_buf)?;

    // Preserve all unknown/existing header child objects except Content Description & Extended Content Description.
    let mut kept_children: Vec<Vec<u8>> = Vec::new();
    let mut preserved_ext_attrs: Vec<(String, u16, Vec<u8>)> = Vec::new();

    let mut pos = 0usize;
    while pos + 24 <= old_children_buf.len() {
        let guid: [u8; 16] = old_children_buf[pos..pos + 16].try_into().unwrap();
        let obj_size =
            u64::from_le_bytes(old_children_buf[pos + 16..pos + 24].try_into().unwrap()) as usize;
        if obj_size < 24 || pos + obj_size > old_children_buf.len() {
            break;
        }
        let raw_obj = &old_children_buf[pos..pos + obj_size];
        if guid == GUID_CONTENT_DESC {
            // Will be rebuilt from new_tags
        } else if guid == GUID_EXT_CONTENT_DESC {
            // Keep non-managed extended attributes intact
            extract_unmanaged_ext_attrs(&raw_obj[24..], &mut preserved_ext_attrs);
        } else {
            kept_children.push(raw_obj.to_vec());
        }
        pos += obj_size;
    }

    // Build Content Description Object
    kept_children.push(build_content_desc_object(&new_tags));

    // Build Extended Content Description Object
    let managed_picture = match &patch.cover_art {
        CoverArtPatch::Keep => current.cover_art.as_ref(),
        CoverArtPatch::Replace(art) => Some(art),
        CoverArtPatch::Remove => None,
    };
    kept_children.push(build_ext_content_desc_object(
        &new_tags,
        managed_picture,
        &preserved_ext_attrs,
    ));

    let children_total: usize = kept_children.iter().map(Vec::len).sum();
    let new_header_size = 30u64 + children_total as u64;
    let new_child_count = kept_children.len() as u32;

    // Write safely via a temporary sibling file, then atomically replace.
    let tmp_path = path.with_extension("wma.tagshell_tmp");
    {
        let mut out = std::fs::File::create(&tmp_path)?;
        out.write_all(&GUID_HEADER)?;
        out.write_all(&new_header_size.to_le_bytes())?;
        out.write_all(&new_child_count.to_le_bytes())?;
        out.write_all(&[0x01, 0x02])?; // ASF reserved bytes
        for child in &kept_children {
            out.write_all(child)?;
        }
        // Stream the remaining Data Object & Index Objects untouched
        file.seek(SeekFrom::Start(old_header_size))?;
        std::io::copy(&mut file, &mut out)?;
        out.sync_all()?;
    }
    drop(file);

    std::fs::rename(&tmp_path, path)?;

    if let Some(ts) = timestamps {
        ts.restore(path)?;
    }

    Ok(())
}

fn apply_patch_to_tag_fields(tags: &mut TagFields, patch: &TagPatch) {
    if let Some(ref v) = patch.title {
        tags.title = v.clone();
    }
    if let Some(ref v) = patch.artist {
        tags.artist = v.clone();
    }
    if let Some(ref v) = patch.album {
        tags.album = v.clone();
    }
    if let Some(ref v) = patch.album_artist {
        tags.album_artist = v.clone();
    }
    if let Some(ref v) = patch.year {
        tags.year = v.clone();
    }
    if let Some(v) = patch.track {
        tags.track = v;
    }
    if let Some(v) = patch.track_total {
        tags.track_total = v;
    }
    if let Some(v) = patch.disc {
        tags.disc = v;
    }
    if let Some(v) = patch.disc_total {
        tags.disc_total = v;
    }
    if let Some(ref v) = patch.genre {
        tags.genre = v.clone();
    }
    if let Some(ref v) = patch.comment {
        tags.comment = v.clone();
    }
    if let Some(ref v) = patch.composer {
        tags.composer = v.clone();
    }
    if let Some(ref v) = patch.copyright {
        tags.copyright = v.clone();
    }
}

fn is_managed_ext_attr(name: &str) -> bool {
    matches!(
        name,
        "WM/AlbumTitle"
            | "WM/AlbumArtist"
            | "WM/Year"
            | "WM/Genre"
            | "WM/Composer"
            | "WM/TrackNumber"
            | "WM/PartOfSet"
            | "WM/Picture"
    )
}

fn extract_unmanaged_ext_attrs(body: &[u8], out: &mut Vec<(String, u16, Vec<u8>)>) {
    if body.len() < 2 {
        return;
    }
    let count = u16::from_le_bytes([body[0], body[1]]) as usize;
    let mut off = 2usize;
    for _ in 0..count {
        if off + 2 > body.len() {
            break;
        }
        let name_len = u16::from_le_bytes([body[off], body[off + 1]]) as usize;
        off += 2;
        if off + name_len + 4 > body.len() {
            break;
        }
        let name = decode_utf16le_nul(&body[off..off + name_len]);
        off += name_len;
        let val_type = u16::from_le_bytes([body[off], body[off + 1]]);
        let val_len = u16::from_le_bytes([body[off + 2], body[off + 3]]) as usize;
        off += 4;
        if off + val_len > body.len() {
            break;
        }
        if !is_managed_ext_attr(&name) {
            out.push((name, val_type, body[off..off + val_len].to_vec()));
        }
        off += val_len;
    }
}

fn build_content_desc_object(tags: &TagFields) -> Vec<u8> {
    let title = tags
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(encode_utf16le_nul)
        .unwrap_or_default();
    let author = tags
        .artist
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(encode_utf16le_nul)
        .unwrap_or_default();
    let copyright = tags
        .copyright
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(encode_utf16le_nul)
        .unwrap_or_default();
    let desc = tags
        .comment
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(encode_utf16le_nul)
        .unwrap_or_default();

    let total_size = (24 + 10 + title.len() + author.len() + copyright.len() + desc.len()) as u64;
    let mut obj = Vec::with_capacity(total_size as usize);
    obj.extend_from_slice(&GUID_CONTENT_DESC);
    obj.extend_from_slice(&total_size.to_le_bytes());
    obj.extend_from_slice(&(title.len() as u16).to_le_bytes());
    obj.extend_from_slice(&(author.len() as u16).to_le_bytes());
    obj.extend_from_slice(&(copyright.len() as u16).to_le_bytes());
    obj.extend_from_slice(&(desc.len() as u16).to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes()); // rating
    obj.extend_from_slice(&title);
    obj.extend_from_slice(&author);
    obj.extend_from_slice(&copyright);
    obj.extend_from_slice(&desc);
    obj
}

fn build_ext_content_desc_object(
    tags: &TagFields,
    picture: Option<&CoverArt>,
    preserved: &[(String, u16, Vec<u8>)],
) -> Vec<u8> {
    let mut attrs: Vec<(String, u16, Vec<u8>)> = preserved.to_vec();

    let mut push_str = |k: &str, v: &Option<String>| {
        if let Some(s) = v {
            if !s.is_empty() {
                attrs.push((k.to_string(), 0, encode_utf16le_nul(s)));
            }
        }
    };
    push_str("WM/AlbumTitle", &tags.album);
    push_str("WM/AlbumArtist", &tags.album_artist);
    push_str("WM/Year", &tags.year);
    push_str("WM/Genre", &tags.genre);
    push_str("WM/Composer", &tags.composer);

    let track_str = tags.track_display();
    if !track_str.is_empty() {
        attrs.push(("WM/TrackNumber".to_string(), 0, encode_utf16le_nul(&track_str)));
    }
    let disc_str = tags.disc_display();
    if !disc_str.is_empty() {
        attrs.push(("WM/PartOfSet".to_string(), 0, encode_utf16le_nul(&disc_str)));
    }
    // Extended Content Description value length is u16 (max 65535 bytes)
    if let Some(art) = picture {
        let mut wm_pic = Vec::new();
        wm_pic.push(3u8); // CoverFront
        wm_pic.extend_from_slice(&(art.data.len() as u32).to_le_bytes());
        wm_pic.extend_from_slice(&encode_utf16le_nul(&art.mime_type));
        wm_pic.extend_from_slice(&encode_utf16le_nul(art.description.as_deref().unwrap_or("")));
        wm_pic.extend_from_slice(&art.data);
        if wm_pic.len() <= u16::MAX as usize {
            attrs.push(("WM/Picture".to_string(), 1, wm_pic));
        }
    }

    let mut body = Vec::new();
    body.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
    for (name, val_type, val_bytes) in attrs {
        let name_utf16 = encode_utf16le_nul(&name);
        if name_utf16.len() > u16::MAX as usize || val_bytes.len() > u16::MAX as usize {
            continue;
        }
        body.extend_from_slice(&(name_utf16.len() as u16).to_le_bytes());
        body.extend_from_slice(&name_utf16);
        body.extend_from_slice(&val_type.to_le_bytes());
        body.extend_from_slice(&(val_bytes.len() as u16).to_le_bytes());
        body.extend_from_slice(&val_bytes);
    }

    let total_size = (24 + body.len()) as u64;
    let mut obj = Vec::with_capacity(total_size as usize);
    obj.extend_from_slice(&GUID_EXT_CONTENT_DESC);
    obj.extend_from_slice(&total_size.to_le_bytes());
    obj.extend_from_slice(&body);
    obj
}
