//! Windows Explorer Cover Art Thumbnail Provider (`IThumbnailProvider` + `IInitializeWithStream`).
//!
//! Runs inside Explorer's process-isolated thumbnail host so malformed audio/video files or
//! corrupt embedded images can never crash `explorer.exe`.

use crate::stream_reader::ComStreamReader;
use crate::wic;
use std::sync::Mutex;
use windows::core::{implement, Error, Result};
use windows::Win32::Foundation::{E_FAIL, E_UNEXPECTED};
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::Com::IStream;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Impl,
};
use windows::Win32::UI::Shell::{
    IThumbnailProvider, IThumbnailProvider_Impl, WTSAT_ARGB, WTS_ALPHATYPE,
};

#[implement(IInitializeWithStream, IThumbnailProvider)]
pub struct TagShellThumbnailProvider {
    art_bytes: Mutex<Option<Vec<u8>>>,
}

impl TagShellThumbnailProvider {
    pub fn new() -> Self {
        Self {
            art_bytes: Mutex::new(None),
        }
    }
}

impl IInitializeWithStream_Impl for TagShellThumbnailProvider_Impl {
    fn Initialize(&self, pstream: Option<&IStream>, _grfmode: u32) -> Result<()> {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let stream = pstream.ok_or_else(|| Error::from(E_FAIL))?.clone();
            let reader = ComStreamReader::new(stream).map_err(|_| Error::from(E_FAIL))?;
            let size = reader.file_size();
            let hint = reader.format_hint();
            let meta = core_meta::read_metadata_from_reader(reader, hint, size)
                .map_err(|_| Error::from(E_FAIL))?;

            let mut guard = self.art_bytes.lock().map_err(|_| Error::from(E_UNEXPECTED))?;
            *guard = meta.cover_art.map(|a| a.data);
            Ok(())
        }));

        match res {
            Ok(inner) => inner,
            Err(_) => Err(Error::from(E_FAIL)),
        }
    }
}

impl IThumbnailProvider_Impl for TagShellThumbnailProvider_Impl {
    fn GetThumbnail(
        &self,
        cx: u32,
        phbmp: *mut HBITMAP,
        pdwalpha: *mut WTS_ALPHATYPE,
    ) -> Result<()> {
        if phbmp.is_null() || pdwalpha.is_null() {
            return Err(Error::from(E_FAIL));
        }

        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let guard = self.art_bytes.lock().map_err(|_| Error::from(E_UNEXPECTED))?;
            let Some(bytes) = guard.as_ref() else {
                return Err(Error::from(E_FAIL));
            };
            let hbm = wic::decode_to_hbitmap(bytes, cx)?;
            unsafe {
                *phbmp = hbm;
                *pdwalpha = WTSAT_ARGB;
            }
            Ok(())
        }));

        match res {
            Ok(inner) => inner,
            Err(_) => Err(Error::from(E_FAIL)),
        }
    }
}
