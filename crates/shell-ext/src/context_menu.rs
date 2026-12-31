//! Windows 11 Modern Context Menu Handler (`IExplorerCommand`).
//!
//! Registered via Sparse Package (`desktop4:FileExplorerContextMenus`) so it appears
//! directly in the top-level Windows 11 context menu — never buried under "Show more options".
//! Launches the standalone `tagshell.exe` editor out-of-process to keep Explorer fast and stable.

use core_meta::{AppConfig, MediaFormat};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::core::{implement, Error, Result, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, E_FAIL, E_NOTIMPL};
use windows::Win32::System::Com::{CoTaskMemAlloc, IBindCtx};
use windows::Win32::System::Threading::{
    CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IExplorerCommand, IExplorerCommand_Impl, IShellItemArray,
    ECF_DEFAULT, ECS_ENABLED, ECS_HIDDEN, SIGDN_FILESYSPATH,
};

#[implement(IExplorerCommand)]
pub struct TagShellExplorerCommand;

impl TagShellExplorerCommand {
    pub fn new() -> Self {
        Self
    }
}

fn alloc_co_task_wstr(text: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        let mem = CoTaskMemAlloc(bytes) as *mut u16;
        if mem.is_null() {
            return Err(Error::from(windows::Win32::Foundation::E_OUTOFMEMORY));
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), mem, wide.len());
        Ok(PWSTR(mem))
    }
}

fn collect_supported_paths(psiitemarray: Option<&IShellItemArray>) -> Vec<PathBuf> {
    let Some(arr) = psiitemarray else {
        return Vec::new();
    };
    let mut out = Vec::new();
    unsafe {
        let Ok(count) = arr.GetCount() else {
            return out;
        };
        for idx in 0..count {
            let Ok(item) = arr.GetItemAt(idx) else {
                continue;
            };
            let Ok(pwstr) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
                continue;
            };
            let path_str = pwstr.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0 as _));
            if path_str.is_empty() {
                continue;
            }
            let pb = PathBuf::from(&path_str);
            if MediaFormat::from_path(&pb) != MediaFormat::Unknown {
                out.push(pb);
            }
        }
    }
    out
}

pub fn launch_editor_process(paths: &[PathBuf]) -> Result<()> {
    let dll_path = crate::current_dll_path().ok_or_else(|| Error::from(E_FAIL))?;
    let exe_path = dll_path
        .parent()
        .ok_or_else(|| Error::from(E_FAIL))?
        .join("tagshell.exe");

    // If many files are selected, pass them via a temporary response file to avoid the 32KB command-line limit.
    let cmd_line = if paths.len() > 16 {
        let tmp = std::env::temp_dir().join(format!(
            "tagshell_batch_{}.txt",
            std::process::id()
        ));
        let content: String = paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(&tmp, content);
        format!(
            "\"{}\" --files-from \"{}\"",
            exe_path.display(),
            tmp.display()
        )
    } else {
        let mut s = format!("\"{}\"", exe_path.display());
        for p in paths {
            s.push_str(&format!(" \"{}\"", p.display()));
        }
        s
    };

    let mut cmd_wide: Vec<u16> = cmd_line.encode_utf16().chain(Some(0)).collect();
    let exe_wide: Vec<u16> = exe_path.as_os_str().encode_wide().chain(Some(0)).collect();

    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();

    unsafe {
        CreateProcessW(
            PCWSTR(exe_wide.as_ptr()),
            PWSTR(cmd_wide.as_mut_ptr()),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            None,
            &si,
            &mut pi,
        )?;
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
    }
    Ok(())
}

impl IExplorerCommand_Impl for TagShellExplorerCommand_Impl {
    fn GetTitle(&self, psiitemarray: Option<&IShellItemArray>) -> Result<PWSTR> {
        let paths = collect_supported_paths(psiitemarray);
        let label = if paths.len() > 1 {
            format!("TagShell でタグを一括編集 ({}件)", paths.len())
        } else {
            "TagShell でタグを編集".to_string()
        };
        alloc_co_task_wstr(&label)
    }

    fn GetIcon(&self, _psiitemarray: Option<&IShellItemArray>) -> Result<PWSTR> {
        if let Some(dll) = crate::current_dll_path() {
            if let Some(dir) = dll.parent() {
                let exe = dir.join("tagshell.exe");
                return alloc_co_task_wstr(&format!("{},0", exe.display()));
            }
        }
        Err(Error::from(E_NOTIMPL))
    }

    fn GetToolTip(&self, _psiitemarray: Option<&IShellItemArray>) -> Result<PWSTR> {
        alloc_co_task_wstr("音声・動画ファイルのタグとカバーアートを編集します")
    }

    fn GetCanonicalName(&self) -> Result<windows::core::GUID> {
        Ok(crate::clsid::CLSID_EXPLORER_COMMAND)
    }

    fn GetState(&self, psiitemarray: Option<&IShellItemArray>, _foktobeslow: windows::Win32::Foundation::BOOL) -> Result<u32> {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let cfg = AppConfig::load();
            if !cfg.enable_context_menu {
                return Ok(ECS_HIDDEN.0 as u32);
            }
            let paths = collect_supported_paths(psiitemarray);
            if paths.is_empty() {
                Ok(ECS_HIDDEN.0 as u32)
            } else {
                Ok(ECS_ENABLED.0 as u32)
            }
        }));
        match res {
            Ok(inner) => inner,
            Err(_) => Ok(ECS_HIDDEN.0 as u32),
        }
    }

    fn Invoke(
        &self,
        psiitemarray: Option<&IShellItemArray>,
        _pbc: Option<&IBindCtx>,
    ) -> Result<()> {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let paths = collect_supported_paths(psiitemarray);
            if paths.is_empty() {
                return Ok(());
            }
            launch_editor_process(&paths)
        }));
        match res {
            Ok(inner) => inner,
            Err(_) => Err(Error::from(E_FAIL)),
        }
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(Error::from(E_NOTIMPL))
    }
}
