//! `tagshell_ext.dll` — Windows 11 Native COM Shell Extension for TagShell.
//!
//! Exports standard COM entry points (`DllGetClassObject`, `DllCanUnloadNow`,
//! `DllRegisterServer`, `DllUnregisterServer`) with panic-catching FFI guards so
//! `explorer.exe` is never brought down by unexpected failures.

#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

#[cfg(windows)]
pub mod clsid;
#[cfg(windows)]
pub mod context_menu;
#[cfg(windows)]
pub mod infotip;
#[cfg(windows)]
pub mod prop_handler;
#[cfg(windows)]
pub mod prop_sheet;
#[cfg(windows)]
pub mod registration;
#[cfg(windows)]
pub mod stream_reader;
#[cfg(windows)]
pub mod theme;
#[cfg(windows)]
pub mod thumbnail;
#[cfg(windows)]
pub mod wic;

#[cfg(windows)]
mod com_entry {
    use crate::clsid::*;
    use crate::context_menu::TagShellExplorerCommand;
    use crate::infotip::TagShellInfoTip;
    use crate::prop_handler::TagShellPropertyHandler;
    use crate::prop_sheet::TagShellPropSheet;
    use crate::thumbnail::TagShellThumbnailProvider;
    use core_meta::AppConfig;
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
    use windows::core::{implement, Error, IUnknown, Interface, Result, GUID, HRESULT};
    use windows::Win32::Foundation::{
        BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, HINSTANCE,
        HMODULE, MAX_PATH, S_FALSE, S_OK,
    };
    use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
    use windows::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW};
    use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

    static DLL_INSTANCE: AtomicIsize = AtomicIsize::new(0);
    static LOCK_COUNT: AtomicUsize = AtomicUsize::new(0);

    pub fn dll_hinstance() -> HINSTANCE {
        HINSTANCE(DLL_INSTANCE.load(Ordering::Relaxed) as *mut c_void)
    }

    pub fn current_dll_path() -> Option<PathBuf> {
        let hmod = HMODULE(DLL_INSTANCE.load(Ordering::Relaxed) as *mut c_void);
        if hmod.is_invalid() {
            return None;
        }
        let mut buf = vec![0u16; MAX_PATH as usize * 4];
        let len = unsafe { GetModuleFileNameW(hmod, &mut buf) } as usize;
        if len == 0 {
            return None;
        }
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
    }

    #[derive(Clone, Copy)]
    enum HandlerKind {
        PropSheet,
        ExplorerCommand,
        PropHandler,
        ThumbnailProvider,
        InfoTip,
    }

    #[implement(IClassFactory)]
    struct TagShellClassFactory {
        kind: HandlerKind,
    }

    impl IClassFactory_Impl for TagShellClassFactory_Impl {
        fn CreateInstance(
            &self,
            punkouter: Option<&IUnknown>,
            riid: *const GUID,
            ppvobject: *mut *mut c_void,
        ) -> Result<()> {
            if ppvobject.is_null() || riid.is_null() {
                return Err(Error::from(E_POINTER));
            }
            unsafe {
                *ppvobject = std::ptr::null_mut();
            }
            if punkouter.is_some() {
                return Err(Error::from(CLASS_E_NOAGGREGATION));
            }

            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let unk: IUnknown = match self.kind {
                    HandlerKind::PropSheet => TagShellPropSheet::new().into(),
                    HandlerKind::ExplorerCommand => TagShellExplorerCommand::new().into(),
                    HandlerKind::PropHandler => TagShellPropertyHandler::new().into(),
                    HandlerKind::ThumbnailProvider => TagShellThumbnailProvider::new().into(),
                    HandlerKind::InfoTip => TagShellInfoTip::new().into(),
                };
                unsafe { unk.query(riid, ppvobject).ok() }
            }));

            match res {
                Ok(inner) => inner,
                Err(_) => Err(Error::from(E_FAIL)),
            }
        }

        fn LockServer(&self, flock: BOOL) -> Result<()> {
            if flock.as_bool() {
                LOCK_COUNT.fetch_add(1, Ordering::SeqCst);
            } else {
                LOCK_COUNT.fetch_sub(1, Ordering::SeqCst);
            }
            Ok(())
        }
    }

    #[no_mangle]
    pub extern "system" fn DllMain(
        hinst: HINSTANCE,
        reason: u32,
        _reserved: *mut c_void,
    ) -> BOOL {
        if reason == DLL_PROCESS_ATTACH {
            DLL_INSTANCE.store(hinst.0 as isize, Ordering::SeqCst);
            unsafe {
                let _ = DisableThreadLibraryCalls(HMODULE(hinst.0));
            }
        }
        BOOL(1)
    }

    #[no_mangle]
    pub unsafe extern "system" fn DllGetClassObject(
        rclsid: *const GUID,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        if ppv.is_null() || rclsid.is_null() || riid.is_null() {
            return E_POINTER;
        }
        *ppv = std::ptr::null_mut();

        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let clsid = *rclsid;
            let kind = if clsid == CLSID_PROP_SHEET {
                HandlerKind::PropSheet
            } else if clsid == CLSID_EXPLORER_COMMAND {
                HandlerKind::ExplorerCommand
            } else if clsid == CLSID_PROP_HANDLER {
                HandlerKind::PropHandler
            } else if clsid == CLSID_THUMBNAIL_PROVIDER {
                HandlerKind::ThumbnailProvider
            } else if clsid == CLSID_INFOTIP_HANDLER {
                HandlerKind::InfoTip
            } else {
                return CLASS_E_CLASSNOTAVAILABLE;
            };

            let factory: IClassFactory = TagShellClassFactory { kind }.into();
            factory.query(riid, ppv)
        }));

        res.unwrap_or(E_FAIL)
    }

    #[no_mangle]
    pub extern "system" fn DllCanUnloadNow() -> HRESULT {
        if LOCK_COUNT.load(Ordering::SeqCst) == 0 {
            S_OK
        } else {
            S_FALSE
        }
    }

    #[no_mangle]
    pub extern "system" fn DllRegisterServer() -> HRESULT {
        let res = std::panic::catch_unwind(|| {
            let cfg = AppConfig::load();
            match crate::registration::register_server(&cfg) {
                Ok(()) => S_OK,
                Err(e) => e.code(),
            }
        });
        res.unwrap_or(E_FAIL)
    }

    #[no_mangle]
    pub extern "system" fn DllUnregisterServer() -> HRESULT {
        let res = std::panic::catch_unwind(|| match crate::registration::unregister_server() {
            Ok(()) => S_OK,
            Err(e) => e.code(),
        });
        res.unwrap_or(E_FAIL)
    }
}

#[cfg(windows)]
pub use com_entry::{current_dll_path, dll_hinstance};
