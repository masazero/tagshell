//! Pure-Rust video container metadata parsers for MP4/M4V, MKV/WebM, and AVI.
//!
//! Designed for Explorer shell extensions: skips media payloads (`mdat`, `Cluster`, `movi`)
//! via seeking so even multi-gigabyte video files parse in a few milliseconds using minimal memory.

use crate::error::{MetaError, Result};
use crate::model::{
    AudioProperties, CoverArt, MediaFormat, MediaMetadata, TagFields, VideoProperties,
    MAX_COVER_ART_BYTES,
};
use std::io::{Read, Seek, SeekFrom};

const MAX_ATOM_BUFFER: u64 = 16 * 1024 * 1024;

// ============================================================================
// MP4 / M4V (ISOBMFF)
// ============================================================================

pub fn read_mp4_video<R: Read + Seek>(mut reader: R, file_size: u64) -> Result<MediaMetadata> {
    reader.seek(SeekFrom::Start(0))?;
    let mut video: Option<VideoProperties> = None;
    let mut audio: Option<AudioProperties> = None;
    let mut tags = TagFields::default();
    let mut cover_art: Option<CoverArt> = None;

    let mut duration_ms = 0u64;

    // Walk top-level boxes, only parsing `moov`
    let mut offset = 0u64;
    while offset + 8 <= file_size {
        reader.seek(SeekFrom::Start(offset))?;
        let mut hdr = [0u8; 8];
        if reader.read_exact(&mut hdr).is_err() {
            break;
        }
        let mut size = u32::from_be_bytes(hdr[0..4].try_into().unwrap()) as u64;
        let kind = &hdr[4..8];
        let mut header_len = 8u64;

        if size == 1 {
            let mut ext = [0u8; 8];
            if reader.read_exact(&mut ext).is_err() {
                break;
            }
            size = u64::from_be_bytes(ext);
            header_len = 16;
        } else if size == 0 {
            size = file_size.saturating_sub(offset);
        }

        if size < header_len || offset + size > file_size {
            break;
        }

        if kind == b"moov" {
            let payload_size = size - header_len;
            if payload_size <= MAX_ATOM_BUFFER {
                let mut buf = vec![0u8; payload_size as usize];
                reader.read_exact(&mut buf)?;
                parse_moov_box(&buf, &mut duration_ms, &mut video, &mut audio, &mut tags, &mut cover_art);
            }
            break;
        }

        offset = offset.saturating_add(size);
    }

    if let Some(ref mut v) = video {
        if v.duration_ms == 0 {
            v.duration_ms = duration_ms;
        }
        if v.duration_ms > 0 && file_size > 0 {
            v.bitrate_kbps = Some(((file_size * 8) / v.duration_ms) as u32);
        }
    }
    if let Some(ref mut a) = audio {
        if a.duration_ms == 0 {
            a.duration_ms = duration_ms;
        }
    }
    if tags.tag_types.is_empty() && (tags.title.is_some() || tags.artist.is_some()) {
        tags.tag_types.push("MP4 iTunes".to_string());
    }

    Ok(MediaMetadata {
        format: MediaFormat::Mp4,
        tags,
        audio,
        video,
        cover_art,
        writable: true,
        file_size,
    })
}

fn iter_mp4_boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let mut size = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = data[pos + 4..pos + 8].try_into().unwrap();
        let mut hdr_len = 8usize;
        if size == 1 {
            if pos + 16 > data.len() {
                break;
            }
            size = u64::from_be_bytes(data[pos + 8..pos + 16].try_into().unwrap()) as usize;
            hdr_len = 16;
        } else if size == 0 {
            size = data.len() - pos;
        }
        if size < hdr_len || pos + size > data.len() {
            break;
        }
        out.push((kind, &data[pos + hdr_len..pos + size]));
        pos += size;
    }
    out
}

