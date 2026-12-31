//! Windows Explorer Property Handler (`IPropertyStore` + `IInitializeWithStream`).
//!
//! Runs out-of-process in Explorer's isolated host (`dllhost.exe` / `prevhost.exe`) so
//! malformed media files can never crash `explorer.exe`. Exposes standard Windows PKEYs
//! for Details view columns, the Details pane, InfoTips, and Windows Search.

use crate::stream_reader::ComStreamReader;
use core_meta::MediaMetadata;
use std::sync::Mutex;
use windows::core::{implement, Error, Result, PROPVARIANT, PWSTR};
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, E_UNEXPECTED, S_FALSE, S_OK};
use windows::Win32::System::Com::IStream;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Impl, IPropertyStore, IPropertyStoreCapabilities,
    IPropertyStoreCapabilities_Impl, IPropertyStore_Impl, PROPERTYKEY,
};

// Standard Windows Property Keys (fmtid + pid)
const FMTID_SUMMARY: windows::core::GUID =
    windows::core::GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9);
const FMTID_MUSIC: windows::core::GUID =
    windows::core::GUID::from_u128(0x56A3372E_CE9C_11D2_9F0E_006097C686F6);
const FMTID_AUDIO: windows::core::GUID =
    windows::core::GUID::from_u128(0x64440490_4C8B_11D1_8B70_080036B11A03);
const FMTID_VIDEO: windows::core::GUID =
    windows::core::GUID::from_u128(0x64440491_4C8B_11D1_8B70_080036B11A03);
const FMTID_MEDIA: windows::core::GUID =
    windows::core::GUID::from_u128(0x64440492_4C8B_11D1_8B70_080036B11A03);
const FMTID_ALBUM_ARTIST: windows::core::GUID =
    windows::core::GUID::from_u128(0x56A3372E_CE9C_11D2_9F0E_006097C686F6);

const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_SUMMARY, pid: 2 };
const PKEY_COMMENT: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_SUMMARY, pid: 6 };
const PKEY_MUSIC_ARTIST: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_MUSIC, pid: 2 };
const PKEY_MUSIC_ALBUM_TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_MUSIC, pid: 4 };
const PKEY_MEDIA_YEAR: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_MUSIC, pid: 5 };
const PKEY_MUSIC_TRACK_NUMBER: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_MUSIC, pid: 7 };
const PKEY_MUSIC_GENRE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_MUSIC, pid: 11 };
const PKEY_MUSIC_ALBUM_ARTIST: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_ALBUM_ARTIST, pid: 13 };
const PKEY_MUSIC_COMPOSER: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_AUDIO, pid: 19 };
const PKEY_MEDIA_DURATION: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_MEDIA, pid: 3 };
const PKEY_MEDIA_COPYRIGHT: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_MEDIA, pid: 11 };
const PKEY_AUDIO_ENCODING_BITRATE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_AUDIO, pid: 4 };
const PKEY_AUDIO_SAMPLE_RATE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_AUDIO, pid: 5 };
const PKEY_AUDIO_CHANNEL_COUNT: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_AUDIO, pid: 7 };
const PKEY_VIDEO_FRAME_WIDTH: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_VIDEO, pid: 3 };
const PKEY_VIDEO_FRAME_HEIGHT: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_VIDEO, pid: 4 };
const PKEY_VIDEO_FRAME_RATE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_VIDEO, pid: 6 };
const PKEY_VIDEO_TOTAL_BITRATE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_VIDEO, pid: 43 };

struct CachedProps {
    entries: Vec<(PROPERTYKEY, PropValue)>,
}

#[derive(Clone)]
enum PropValue {
    Str(String),
    U32(u32),
    U64(u64),
}

impl PropValue {
    fn to_propvariant(&self) -> PROPVARIANT {
        match self {
            PropValue::Str(s) => PROPVARIANT::from(s.as_str()),
            PropValue::U32(v) => PROPVARIANT::from(*v),
            PropValue::U64(v) => PROPVARIANT::from(*v),
        }
    }
}

#[implement(IInitializeWithStream, IPropertyStore, IPropertyStoreCapabilities)]
pub struct TagShellPropertyHandler {
    cache: Mutex<Option<CachedProps>>,
}

