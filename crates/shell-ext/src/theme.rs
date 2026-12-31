//! Windows 11 Dark/Light theme detection and Win32 control color helpers.

use core_meta::{AppConfig, ThemeMode};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};

#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    pub is_dark: bool,
    pub bg: COLORREF,
    pub surface: COLORREF,
    pub text: COLORREF,
    pub muted_text: COLORREF,
}

impl ThemeColors {
    pub fn current(config: &AppConfig) -> Self {
        let is_dark = match config.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => is_windows_apps_dark_mode(),
        };
        if is_dark {
            Self {
                is_dark: true,
                bg: COLORREF(0x00202020),        // Win11 Dark Mica base (#202020)
                surface: COLORREF(0x002B2B2B),   // Win11 Dark input surface (#2B2B2B)
                text: COLORREF(0x00F3F3F3),      // Light text
                muted_text: COLORREF(0x00AAAAAA),
            }
        } else {
            Self {
                is_dark: false,
                bg: COLORREF(0x00F3F3F3),        // Win11 Light base (#F3F3F3)
                surface: COLORREF(0x00FFFFFF),   // Pure white input surface
                text: COLORREF(0x001A1A1A),
                muted_text: COLORREF(0x005C5C5C),
            }
        }
    }
}

pub fn is_windows_apps_dark_mode() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let mut data = 1u32;
        let mut data_len = std::mem::size_of::<u32>() as u32;
        let mut val_type = REG_VALUE_TYPE::default();
        let res = RegQueryValueExW(
            hkey,
            w!("AppsUseLightTheme"),
            None,
            Some(&mut val_type),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut data_len),
        );
        let _ = RegCloseKey(hkey);
        res.is_ok() && val_type == REG_DWORD && data == 0
    }
}

pub fn apply_immersive_dark_mode(hwnd: HWND, enable: bool) {
    let val: BOOL = BOOL::from(enable);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &val as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}