fn parse_moov_box(
    moov: &[u8],
    duration_ms: &mut u64,
    video: &mut Option<VideoProperties>,
    audio: &mut Option<AudioProperties>,
    tags: &mut TagFields,
    cover_art: &mut Option<CoverArt>,
) {
    for (kind, payload) in iter_mp4_boxes(moov) {
        match &kind {
            b"mvhd" => {
                if payload.len() >= 20 {
                    let version = payload[0];
                    let (timescale, dur) = if version == 1 && payload.len() >= 32 {
                        let ts = u32::from_be_bytes(payload[20..24].try_into().unwrap()) as u64;
                        let d = u64::from_be_bytes(payload[24..32].try_into().unwrap());
                        (ts, d)
                    } else {
                        let ts = u32::from_be_bytes(payload[12..16].try_into().unwrap()) as u64;
                        let d = u32::from_be_bytes(payload[16..20].try_into().unwrap()) as u64;
                        (ts, d)
                    };
                    if timescale > 0 {
                        *duration_ms = (dur.saturating_mul(1000)) / timescale;
                    }
                }
            }
            b"trak" => {
                parse_trak_box(payload, video, audio);
            }
            b"udta" => {
                for (uk, up) in iter_mp4_boxes(payload) {
                    if &uk == b"meta" && up.len() >= 4 {
                        // FullBox: 4 bytes version+flags
                        for (mk, mp) in iter_mp4_boxes(&up[4..]) {
                            if &mk == b"ilst" {
                                parse_mp4_ilst(mp, tags, cover_art);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_trak_box(
    trak: &[u8],
    video: &mut Option<VideoProperties>,
    audio: &mut Option<AudioProperties>,
) {
    let mut tkhd_w = 0u32;
    let mut tkhd_h = 0u32;

    for (kind, payload) in iter_mp4_boxes(trak) {
        match &kind {
            b"tkhd" => {
                let version = payload.first().copied().unwrap_or(0);
                let wh_off = if version == 1 { 88 } else { 76 };
                if payload.len() >= wh_off + 8 {
                    // Fixed-point 16.16
                    tkhd_w = (u32::from_be_bytes(payload[wh_off..wh_off + 4].try_into().unwrap())) >> 16;
                    tkhd_h = (u32::from_be_bytes(payload[wh_off + 4..wh_off + 8].try_into().unwrap())) >> 16;
                }
            }
            b"mdia" => {
                parse_mdia_box(payload, tkhd_w, tkhd_h, video, audio);
            }
            _ => {}
        }
    }
}

fn parse_mdia_box(
    mdia: &[u8],
    tkhd_w: u32,
    tkhd_h: u32,
    video: &mut Option<VideoProperties>,
    audio: &mut Option<AudioProperties>,
) {
    let mut handler_type = [0u8; 4];
    let mut mdhd_timescale = 0u64;
    let mut mdhd_duration = 0u64;
    let mut stbl_payload: Option<&[u8]> = None;

    for (kind, payload) in iter_mp4_boxes(mdia) {
        match &kind {
            b"mdhd" => {
                if payload.len() >= 20 {
                    let version = payload[0];
                    if version == 1 && payload.len() >= 32 {
                        mdhd_timescale = u32::from_be_bytes(payload[20..24].try_into().unwrap()) as u64;
                        mdhd_duration = u64::from_be_bytes(payload[24..32].try_into().unwrap());
                    } else {
                        mdhd_timescale = u32::from_be_bytes(payload[12..16].try_into().unwrap()) as u64;
                        mdhd_duration = u32::from_be_bytes(payload[16..20].try_into().unwrap()) as u64;
                    }
                }
            }
            b"hdlr" => {
                if payload.len() >= 12 {
                    handler_type.copy_from_slice(&payload[8..12]);
                }
            }
            b"minf" => {
                for (mk, mp) in iter_mp4_boxes(payload) {
                    if &mk == b"stbl" {
                        stbl_payload = Some(mp);
                    }
                }
            }
            _ => {}
        }
    }

    let Some(stbl) = stbl_payload else { return };
    let mut sample_count = 0u64;
    let mut stsd_entry: Option<([u8; 4], &[u8])> = None;

    for (kind, payload) in iter_mp4_boxes(stbl) {
        match &kind {
            b"stsd" => {
                // FullBox (4) + entry_count (4) + first sample entry box
                if payload.len() >= 16 {
                    let entry_size = u32::from_be_bytes(payload[8..12].try_into().unwrap()) as usize;
                    let fourcc: [u8; 4] = payload[12..16].try_into().unwrap();
                    if entry_size >= 8 && 8 + entry_size <= payload.len() {
                        stsd_entry = Some((fourcc, &payload[16..8 + entry_size]));
                    }
                }
            }
            b"stts" => {
                // FullBox (4) + entry_count (4) + entries (count: u32, delta: u32)
                if payload.len() >= 8 {
                    let entries = u32::from_be_bytes(payload[4..8].try_into().unwrap()) as usize;
                    let mut off = 8usize;
                    for _ in 0..entries.min(4096) {
                        if off + 8 > payload.len() {
                            break;
                        }
                        sample_count += u32::from_be_bytes(payload[off..off + 4].try_into().unwrap()) as u64;
                        off += 8;
                    }
                }
            }
            _ => {}
        }
    }

    let track_dur_ms = if mdhd_timescale > 0 {
        (mdhd_duration.saturating_mul(1000)) / mdhd_timescale
    } else {
        0
    };

    if &handler_type == b"vide" && video.is_none() {
        let mut width = tkhd_w;
        let mut height = tkhd_h;
        let mut codec = "Video".to_string();

        if let Some((fourcc, body)) = stsd_entry {
            codec = mp4_video_codec_name(&fourcc);
            // VisualSampleEntry: 6 reserved + 2 data_ref_idx + 16 pre_defined/reserved + 2 width + 2 height
            if body.len() >= 28 {
                let w = u16::from_be_bytes([body[24], body[25]]) as u32;
                let h = u16::from_be_bytes([body[26], body[27]]) as u32;
                if w > 0 && h > 0 {
                    width = w;
                    height = h;
                }
            }
        }

        let fps = if sample_count > 0 && track_dur_ms > 0 {
            Some(sample_count as f64 / (track_dur_ms as f64 / 1000.0))
        } else {
            None
        };

        *video = Some(VideoProperties {
            width,
            height,
            fps,
            codec,
            duration_ms: track_dur_ms,
            bitrate_kbps: None,
        });
    } else if &handler_type == b"soun" && audio.is_none() {
        let mut codec = "Audio".to_string();
        let mut channels = None;
        let mut sample_rate = None;

        if let Some((fourcc, body)) = stsd_entry {
            codec = mp4_audio_codec_name(&fourcc);
            // AudioSampleEntry: 6 reserved + 2 data_ref_idx + 8 reserved + 2 channels + 2 sample_size + 4 pre_def + 4 sample_rate (16.16)
            if body.len() >= 28 {
                let ch = u16::from_be_bytes([body[16], body[17]]);
                let sr = u32::from_be_bytes(body[24..28].try_into().unwrap()) >> 16;
                if ch > 0 {
                    channels = u8::try_from(ch).ok();
                }
                if sr > 0 {
                    sample_rate = Some(sr);
                }
            }
        }

        *audio = Some(AudioProperties {
            duration_ms: track_dur_ms,
            bitrate_kbps: None,
            sample_rate_hz: sample_rate,
            channels,
            bit_depth: None,
            codec,
        });
    }
}

fn mp4_video_codec_name(fourcc: &[u8; 4]) -> String {
    match fourcc {
        b"avc1" | b"avc3" => "H.264 / AVC".to_string(),
        b"hvc1" | b"hev1" => "H.265 / HEVC".to_string(),
        b"av01" => "AV1".to_string(),
        b"vp09" => "VP9".to_string(),
        b"vp08" => "VP8".to_string(),
        b"mp4v" => "MPEG-4 Visual".to_string(),
        _ => String::from_utf8_lossy(fourcc).trim().to_string(),
    }
}

fn mp4_audio_codec_name(fourcc: &[u8; 4]) -> String {
    match fourcc {
        b"mp4a" => "AAC".to_string(),
        b"alac" => "ALAC (Apple Lossless)".to_string(),
        b"Opus" => "Opus".to_string(),
        b"fLaC" => "FLAC".to_string(),
        b"ac-3" => "Dolby Digital (AC-3)".to_string(),
        b"ec-3" => "Dolby Digital Plus (E-AC-3)".to_string(),
        _ => String::from_utf8_lossy(fourcc).trim().to_string(),
    }
}

fn parse_mp4_ilst(ilst: &[u8], tags: &mut TagFields, cover_art: &mut Option<CoverArt>) {
    tags.tag_types.push("MP4 iTunes".to_string());
    for (atom, body) in iter_mp4_boxes(ilst) {
        for (dk, dp) in iter_mp4_boxes(body) {
            if &dk != b"data" || dp.len() < 8 {
                continue;
            }
            let val = &dp[8..];
            let as_utf8 = || {
                let s = String::from_utf8_lossy(val).into_owned();
                if s.is_empty() { None } else { Some(s) }
            };
            match &atom {
                b"\xa9nam" => tags.title = as_utf8(),
                b"\xa9ART" => tags.artist = as_utf8(),
                b"\xa9alb" => tags.album = as_utf8(),
                b"aART" => tags.album_artist = as_utf8(),
                b"\xa9day" => tags.year = as_utf8(),
                b"\xa9gen" => tags.genre = as_utf8(),
                b"\xa9cmt" => tags.comment = as_utf8(),
                b"\xa9wrt" => tags.composer = as_utf8(),
                b"cprt" => tags.copyright = as_utf8(),
                b"\xa9too" => tags.encoder = as_utf8(),
                b"trkn" if val.len() >= 6 => {
                    let t = u16::from_be_bytes([val[2], val[3]]) as u32;
                    let tot = u16::from_be_bytes([val[4], val[5]]) as u32;
                    if t > 0 { tags.track = Some(t); }
                    if tot > 0 { tags.track_total = Some(tot); }
                }
                b"disk" if val.len() >= 6 => {
                    let d = u16::from_be_bytes([val[2], val[3]]) as u32;
                    let tot = u16::from_be_bytes([val[4], val[5]]) as u32;
                    if d > 0 { tags.disc = Some(d); }
                    if tot > 0 { tags.disc_total = Some(tot); }
                }
                b"covr" if cover_art.is_none() && !val.is_empty() && val.len() <= MAX_COVER_ART_BYTES => {
                    *cover_art = Some(CoverArt::from_bytes(val.to_vec(), None));
                }
                _ => {}
            }
        }
    }
}

// ============================================================================
// MKV / WebM (EBML / Matroska)
// ============================================================================

pub fn read_mkv_video<R: Read + Seek>(
    mut reader: R,
    file_size: u64,
    is_webm: bool,
) -> Result<MediaMetadata> {
    reader.seek(SeekFrom::Start(0))?;

    let mut video: Option<VideoProperties> = None;
    let mut audio: Option<AudioProperties> = None;
    let mut tags = TagFields::default();
    let mut cover_art: Option<CoverArt> = None;
    let mut timestamp_scale = 1_000_000u64; // default 1ms in ns
    let mut raw_duration = 0.0f64;

    // Validate EBML header (0x1A45DFA3)
    let (id, size) = read_ebml_header(&mut reader)?
        .ok_or_else(|| MetaError::InvalidFormat("Not a valid EBML/Matroska file".into()))?;
    if id != 0x1A45DFA3 {
        return Err(MetaError::InvalidFormat("Missing EBML magic header".into()));
    }
    reader.seek(SeekFrom::Current(size as i64))?;

    // Expect Segment (0x18538067)
    let Some((seg_id, seg_size)) = read_ebml_header(&mut reader)? else {
        return Err(MetaError::InvalidFormat("Missing Matroska Segment".into()));
    };
    if seg_id != 0x18538067 {
        return Err(MetaError::InvalidFormat("Unexpected top-level EBML element".into()));
    }
    let seg_start = reader.stream_position()?;
    let seg_end = seg_start.saturating_add(seg_size).min(file_size);

    let mut visited_elements = 0usize;
    while reader.stream_position()? < seg_end && visited_elements < 256 {
        visited_elements += 1;
        let Some((el_id, el_size)) = read_ebml_header(&mut reader)? else {
            break;
        };
        let body_start = reader.stream_position()?;
        let body_end = body_start.saturating_add(el_size).min(seg_end);

        match el_id {
            0x1549A966 => {
                // Info
                if el_size <= MAX_ATOM_BUFFER {
                    let mut buf = vec![0u8; el_size as usize];
                    reader.read_exact(&mut buf)?;
                    parse_mkv_info(&buf, &mut timestamp_scale, &mut raw_duration, &mut tags);
                }
            }
            0x1654AE6B => {
                // Tracks
                if el_size <= MAX_ATOM_BUFFER {
                    let mut buf = vec![0u8; el_size as usize];
                    reader.read_exact(&mut buf)?;
                    parse_mkv_tracks(&buf, &mut video, &mut audio);
                }
            }
            0x1254C367 => {
                // Tags
                if el_size <= MAX_ATOM_BUFFER {
                    let mut buf = vec![0u8; el_size as usize];
                    reader.read_exact(&mut buf)?;
                    parse_mkv_tags(&buf, &mut tags);
                }
            }
            0x1941A469 => {
                // Attachments (cover art!)
                if el_size <= MAX_ATOM_BUFFER && cover_art.is_none() {
                    let mut buf = vec![0u8; el_size as usize];
                    reader.read_exact(&mut buf)?;
                    cover_art = parse_mkv_attachments(&buf);
                }
            }
            0x1F43B675 => {
                // Cluster (media frames start here — stop immediately to stay fast!)
                break;
            }
            _ => {}
        }

        if reader.seek(SeekFrom::Start(body_end)).is_err() {
            break;
        }
    }

    let duration_ms = ((raw_duration * (timestamp_scale as f64)) / 1_000_000.0) as u64;
    if let Some(ref mut v) = video {
        v.duration_ms = duration_ms;
        if duration_ms > 0 && file_size > 0 {
            v.bitrate_kbps = Some(((file_size * 8) / duration_ms) as u32);
        }
    }
    if let Some(ref mut a) = audio {
        a.duration_ms = duration_ms;
        if video.is_none() && duration_ms > 0 && file_size > 0 {
            a.bitrate_kbps = Some(((file_size * 8) / duration_ms) as u32);
        }
    }
    tags.tag_types.push(if is_webm {
        "WebM / Matroska".to_string()
    } else {
        "Matroska".to_string()
    });

    Ok(MediaMetadata {
        format: if is_webm {
            MediaFormat::Webm
        } else {
            MediaFormat::Mkv
        },
        tags,
        audio,
        video,
        cover_art,
        writable: false,
        file_size,
    })
}

fn read_vint<R: Read>(reader: &mut R, keep_marker: bool) -> Result<Option<(u64, usize)>> {
    let mut first = [0u8; 1];
    if reader.read(&mut first)? == 0 {
        return Ok(None);
    }
    let b = first[0];
    if b == 0 {
        return Ok(None);
    }
    let leading_zeros = b.leading_zeros() as usize;
    let width = leading_zeros + 1;
    if width > 8 {
        return Ok(None);
    }
    let mut val = if keep_marker {
        b as u64
    } else {
        let mask = (1u8 << (7 - leading_zeros)) - 1;
        (b & mask) as u64
    };
    for _ in 1..width {
        let mut next = [0u8; 1];
        reader.read_exact(&mut next)?;
        val = (val << 8) | (next[0] as u64);
    }
    Ok(Some((val, width)))
}

fn read_ebml_header<R: Read>(reader: &mut R) -> Result<Option<(u64, u64)>> {
    let Some((id, _)) = read_vint(reader, true)? else {
        return Ok(None);
    };
    let Some((size, width)) = read_vint(reader, false)? else {
        return Ok(None);
    };
    // Unknown-size sentinel (all data bits 1)
    let unknown_sentinel = (1u64 << (7 * width)) - 1;
    let effective_size = if size == unknown_sentinel {
        u64::MAX / 2
    } else {
        size
    };
    Ok(Some((id, effective_size)))
}

fn iter_ebml_slice(mut data: &[u8]) -> Vec<(u64, &[u8])> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let mut cursor = std::io::Cursor::new(data);
        let Ok(Some((id, size))) = read_ebml_header(&mut cursor) else {
            break;
        };
        let pos = cursor.position() as usize;
        let len = (size as usize).min(data.len().saturating_sub(pos));
        out.push((id, &data[pos..pos + len]));
        data = &data[pos + len..];
    }
    out
}

fn ebml_uint(bytes: &[u8]) -> u64 {
    let mut v = 0u64;
    for &b in bytes.iter().take(8) {
        v = (v << 8) | (b as u64);
    }
    v
}

fn ebml_float(bytes: &[u8]) -> f64 {
    match bytes.len() {
        4 => f32::from_be_bytes(bytes.try_into().unwrap()) as f64,
        8 => f64::from_be_bytes(bytes.try_into().unwrap()),
        _ => 0.0,
    }
}

fn parse_mkv_info(
    buf: &[u8],
    timestamp_scale: &mut u64,
    raw_duration: &mut f64,
    tags: &mut TagFields,
) {
    for (id, body) in iter_ebml_slice(buf) {
        match id {
            0x2AD7B1 => *timestamp_scale = ebml_uint(body),
            0x4489 => *raw_duration = ebml_float(body),
            0x7BA9 => {
                let s = String::from_utf8_lossy(body).trim_end_matches('\0').to_string();
                if !s.is_empty() {
                    tags.title = Some(s);
                }
            }
            0x4D80 | 0x5741 => {
                if tags.encoder.is_none() {
                    let s = String::from_utf8_lossy(body).trim_end_matches('\0').to_string();
                    if !s.is_empty() {
                        tags.encoder = Some(s);
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_mkv_tracks(
    buf: &[u8],
    video: &mut Option<VideoProperties>,
    audio: &mut Option<AudioProperties>,
) {
    for (id, entry) in iter_ebml_slice(buf) {
        if id != 0xAE {
            continue;
        }
        let mut track_type = 0u64;
        let mut codec_id = String::new();
        let mut default_dur_ns = 0u64;
        let mut v_width = 0u32;
        let mut v_height = 0u32;
        let mut a_rate = None;
        let mut a_ch = None;
        let mut a_depth = None;

        for (tid, tbody) in iter_ebml_slice(entry) {
            match tid {
                0x83 => track_type = ebml_uint(tbody),
                0x86 => codec_id = String::from_utf8_lossy(tbody).trim_end_matches('\0').to_string(),
                0x23E383 => default_dur_ns = ebml_uint(tbody),
                0xE0 => {
                    // Video settings
                    for (vid, vbody) in iter_ebml_slice(tbody) {
                        match vid {
                            0xB0 => v_width = ebml_uint(vbody) as u32,
                            0xBA => v_height = ebml_uint(vbody) as u32,
                            _ => {}
                        }
                    }
                }
                0xE1 => {
                    // Audio settings
                    for (aid, abody) in iter_ebml_slice(tbody) {
                        match aid {
                            0xB5 => {
                                let r = ebml_float(abody) as u32;
                                if r > 0 { a_rate = Some(r); }
                            }
                            0x9F => {
                                let c = ebml_uint(abody);
                                if c > 0 { a_ch = u8::try_from(c).ok(); }
                            }
                            0x6264 => {
                                let d = ebml_uint(abody);
                                if d > 0 { a_depth = u8::try_from(d).ok(); }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }

        if track_type == 1 && video.is_none() {
            let fps = if default_dur_ns > 0 {
                Some(1_000_000_000.0 / default_dur_ns as f64)
            } else {
                None
            };
            *video = Some(VideoProperties {
                width: v_width,
                height: v_height,
                fps,
                codec: mkv_codec_friendly(&codec_id),
                duration_ms: 0,
                bitrate_kbps: None,
            });
        } else if track_type == 2 && audio.is_none() {
            *audio = Some(AudioProperties {
                duration_ms: 0,
                bitrate_kbps: None,
                sample_rate_hz: a_rate,
                channels: a_ch,
                bit_depth: a_depth,
                codec: mkv_codec_friendly(&codec_id),
            });
        }
    }
}

fn mkv_codec_friendly(id: &str) -> String {
    match id {
        "V_MPEG4/ISO/AVC" => "H.264 / AVC".to_string(),
        "V_MPEGH/ISO/HEVC" => "H.265 / HEVC".to_string(),
        "V_AV1" => "AV1".to_string(),
        "V_VP9" => "VP9".to_string(),
        "V_VP8" => "VP8".to_string(),
        "A_OPUS" => "Opus".to_string(),
        "A_AAC" | "A_AAC/MPEG4/LC" => "AAC".to_string(),
        "A_FLAC" => "FLAC".to_string(),
        "A_VORBIS" => "Ogg Vorbis".to_string(),
        "A_MPEG/L3" => "MP3".to_string(),
        "A_AC3" => "Dolby Digital (AC-3)".to_string(),
        "A_EAC3" => "E-AC-3".to_string(),
        "A_DTS" => "DTS".to_string(),
        "A_PCM/INT/LIT" => "PCM".to_string(),
        other => other.to_string(),
    }
}

fn parse_mkv_tags(buf: &[u8], tags: &mut TagFields) {
    for (id, tag_body) in iter_ebml_slice(buf) {
        if id != 0x7373 {
            continue;
        }
        for (tid, st_body) in iter_ebml_slice(tag_body) {
            if tid != 0x67C8 {
                continue;
            }
            let mut name = String::new();
            let mut val = String::new();
            for (sid, sbody) in iter_ebml_slice(st_body) {
                match sid {
                    0x45A3 => name = String::from_utf8_lossy(sbody).to_ascii_uppercase(),
                    0x4487 => val = String::from_utf8_lossy(sbody).into_owned(),
                    _ => {}
                }
            }
            if val.is_empty() {
                continue;
            }
            match name.as_str() {
                "TITLE" if tags.title.is_none() => tags.title = Some(val),
                "ARTIST" => tags.artist = Some(val),
                "ALBUM" => tags.album = Some(val),
                "ALBUM_ARTIST" => tags.album_artist = Some(val),
                "DATE_RELEASED" | "YEAR" => tags.year = Some(val),
                "GENRE" => tags.genre = Some(val),
                "COMMENT" | "DESCRIPTION" => tags.comment = Some(val),
                "COMPOSER" => tags.composer = Some(val),
                "COPYRIGHT" => tags.copyright = Some(val),
                _ => {}
            }
        }
    }
}

fn parse_mkv_attachments(buf: &[u8]) -> Option<CoverArt> {
    for (id, body) in iter_ebml_slice(buf) {
        if id != 0x61A7 {
            continue;
        }
        let mut filename = String::new();
        let mut mime = String::new();
        let mut data: Option<&[u8]> = None;

        for (fid, fbody) in iter_ebml_slice(body) {
            match fid {
                0x466E => filename = String::from_utf8_lossy(fbody).to_ascii_lowercase(),
                0x4660 => mime = String::from_utf8_lossy(fbody).to_ascii_lowercase(),
                0x465C => data = Some(fbody),
                _ => {}
            }
        }

        let is_image = mime.starts_with("image/")
            || filename.ends_with(".jpg")
            || filename.ends_with(".jpeg")
            || filename.ends_with(".png")
            || filename.ends_with(".webp");
        if is_image {
            if let Some(bytes) = data {
                if !bytes.is_empty() && bytes.len() <= MAX_COVER_ART_BYTES {
                    return Some(CoverArt::from_bytes(
                        bytes.to_vec(),
                        if mime.is_empty() { None } else { Some(&mime) },
                    ));
                }
            }
        }
    }
    None
}

// ============================================================================
// AVI (RIFF)
// ============================================================================

pub fn read_avi_video<R: Read + Seek>(mut reader: R, file_size: u64) -> Result<MediaMetadata> {
    reader.seek(SeekFrom::Start(0))?;
    let mut riff_hdr = [0u8; 12];
    reader.read_exact(&mut riff_hdr)?;
    if &riff_hdr[0..4] != b"RIFF" || &riff_hdr[8..12] != b"AVI " {
        return Err(MetaError::InvalidFormat("Not a valid RIFF AVI file".into()));
    }

    let mut video: Option<VideoProperties> = None;
    let mut audio: Option<AudioProperties> = None;
    let mut tags = TagFields::default();
    let mut avih_dur_ms = 0u64;
    let mut avih_fps = None;
    let mut avih_w = 0u32;
    let mut avih_h = 0u32;

    let mut pos = 12u64;
    while pos + 8 <= file_size {
        reader.seek(SeekFrom::Start(pos))?;
        let mut chdr = [0u8; 8];
        if reader.read_exact(&mut chdr).is_err() {
            break;
        }
        let cid = &chdr[0..4];
        let csize = u32::from_le_bytes(chdr[4..8].try_into().unwrap()) as u64;
        let padded = csize + (csize & 1);

        if cid == b"LIST" && csize >= 4 {
            let mut list_type = [0u8; 4];
            reader.read_exact(&mut list_type)?;
            if &list_type == b"hdrl" && csize <= MAX_ATOM_BUFFER {
                let mut buf = vec![0u8; (csize - 4) as usize];
                reader.read_exact(&mut buf)?;
                parse_avi_hdrl(
                    &buf,
                    &mut avih_w,
                    &mut avih_h,
                    &mut avih_fps,
                    &mut avih_dur_ms,
                    &mut video,
                    &mut audio,
                );
            } else if &list_type == b"INFO" && csize <= 1024 * 1024 {
                let mut buf = vec![0u8; (csize - 4) as usize];
                reader.read_exact(&mut buf)?;
                parse_riff_info(&buf, &mut tags);
            }
            // Skip `movi` immediately via seeking
        }

        pos = pos.saturating_add(8).saturating_add(padded);
    }

    if let Some(ref mut v) = video {
        if v.width == 0 { v.width = avih_w; }
        if v.height == 0 { v.height = avih_h; }
        if v.fps.is_none() { v.fps = avih_fps; }
        if v.duration_ms == 0 { v.duration_ms = avih_dur_ms; }
        if v.duration_ms > 0 && file_size > 0 {
            v.bitrate_kbps = Some(((file_size * 8) / v.duration_ms) as u32);
        }
    } else if avih_w > 0 && avih_h > 0 {
        video = Some(VideoProperties {
            width: avih_w,
            height: avih_h,
            fps: avih_fps,
            codec: "AVI Video".to_string(),
            duration_ms: avih_dur_ms,
            bitrate_kbps: if avih_dur_ms > 0 {
                Some(((file_size * 8) / avih_dur_ms) as u32)
            } else {
                None
            },
        });
    }
    if let Some(ref mut a) = audio {
        if a.duration_ms == 0 {
            a.duration_ms = avih_dur_ms;
        }
    }

    Ok(MediaMetadata {
        format: MediaFormat::Avi,
        tags,
        audio,
        video,
        cover_art: None,
        writable: false,
        file_size,
    })
}

fn parse_avi_hdrl(
    buf: &[u8],
    avih_w: &mut u32,
    avih_h: &mut u32,
    avih_fps: &mut Option<f64>,
    avih_dur_ms: &mut u64,
    video: &mut Option<VideoProperties>,
    audio: &mut Option<AudioProperties>,
) {
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let cid = &buf[pos..pos + 4];
        let csize = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let data_start = pos + 8;
        let data_end = (data_start + csize).min(buf.len());
        let data = &buf[data_start..data_end];

        if cid == b"avih" && data.len() >= 40 {
            let us_per_frame = u32::from_le_bytes(data[0..4].try_into().unwrap()) as u64;
            let total_frames = u32::from_le_bytes(data[16..20].try_into().unwrap()) as u64;
            *avih_w = u32::from_le_bytes(data[32..36].try_into().unwrap());
            *avih_h = u32::from_le_bytes(data[36..40].try_into().unwrap());
            if us_per_frame > 0 {
                *avih_fps = Some(1_000_000.0 / us_per_frame as f64);
                *avih_dur_ms = (total_frames.saturating_mul(us_per_frame)) / 1000;
            }
        } else if cid == b"LIST" && data.len() >= 4 && &data[0..4] == b"strl" {
            parse_avi_strl(&data[4..], video, audio);
        }

        pos = data_start + csize + (csize & 1);
    }
}

fn parse_avi_strl(
    buf: &[u8],
    video: &mut Option<VideoProperties>,
    audio: &mut Option<AudioProperties>,
) {
    let mut stream_type = [0u8; 4];
    let mut handler_fourcc = [0u8; 4];
    let mut fps = None;
    let mut dur_ms = 0u64;

    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let cid = &buf[pos..pos + 4];
        let csize = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let data_start = pos + 8;
        let data_end = (data_start + csize).min(buf.len());
        let data = &buf[data_start..data_end];

        if cid == b"strh" && data.len() >= 36 {
            stream_type.copy_from_slice(&data[0..4]);
            handler_fourcc.copy_from_slice(&data[4..8]);
            let scale = u32::from_le_bytes(data[20..24].try_into().unwrap()) as f64;
            let rate = u32::from_le_bytes(data[24..28].try_into().unwrap()) as f64;
            let length = u32::from_le_bytes(data[32..36].try_into().unwrap()) as f64;
            if scale > 0.0 && rate > 0.0 {
                let r = rate / scale;
                fps = Some(r);
                dur_ms = ((length / r) * 1000.0) as u64;
            }
        } else if cid == b"strf" {
            if &stream_type == b"vids" && data.len() >= 20 && video.is_none() {
                let w = i32::from_le_bytes(data[4..8].try_into().unwrap()).unsigned_abs();
                let h = i32::from_le_bytes(data[8..12].try_into().unwrap()).unsigned_abs();
                let comp: [u8; 4] = data[16..20].try_into().unwrap();
                let fourcc = if comp.iter().all(|&b| b.is_ascii_graphic()) {
                    comp
                } else {
                    handler_fourcc
                };
                *video = Some(VideoProperties {
                    width: w,
                    height: h,
                    fps,
                    codec: String::from_utf8_lossy(&fourcc).trim().to_string(),
                    duration_ms: dur_ms,
                    bitrate_kbps: None,
                });
            } else if &stream_type == b"auds" && data.len() >= 16 && audio.is_none() {
                let fmt = u16::from_le_bytes([data[0], data[1]]);
                let ch = u16::from_le_bytes([data[2], data[3]]);
                let sr = u32::from_le_bytes(data[4..8].try_into().unwrap());
                let avg_bps = u32::from_le_bytes(data[8..12].try_into().unwrap());
                let bits = u16::from_le_bytes([data[14], data[15]]);
                let codec = match fmt {
                    0x0001 => "PCM".to_string(),
                    0x0055 => "MP3".to_string(),
                    0x00FF => "AAC".to_string(),
                    0x2000 => "AC-3".to_string(),
                    _ => format!("Audio (0x{fmt:04X})"),
                };
                *audio = Some(AudioProperties {
                    duration_ms: dur_ms,
                    bitrate_kbps: if avg_bps > 0 { Some((avg_bps * 8) / 1000) } else { None },
                    sample_rate_hz: if sr > 0 { Some(sr) } else { None },
                    channels: u8::try_from(ch).ok(),
                    bit_depth: if bits > 0 { u8::try_from(bits).ok() } else { None },
                    codec,
                });
            }
        }

        pos = data_start + csize + (csize & 1);
    }
}

fn parse_riff_info(buf: &[u8], tags: &mut TagFields) {
    tags.tag_types.push("RIFF INFO".to_string());
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let cid = &buf[pos..pos + 4];
        let csize = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let data_start = pos + 8;
        let data_end = (data_start + csize).min(buf.len());
        let s = String::from_utf8_lossy(&buf[data_start..data_end])
            .trim_end_matches('\0')
            .trim()
            .to_string();
        if !s.is_empty() {
            match cid {
                b"INAM" => tags.title = Some(s),
                b"IART" => tags.artist = Some(s),
                b"IPRD" => tags.album = Some(s),
                b"ICRD" => tags.year = Some(s),
                b"IGNR" => tags.genre = Some(s),
                b"ICMT" => tags.comment = Some(s),
                b"ICOP" => tags.copyright = Some(s),
                b"ISFT" => tags.encoder = Some(s),
                _ => {}
            }
        }
        pos = data_start + csize + (csize & 1);
    }
}