impl TagShellPropertyHandler {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }

    fn build_entries(meta: &MediaMetadata) -> Vec<(PROPERTYKEY, PropValue)> {
        let mut entries = Vec::new();
        if let Some(ref s) = meta.tags.title {
            if !s.is_empty() {
                entries.push((PKEY_TITLE, PropValue::Str(s.clone())));
            }
        }
        if let Some(ref s) = meta.tags.artist {
            if !s.is_empty() {
                entries.push((PKEY_MUSIC_ARTIST, PropValue::Str(s.clone())));
            }
        }
        if let Some(ref s) = meta.tags.album {
            if !s.is_empty() {
                entries.push((PKEY_MUSIC_ALBUM_TITLE, PropValue::Str(s.clone())));
            }
        }
        if let Some(ref s) = meta.tags.album_artist {
            if !s.is_empty() {
                entries.push((PKEY_MUSIC_ALBUM_ARTIST, PropValue::Str(s.clone())));
            }
        }
        if let Some(ref s) = meta.tags.year {
            if let Ok(y) = s.trim().chars().take(4).collect::<String>().parse::<u32>() {
                entries.push((PKEY_MEDIA_YEAR, PropValue::U32(y)));
            }
        }
        if let Some(t) = meta.tags.track {
            entries.push((PKEY_MUSIC_TRACK_NUMBER, PropValue::U32(t)));
        }
        if let Some(ref s) = meta.tags.genre {
            if !s.is_empty() {
                entries.push((PKEY_MUSIC_GENRE, PropValue::Str(s.clone())));
            }
        }
        if let Some(ref s) = meta.tags.comment {
            if !s.is_empty() {
                entries.push((PKEY_COMMENT, PropValue::Str(s.clone())));
            }
        }
        if let Some(ref s) = meta.tags.composer {
            if !s.is_empty() {
                entries.push((PKEY_MUSIC_COMPOSER, PropValue::Str(s.clone())));
            }
        }
        if let Some(ref s) = meta.tags.copyright {
            if !s.is_empty() {
                entries.push((PKEY_MEDIA_COPYRIGHT, PropValue::Str(s.clone())));
            }
        }
        let dur_ms = meta.duration_ms();
        if dur_ms > 0 {
            // System.Media.Duration is in 100-nanosecond units
            entries.push((PKEY_MEDIA_DURATION, PropValue::U64(dur_ms.saturating_mul(10_000))));
        }
        if let Some(ref a) = meta.audio {
            if let Some(br) = a.bitrate_kbps {
                entries.push((PKEY_AUDIO_ENCODING_BITRATE, PropValue::U32(br.saturating_mul(1000))));
            }
            if let Some(sr) = a.sample_rate_hz {
                entries.push((PKEY_AUDIO_SAMPLE_RATE, PropValue::U32(sr)));
            }
            if let Some(ch) = a.channels {
                entries.push((PKEY_AUDIO_CHANNEL_COUNT, PropValue::U32(ch as u32)));
            }
        }
        if let Some(ref v) = meta.video {
            if v.width > 0 {
                entries.push((PKEY_VIDEO_FRAME_WIDTH, PropValue::U32(v.width)));
            }
            if v.height > 0 {
                entries.push((PKEY_VIDEO_FRAME_HEIGHT, PropValue::U32(v.height)));
            }
            if let Some(fps) = v.fps {
                // System.Video.FrameRate is in frames per 1000 seconds
                entries.push((PKEY_VIDEO_FRAME_RATE, PropValue::U32((fps * 1000.0) as u32)));
            }
            if let Some(br) = v.bitrate_kbps {
                entries.push((PKEY_VIDEO_TOTAL_BITRATE, PropValue::U32(br.saturating_mul(1000))));
            }
        }
        entries
    }
}

impl IInitializeWithStream_Impl for TagShellPropertyHandler_Impl {
    fn Initialize(&self, pstream: Option<&IStream>, _grfmode: u32) -> Result<()> {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let stream = pstream.ok_or_else(|| Error::from(E_FAIL))?.clone();
            let reader = ComStreamReader::new(stream).map_err(|_| Error::from(E_FAIL))?;
            let size = reader.file_size();
            let hint = reader.format_hint();
            let meta = core_meta::read_metadata_from_reader(reader, hint, size)
                .map_err(|_| Error::from(E_FAIL))?;

            let entries = TagShellPropertyHandler::build_entries(&meta);
            let mut guard = self.cache.lock().map_err(|_| Error::from(E_UNEXPECTED))?;
            *guard = Some(CachedProps { entries });
            Ok(())
        }));

        match result {
            Ok(inner) => inner,
            Err(_) => Err(Error::from(E_FAIL)),
        }
    }
}

impl IPropertyStore_Impl for TagShellPropertyHandler_Impl {
    fn GetCount(&self) -> Result<u32> {
        let guard = self.cache.lock().map_err(|_| Error::from(E_UNEXPECTED))?;
        Ok(guard.as_ref().map(|c| c.entries.len() as u32).unwrap_or(0))
    }

    fn GetAt(&self, iprop: u32, pkey: *mut PROPERTYKEY) -> Result<()> {
        if pkey.is_null() {
            return Err(Error::from(E_FAIL));
        }
        let guard = self.cache.lock().map_err(|_| Error::from(E_UNEXPECTED))?;
        let Some(cache) = guard.as_ref() else {
            return Err(Error::from(E_UNEXPECTED));
        };
        let Some((key, _)) = cache.entries.get(iprop as usize) else {
            return Err(Error::from(E_FAIL));
        };
        unsafe {
            *pkey = *key;
        }
        Ok(())
    }

    fn GetValue(&self, key: *const PROPERTYKEY) -> Result<PROPVARIANT> {
        if key.is_null() {
            return Err(Error::from(E_FAIL));
        }
        let target = unsafe { *key };
        let guard = self.cache.lock().map_err(|_| Error::from(E_UNEXPECTED))?;
        if let Some(cache) = guard.as_ref() {
            for (k, v) in &cache.entries {
                if k.fmtid == target.fmtid && k.pid == target.pid {
                    return Ok(v.to_propvariant());
                }
            }
        }
        // Per IPropertyStore contract, missing property returns S_OK with VT_EMPTY.
        Ok(PROPVARIANT::default())
    }

    fn SetValue(&self, _key: *const PROPERTYKEY, _propvar: *const PROPVARIANT) -> Result<()> {
        // Inline editing through Explorer Details pane is intentionally disabled here so
        // tag writes go through TagShell's property sheet or editor with timestamp preservation.
        Err(Error::from(E_NOTIMPL))
    }

    fn Commit(&self) -> Result<()> {
        Err(Error::from(E_NOTIMPL))
    }
}

impl IPropertyStoreCapabilities_Impl for TagShellPropertyHandler_Impl {
    fn IsPropertyWritable(&self, _key: *const PROPERTYKEY) -> Result<()> {
        // S_FALSE indicates read-only in Explorer columns/details pane (edits use TagShell UI).
        Err(Error::from(S_FALSE))
    }
}

#[allow(dead_code)]
fn _keep_imports(_: PWSTR) {
    let _ = S_OK;
}
