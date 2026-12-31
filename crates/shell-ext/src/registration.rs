//! Safe per-user (`HKCU\Software\Classes`) COM & shell extension registration.
//!
//! Honors `AppConfig` extension allow-lists so users can enable/disable Property Sheet,
//! Rich InfoTip (`IQueryInfo`), Property Handler (Explorer columns / Details pane), and
//! Thumbnail Provider per format without clobbering Windows 11 inbox handlers.

use crate::clsid::*;
use core_meta::{AppConfig, MediaFormat};
use windows::core::{Error, Result, PCWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

const THUMBNAIL_HANDLER_GUID: &str = "{E357FCCD-A995-4576-B01F-234630154E96}";
const QUERY_INFO_HANDLER_GUID: &str = "{00021500-0000-0000-C000-000000000046}";

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn set_reg_sz(root: HKEY, subkey: &str, value_name: Option<&str>, data: &str) -> Result<()> {
    unsafe {
        let mut hkey = HKEY::default();
        let sub_w = to_wide(subkey);
        RegCreateKeyExW(
            root,
            PCWSTR(sub_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()?;

        let val_w = value_name.map(to_wide);
        let data_w = to_wide(data);
        let bytes = std::slice::from_raw_parts(
            data_w.as_ptr() as *const u8,
            data_w.len() * std::mem::size_of::<u16>(),
        );
        let res = RegSetValueExW(
            hkey,
            val_w
                .as_ref()
                .map(|w| PCWSTR(w.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            0,
            REG_SZ,
            Some(bytes),
        )
        .ok();
        let _ = RegCloseKey(hkey);
        res
    }
}

fn set_reg_dword(root: HKEY, subkey: &str, value_name: &str, data: u32) -> Result<()> {
    unsafe {
        let mut hkey = HKEY::default();
        let sub_w = to_wide(subkey);
        RegCreateKeyExW(
            root,
            PCWSTR(sub_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()?;

        let val_w = to_wide(value_name);
        let bytes = data.to_le_bytes();
        let res = RegSetValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            0,
            REG_DWORD,
            Some(&bytes),
        )
        .ok();
        let _ = RegCloseKey(hkey);
        res
    }
}

fn delete_reg_tree(root: HKEY, subkey: &str) {
    let sub_w = to_wide(subkey);
    unsafe {
        let _ = RegDeleteTreeW(root, PCWSTR(sub_w.as_ptr()));
    }
}

fn register_clsid(clsid: &str, friendly_name: &str, dll_path: &str, isolated: bool) -> Result<()> {
    let base = format!("Software\\Classes\\CLSID\\{clsid}");
    set_reg_sz(HKEY_CURRENT_USER, &base, None, friendly_name)?;
    let inproc = format!("{base}\\InprocServer32");
    set_reg_sz(HKEY_CURRENT_USER, &inproc, None, dll_path)?;
    set_reg_sz(HKEY_CURRENT_USER, &inproc, Some("ThreadingModel"), "Apartment")?;
    if isolated {
        set_reg_dword(HKEY_CURRENT_USER, &base, "DisableProcessIsolation", 0)?;
    }
    Ok(())
}

/// Register all enabled TagShell COM servers and shell extension associations from `AppConfig`.
pub fn register_server(config: &AppConfig) -> Result<()> {
    let dll_path = crate::current_dll_path().ok_or_else(|| Error::from(E_FAIL))?;
    let dll_str = dll_path.to_string_lossy();

    unregister_associations_only();

    // 1. Register COM CLSIDs
    register_clsid(CLSID_PROP_SHEET_STR, "TagShell Property Sheet", &dll_str, false)?;
    register_clsid(
        CLSID_EXPLORER_COMMAND_STR,
        "TagShell Explorer Command",
        &dll_str,
        false,
    )?;
    register_clsid(CLSID_PROP_HANDLER_STR, "TagShell Property Handler", &dll_str, true)?;
    register_clsid(
        CLSID_THUMBNAIL_PROVIDER_STR,
        "TagShell Thumbnail Provider",
        &dll_str,
        true,
    )?;
    register_clsid(CLSID_INFOTIP_HANDLER_STR, "TagShell InfoTip Handler", &dll_str, false)?;

    // 2. Register Property Sheet Tab per enabled extension
    for ext in &config.prop_sheet_extensions {
        let dot_ext = format!(".{}", ext.trim_start_matches('.').to_ascii_lowercase());
        let key = format!(
            "Software\\Classes\\SystemFileAssociations\\{dot_ext}\\ShellEx\\PropertySheetHandlers\\TagShell"
        );
        set_reg_sz(HKEY_CURRENT_USER, &key, None, CLSID_PROP_SHEET_STR)?;
    }

    // 3. Register Rich Text Tooltip (IQueryInfo) per enabled extension
    if config.enable_infotip {
        for ext in &config.infotip_extensions {
            let dot_ext = format!(".{}", ext.trim_start_matches('.').to_ascii_lowercase());
            let key = format!(
                "Software\\Classes\\SystemFileAssociations\\{dot_ext}\\ShellEx\\{QUERY_INFO_HANDLER_GUID}"
            );
            set_reg_sz(HKEY_CURRENT_USER, &key, None, CLSID_INFOTIP_HANDLER_STR)?;
        }
    }

    // 4. Register Thumbnail Provider per enabled extension
    for ext in &config.thumbnail_extensions {
        let dot_ext = format!(".{}", ext.trim_start_matches('.').to_ascii_lowercase());
        let key = format!(
            "Software\\Classes\\SystemFileAssociations\\{dot_ext}\\ShellEx\\{THUMBNAIL_HANDLER_GUID}"
        );
        set_reg_sz(HKEY_CURRENT_USER, &key, None, CLSID_THUMBNAIL_PROVIDER_STR)?;
    }

    // 5. Register Property Handler per enabled extension
    for ext in &config.prop_handler_extensions {
        let dot_ext = format!(".{}", ext.trim_start_matches('.').to_ascii_lowercase());
        let ph_key = format!(
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\PropertySystem\\PropertyHandlers\\{dot_ext}"
        );
        let _ = set_reg_sz(HKEY_LOCAL_MACHINE, &ph_key, None, CLSID_PROP_HANDLER_STR);
        let _ = set_reg_sz(HKEY_CURRENT_USER, &ph_key, None, CLSID_PROP_HANDLER_STR);

        let sfa_key = format!("Software\\Classes\\SystemFileAssociations\\{dot_ext}");
        let _ = set_reg_sz(
            HKEY_CURRENT_USER,
            &sfa_key,
            Some("FullDetails"),
            "prop:System.PropGroup.Description;System.Title;System.Music.Artist;System.Music.AlbumTitle;System.Music.AlbumArtist;System.Media.Year;System.Music.TrackNumber;System.Music.Genre;System.Comment;System.PropGroup.Audio;System.Media.Duration;System.Audio.EncodingBitrate;System.Audio.SampleRate;System.Audio.ChannelCount;System.PropGroup.Video;System.Video.FrameWidth;System.Video.FrameHeight;System.Video.FrameRate;System.Video.TotalBitrate",
        );
    }

    // 6. Classic fallback context menu verb
    if config.enable_context_menu {
        if let Some(exe_path) = dll_path.parent().map(|d| d.join("tagshell.exe")) {
            let exe_str = exe_path.to_string_lossy();
            for ext in &config.prop_sheet_extensions {
                let dot_ext = format!(".{}", ext.trim_start_matches('.').to_ascii_lowercase());
                let verb = format!(
                    "Software\\Classes\\SystemFileAssociations\\{dot_ext}\\shell\\TagShellEdit"
                );
                set_reg_sz(HKEY_CURRENT_USER, &verb, None, "TagShell でタグを編集")?;
                set_reg_sz(HKEY_CURRENT_USER, &verb, Some("Icon"), &format!("{exe_str},0"))?;
                let cmd = format!("{verb}\\command");
                set_reg_sz(
                    HKEY_CURRENT_USER,
                    &cmd,
                    None,
                    &format!("\"{exe_str}\" \"%1\""),
                )?;
            }
        }
    }

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

fn unregister_associations_only() {
    for ext in MediaFormat::all_extensions() {
        let dot_ext = format!(".{ext}");
        delete_reg_tree(
            HKEY_CURRENT_USER,
            &format!("Software\\Classes\\SystemFileAssociations\\{dot_ext}\\ShellEx\\PropertySheetHandlers\\TagShell"),
        );
        delete_reg_tree(
            HKEY_CURRENT_USER,
            &format!("Software\\Classes\\SystemFileAssociations\\{dot_ext}\\ShellEx\\{QUERY_INFO_HANDLER_GUID}"),
        );
        delete_reg_tree(
            HKEY_CURRENT_USER,
            &format!("Software\\Classes\\SystemFileAssociations\\{dot_ext}\\ShellEx\\{THUMBNAIL_HANDLER_GUID}"),
        );
        delete_reg_tree(
            HKEY_CURRENT_USER,
            &format!("Software\\Classes\\SystemFileAssociations\\{dot_ext}\\shell\\TagShellEdit"),
        );
        delete_reg_tree(
            HKEY_CURRENT_USER,
            &format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\PropertySystem\\PropertyHandlers\\{dot_ext}"),
        );
    }
}

pub fn unregister_server() -> Result<()> {
    unregister_associations_only();
    for clsid in [
        CLSID_PROP_SHEET_STR,
        CLSID_EXPLORER_COMMAND_STR,
        CLSID_PROP_HANDLER_STR,
        CLSID_THUMBNAIL_PROVIDER_STR,
        CLSID_INFOTIP_HANDLER_STR,
    ] {
        delete_reg_tree(
            HKEY_CURRENT_USER,
            &format!("Software\\Classes\\CLSID\\{clsid}"),
        );
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}
