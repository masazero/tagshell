use crate::error::Result;
use std::path::Path;

/// Captured file timestamps (creation, last access, last write).
/// On Windows, uses native Win32 `GetFileTime`/`SetFileTime` so all three
/// timestamps (including CreationTime) are preserved with 100ns precision.
#[derive(Debug, Clone, Copy)]
pub struct FileTimestamps {
    #[cfg(windows)]
    creation: windows::Win32::Foundation::FILETIME,
    #[cfg(windows)]
    access: windows::Win32::Foundation::FILETIME,
    #[cfg(windows)]
    write: windows::Win32::Foundation::FILETIME,

    #[cfg(not(windows))]
    access: std::time::SystemTime,
    #[cfg(not(windows))]
    write: std::time::SystemTime,
}

impl FileTimestamps {
    #[cfg(windows)]
    pub fn capture(path: &Path) -> Result<Self> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, GetFileTime, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            OPEN_EXISTING,
        };

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let handle: HANDLE = CreateFileW(
                PCWSTR(wide.as_ptr()),
                FILE_READ_ATTRIBUTES.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?;

            let mut creation = FILETIME::default();
            let mut access = FILETIME::default();
            let mut write = FILETIME::default();
            let res = GetFileTime(
                handle,
                Some(&mut creation),
                Some(&mut access),
                Some(&mut write),
            );
            let _ = CloseHandle(handle);
            res.map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?;

            Ok(Self {
                creation,
                access,
                write,
            })
        }
    }

    #[cfg(windows)]
    pub fn restore(&self, path: &Path) -> Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, SetFileTime, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES,
            OPEN_EXISTING,
        };

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let handle: HANDLE = CreateFileW(
                PCWSTR(wide.as_ptr()),
                FILE_WRITE_ATTRIBUTES.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?;

            let res = SetFileTime(
                handle,
                Some(&self.creation),
                Some(&self.access),
                Some(&self.write),
            );
            let _ = CloseHandle(handle);
            res.map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?;
            Ok(())
        }
    }

    #[cfg(not(windows))]
    pub fn capture(path: &Path) -> Result<Self> {
        let meta = std::fs::metadata(path)?;
        Ok(Self {
            access: meta.accessed()?,
            write: meta.modified()?,
        })
    }

    #[cfg(not(windows))]
    pub fn restore(&self, path: &Path) -> Result<()> {
        let file = std::fs::OpenOptions::new().write(true).open(path)?;
        let times = std::fs::FileTimes::new()
            .set_accessed(self.access)
            .set_modified(self.write);
        file.set_times(times)?;
        Ok(())
    }
}
