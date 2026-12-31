//! Windows Explorer Rich Text Tooltip Handler (`IQueryInfo` + `IPersistFile`).
//!
//! Displays mp3infp-style multi-line metadata tooltips (title, artist, album, tag versions,
//! codec, bitrate, sample rate, resolution/FPS, duration, and cover art size) when hovering
//! over supported audio/video files in Explorer.

use crate::clsid::CLSID_INFOTIP_HANDLER;
use core_meta::{AppConfig, MediaFormat};
use std::path::PathBuf;
use std::sync::Mutex;
use windows::core::{implement, Error, Result, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, E_FAIL, E_NOTIMPL, E_OUTOFMEMORY, S_FALSE};
use windows::Win32::System::Com::{
    CoTaskMemAlloc, IPersist, IPersistFile, IPersistFile_Impl, IPersist_Impl, STGM,
};
use windows::Win32::UI::Shell::{IQueryInfo, IQueryInfo_Impl};

#[implement(IPersist, IPersistFile, IQueryInfo)]
pub struct TagShellInfoTip {
    file_path: Mutex<Option<PathBuf>>,
}

impl TagShellInfoTip {
    pub fn new() -> Self {
        Self {
            file_path: Mutex::new(None),
        }
    }
}

fn alloc_co_task_wstr(text: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        let mem = CoTaskMemAlloc(bytes) as *mut u16;
        if mem.is_null() {
            return Err(Error::from(E_OUTOFMEMORY));
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), mem, wide.len());
        Ok(PWSTR(mem))
    }
}

impl IPersist_Impl for TagShellInfoTip_Impl {
    fn GetClassID(&self) -> Result<GUID> {
        Ok(CLSID_INFOTIP_HANDLER)
    }
}

impl IPersistFile_Impl for TagShellInfoTip_Impl {
    fn IsDirty(&self) -> windows::core::HRESULT {
        S_FALSE
    }

    fn Load(&self, pszfilename: &PCWSTR, _dwmode: STGM) -> Result<()> {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if pszfilename.is_null() {
                return Err(Error::from(E_FAIL));
            }
            let s = unsafe { pszfilename.to_string().map_err(|_| Error::from(E_FAIL))? };
            if let Ok(mut g) = self.file_path.lock() {
                *g = Some(PathBuf::from(s));
            }
            Ok(())
        }));
        match res {
            Ok(inner) => inner,
            Err(_) => Err(Error::from(E_FAIL)),
        }
    }

    fn Save(&self, _pszfilename: &PCWSTR, _fremember: BOOL) -> Result<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn SaveCompleted(&self, _pszfilename: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn GetCurFile(&self) -> Result<PWSTR> {
        Err(Error::from(E_NOTIMPL))
    }
}

impl IQueryInfo_Impl for TagShellInfoTip_Impl {
    fn GetInfoTip(&self, _dwflags: &windows::Win32::UI::Shell::QITIPF_FLAGS) -> Result<PWSTR> {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let cfg = AppConfig::load();
            if !cfg.enable_infotip {
                return Err(Error::from(E_FAIL));
            }
            let path = self
                .file_path
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .ok_or_else(|| Error::from(E_FAIL))?;

            if MediaFormat::from_path(&path) == MediaFormat::Unknown {
                return Err(Error::from(E_FAIL));
            }

            let meta = core_meta::read_metadata(&path).map_err(|_| Error::from(E_FAIL))?;
            let tip = meta.format_infotip();
            if tip.is_empty() {
                return Err(Error::from(E_FAIL));
            }
            alloc_co_task_wstr(&tip)
        }));

        match res {
            Ok(inner) => inner,
            Err(_) => Err(Error::from(E_FAIL)),
        }
    }

    fn GetInfoFlags(&self) -> Result<u32> {
        Ok(0)
    }
}
