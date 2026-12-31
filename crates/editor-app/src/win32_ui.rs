//! Shared Win32 native UI helpers: Windows 11 Dark Mode, rounded corners,
//! Per-Monitor DPI scaling, WIC cover art decoding & JPEG optimization,
//! clipboard image import, and common control builders.

use core_meta::{AppConfig, CoverArt, ThemeMode};
use std::ffi::c_void;
use windows::core::{w, Error, Interface, Result, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, E_FAIL, E_OUTOFMEMORY, HGLOBAL, HINSTANCE, HWND, LPARAM, MAX_PATH, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWM_SYSTEMBACKDROP_TYPE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, CreateFontW, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, FF_DONTCARE, FW_NORMAL,
    FW_SEMIBOLD, HBITMAP, HDC, HFONT, OUT_DEFAULT_PRECIS,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{
    CoCreateInstance, CLSCTX_INPROC_SERVER, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};
use windows::Win32::System::SystemServices::SS_LEFT;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::Controls::EM_SETREADONLY;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetDlgItem, GetWindowTextLengthW, GetWindowTextW, LoadIconW, SendMessageW,
    BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, ES_AUTOHSCROLL, ES_AUTOVSCROLL,
    ES_MULTILINE, ES_READONLY, HICON, HMENU, ICON_BIG, ICON_SMALL, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_SETFONT, WM_SETICON, WS_CHILD, WS_EX_CLIENTEDGE, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

#[derive(Debug, Clone, Copy)]
pub struct UiTheme {
    pub is_dark: bool,
    pub bg: COLORREF,
    pub surface: COLORREF,
    pub text: COLORREF,
    pub muted: COLORREF,
    pub border: COLORREF,
}

impl UiTheme {
    pub fn from_config(cfg: &AppConfig) -> Self {
        let is_dark = match cfg.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => is_system_dark(),
        };
        if is_dark {
            Self {
                is_dark: true,
                bg: COLORREF(0x00202020),
                surface: COLORREF(0x002B2B2B),
                text: COLORREF(0x00F3F3F3),
                muted: COLORREF(0x00B4B4B4),
                border: COLORREF(0x00454545),
            }
        } else {
            Self {
                is_dark: false,
                bg: COLORREF(0x00F3F3F3),
                surface: COLORREF(0x00FFFFFF),
                text: COLORREF(0x001A1A1A),
                muted: COLORREF(0x005C5C5C),
                border: COLORREF(0x00CCCCCC),
            }
        }
    }
}

pub fn is_system_dark() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut val = 1u32;
        let mut len = std::mem::size_of::<u32>() as u32;
        let mut kind = REG_VALUE_TYPE::default();
        let ok = RegQueryValueExW(
            hkey,
            w!("AppsUseLightTheme"),
            None,
            Some(&mut kind),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && kind == REG_DWORD && val == 0
    }
}

pub fn apply_win11_window_style(hwnd: HWND, dark: bool) {
    unsafe {
        let dark_val = BOOL::from(dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
        let backdrop = DWM_SYSTEMBACKDROP_TYPE(2); // DWMSBT_MAINWINDOW (Mica)
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const _,
            std::mem::size_of_val(&backdrop) as u32,
        );
        // Apply embedded app icon (resource ID 1) if present
        if let Ok(hicon) = LoadIconW(hinstance(), PCWSTR(1 as *const u16)) {
            if !hicon.is_invalid() {
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(hicon.0 as isize));
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(hicon.0 as isize));
            }
        }
    }
}

pub fn load_app_icon() -> HICON {
    unsafe {
        LoadIconW(hinstance(), PCWSTR(1 as *const u16)).unwrap_or_default()
    }
}

pub fn hinstance() -> HINSTANCE {
    unsafe { GetModuleHandleW(PCWSTR::null()).map(HINSTANCE::from).unwrap_or_default() }
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn dpi_scale(px: i32, dpi: u32) -> i32 {
    (px * dpi as i32 + 48) / 96
}

pub fn create_ui_font(dpi: u32, size_px: i32, bold: bool) -> HFONT {
    let face = to_wide("Yu Gothic UI");
    unsafe {
        CreateFontW(
            -dpi_scale(size_px, dpi),
            0,
            0,
            0,
            if bold { FW_SEMIBOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(face.as_ptr()),
        )
    }
}

pub unsafe fn set_font(ctrl: HWND, font: HFONT) {
    let _ = SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
}

pub unsafe fn create_label(
    parent: HWND,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    font: HFONT,
) -> HWND {
    let cls = to_wide("STATIC");
    let txt = to_wide(text);
    let ctrl = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls.as_ptr()),
        PCWSTR(txt.as_ptr()),
        WS_CHILD | WS_VISIBLE | WINDOW_STYLE(SS_LEFT.0),
        x,
        y,
        w,
        h,
        parent,
        HMENU::default(),
        hinstance(),
        None,
    )
    .unwrap_or_default();
    set_font(ctrl, font);
    ctrl
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn create_edit(
    parent: HWND,
    id: i32,
    value: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    multiline: bool,
    readonly: bool,
    font: HFONT,
) -> HWND {
    let cls = to_wide("EDIT");
    let txt = to_wide(value);
    let mut style = if multiline {
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_VSCROLL
            | WINDOW_STYLE(ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32)
    } else {
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32)
    };
    if readonly {
        style |= WINDOW_STYLE(ES_READONLY as u32);
    }
    let ctrl = CreateWindowExW(
        WS_EX_CLIENTEDGE,
        PCWSTR(cls.as_ptr()),
        PCWSTR(txt.as_ptr()),
        style,
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as isize as *mut c_void),
        hinstance(),
        None,
    )
    .unwrap_or_default();
    set_font(ctrl, font);
    if readonly {
        let _ = SendMessageW(ctrl, EM_SETREADONLY, WPARAM(1), LPARAM(0));
    }
    ctrl
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn create_button(
    parent: HWND,
    id: i32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    default_btn: bool,
    font: HFONT,
) -> HWND {
    let cls = to_wide("BUTTON");
    let txt = to_wide(text);
    let bstyle = if default_btn {
        BS_DEFPUSHBUTTON as u32
    } else {
        BS_PUSHBUTTON as u32
    };
    let ctrl = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls.as_ptr()),
        PCWSTR(txt.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(bstyle),
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as isize as *mut c_void),
        hinstance(),
        None,
    )
    .unwrap_or_default();
    set_font(ctrl, font);
    ctrl
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn create_checkbox(
    parent: HWND,
    id: i32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    checked: bool,
    font: HFONT,
) -> HWND {
    let cls = to_wide("BUTTON");
    let txt = to_wide(text);
    let ctrl = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls.as_ptr()),
        PCWSTR(txt.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as isize as *mut c_void),
        hinstance(),
        None,
    )
    .unwrap_or_default();
    set_font(ctrl, font);
    let _ = SendMessageW(
        ctrl,
        windows::Win32::UI::WindowsAndMessaging::BM_SETCHECK,
        WPARAM(if checked { 1 } else { 0 }),
        LPARAM(0),
    );
    ctrl
}

pub fn get_ctrl_text(parent: HWND, id: i32) -> String {
    unsafe {
        let Ok(ctrl) = GetDlgItem(parent, id) else {
            return String::new();
        };
        let len = GetWindowTextLengthW(ctrl);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(ctrl, &mut buf) as usize;
        String::from_utf16_lossy(&buf[..copied])
    }
}

pub fn is_checked(parent: HWND, id: i32) -> bool {
    unsafe {
        GetDlgItem(parent, id)
            .map(|c| {
                SendMessageW(
                    c,
                    windows::Win32::UI::WindowsAndMessaging::BM_GETCHECK,
                    WPARAM(0),
                    LPARAM(0),
                )
                .0 != 0
            })
            .unwrap_or(false)
    }
}

pub fn open_file_dialog(hwnd: HWND, filter_nul: &str) -> Option<String> {
    let mut buf = vec![0u16; 2048];
    let filter: Vec<u16> = filter_nul.encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    unsafe {
        if !GetOpenFileNameW(&mut ofn).as_bool() {
            return None;
        }
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

pub fn save_file_dialog(hwnd: HWND, filter_nul: &str, default_name: &str) -> Option<String> {
    let mut buf = vec![0u16; 2048];
    for (i, u) in default_name.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[i] = u;
    }
    let filter: Vec<u16> = filter_nul.encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    unsafe {
        if !GetSaveFileNameW(&mut ofn).as_bool() {
            return None;
        }
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// Decode cover art bytes to a 32bpp BGRA HBITMAP for GDI display.
pub fn decode_cover_hbitmap(image_bytes: &[u8], max_edge: u32) -> Result<HBITMAP> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(image_bytes)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let mut sw = 0u32;
        let mut sh = 0u32;
        frame.GetSize(&mut sw, &mut sh)?;
        if sw == 0 || sh == 0 {
            return Err(Error::from(E_FAIL));
        }
        let max_px = max_edge.clamp(32, 512);
        let (dw, dh) = if sw >= sh {
            let w = max_px.min(sw);
            let h = ((sh as u64 * w as u64) / sw as u64).max(1) as u32;
            (w, h)
        } else {
            let h = max_px.min(sh);
            let w = ((sw as u64 * h as u64) / sh as u64).max(1) as u32;
            (w, h)
        };
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, dw, dh, WICBitmapInterpolationModeFant)?;
        let conv = factory.CreateFormatConverter()?;
        conv.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dw as i32,
                biHeight: -(dh as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(HDC::default(), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
        if hbm.is_invalid() || bits.is_null() {
            return Err(Error::from(E_OUTOFMEMORY));
        }
        let stride = dw * 4;
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (stride * dh) as usize);
        conv.CopyPixels(std::ptr::null(), stride, dst)?;
        Ok(hbm)
    }
}

/// Optimize and downscale cover art to fit within `max_edge x max_edge` as compact JPEG via WIC.
pub fn optimize_cover_art(art: CoverArt, max_edge: u32, quality: u8) -> CoverArt {
    let Ok(bytes) = encode_resized_jpeg_wic(&art.data, max_edge, quality) else {
        return art;
    };
    if bytes.is_empty() {
        return art;
    }
    // Keep original if it was already smaller and within dimensions
    let within_dim = match (art.width, art.height) {
        (Some(w), Some(h)) => w <= max_edge && h <= max_edge,
        _ => false,
    };
    if within_dim && art.data.len() <= bytes.len() && art.mime_type == "image/jpeg" {
        return art;
    }
    CoverArt::from_bytes(bytes, Some("image/jpeg"))
}

fn encode_resized_jpeg_wic(image_bytes: &[u8], max_edge: u32, _quality: u8) -> Result<Vec<u8>> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let in_stream = factory.CreateStream()?;
        in_stream.InitializeFromMemory(image_bytes)?;
        let decoder = factory.CreateDecoderFromStream(
            &in_stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let mut sw = 0u32;
        let mut sh = 0u32;
        frame.GetSize(&mut sw, &mut sh)?;
        if sw == 0 || sh == 0 {
            return Err(Error::from(E_FAIL));
        }

        let cap = max_edge.clamp(128, 4096);
        let (dw, dh) = if sw <= cap && sh <= cap {
            (sw, sh)
        } else if sw >= sh {
            (cap, ((sh as u64 * cap as u64) / sw as u64).max(1) as u32)
        } else {
            (((sw as u64 * cap as u64) / sh as u64).max(1) as u32, cap)
        };

        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, dw, dh, WICBitmapInterpolationModeFant)?;

        let conv = factory.CreateFormatConverter()?;
        conv.Initialize(
            &scaler,
            &GUID_WICPixelFormat24bppBGR,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;

        let out_stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&out_stream, WICBitmapEncoderNoCache)?;

        let mut enc_frame = None;
        let mut prop_bag = None;
        encoder.CreateNewFrame(&mut enc_frame, &mut prop_bag)?;
        let enc_frame = enc_frame.ok_or_else(|| Error::from(E_FAIL))?;
        enc_frame.Initialize(prop_bag.as_ref())?;
        enc_frame.SetSize(dw, dh)?;
        let mut fmt = GUID_WICPixelFormat24bppBGR;
        enc_frame.SetPixelFormat(&mut fmt)?;
        enc_frame.WriteSource(&conv, std::ptr::null())?;
        enc_frame.Commit()?;
        encoder.Commit()?;

        let mut stat = STATSTG::default();
        out_stream.Stat(&mut stat, STATFLAG_NONAME)?;
        let len = stat.cbSize as usize;
        if len == 0 || len > core_meta::model::MAX_COVER_ART_BYTES {
            return Err(Error::from(E_FAIL));
        }
        let mut out = vec![0u8; len];
        let mut new_pos = 0u64;
        out_stream.Seek(0, STREAM_SEEK_SET, Some(&mut new_pos))?;
        let mut read = 0u32;
        let _ = out_stream.Read(out.as_mut_ptr() as *mut _, len as u32, Some(&mut read));
        out.truncate(read as usize);
        Ok(out)
    }
}

/// Read an image from the Windows clipboard (`PNG`, copied image file via `CF_HDROP`, or `CF_DIB`).
pub fn read_cover_art_from_clipboard(hwnd: HWND) -> Option<CoverArt> {
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return None;
        }
        let result = read_clipboard_image_inner();
        let _ = CloseClipboard();
        result
    }
}

unsafe fn read_clipboard_image_inner() -> Option<CoverArt> {
    // 1. Registered "PNG" clipboard format (used by browsers, Snipping Tool, Paint)
    let png_fmt = RegisterClipboardFormatW(w!("PNG"));
    if png_fmt != 0 && IsClipboardFormatAvailable(png_fmt).is_ok() {
        if let Ok(handle) = GetClipboardData(png_fmt) {
            let hg = HGLOBAL(handle.0);
            let sz = GlobalSize(hg);
            if sz > 0 && sz <= core_meta::model::MAX_COVER_ART_BYTES {
                let ptr = GlobalLock(hg) as *const u8;
                if !ptr.is_null() {
                    let bytes = std::slice::from_raw_parts(ptr, sz).to_vec();
                    let _ = GlobalUnlock(hg);
                    return Some(CoverArt::from_bytes(bytes, Some("image/png")));
                }
            }
        }
    }

    // 2. Copied image file (CF_HDROP)
    if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() {
        if let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32) {
            let hdrop = HDROP(handle.0);
            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            if count >= 1 {
                let mut buf = vec![0u16; MAX_PATH as usize * 4];
                let len = DragQueryFileW(hdrop, 0, Some(&mut buf)) as usize;
                if len > 0 {
                    let p = String::from_utf16_lossy(&buf[..len]);
                    if let Ok(bytes) = std::fs::read(&p) {
                        if core_meta::model::detect_image_mime(&bytes).is_some()
                            && bytes.len() <= core_meta::model::MAX_COVER_ART_BYTES
                        {
                            return Some(CoverArt::from_bytes(bytes, None));
                        }
                    }
                }
            }
        }
    }

    // 3. Standard CF_DIB — wrap with 14-byte BITMAPFILEHEADER so WIC decodes cleanly
    if IsClipboardFormatAvailable(CF_DIB.0 as u32).is_ok() {
        if let Ok(handle) = GetClipboardData(CF_DIB.0 as u32) {
            let hg = HGLOBAL(handle.0);
            let sz = GlobalSize(hg);
            if sz >= std::mem::size_of::<BITMAPINFOHEADER>()
                && sz <= core_meta::model::MAX_COVER_ART_BYTES
            {
                let ptr = GlobalLock(hg) as *const u8;
                if !ptr.is_null() {
                    let dib = std::slice::from_raw_parts(ptr, sz);
                    let bih = &*(ptr as *const BITMAPINFOHEADER);
                    let palette_bytes = if bih.biBitCount <= 8 {
                        let colors = if bih.biClrUsed > 0 {
                            bih.biClrUsed
                        } else {
                            1u32 << bih.biBitCount
                        };
                        colors * 4
                    } else if bih.biCompression == 3 {
                        12
                    } else {
                        0
                    };
                    let pixel_offset = 14 + bih.biSize + palette_bytes;
                    let total_size = 14 + sz as u32;
                    let mut bmp = Vec::with_capacity(14 + sz);
                    bmp.extend_from_slice(b"BM");
                    bmp.extend_from_slice(&total_size.to_le_bytes());
                    bmp.extend_from_slice(&0u32.to_le_bytes());
                    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
                    bmp.extend_from_slice(dib);
                    let _ = GlobalUnlock(hg);

                    // Convert BMP to compact JPEG via WIC
                    if let Ok(jpeg) = encode_resized_jpeg_wic(&bmp, 2048, 92) {
                        return Some(CoverArt::from_bytes(jpeg, Some("image/jpeg")));
                    }
                    return Some(CoverArt::from_bytes(bmp, Some("image/bmp")));
                }
            }
        }
    }

    None
}

/// Invoke `DllRegisterServer` or `DllUnregisterServer` in the sibling `tagshell_ext.dll`.
pub fn invoke_shell_ext_registration(register: bool) -> std::result::Result<(), String> {
    let exe_dir = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or_else(|| "Cannot resolve executable directory".to_string())?
        .to_path_buf();
    let dll_path = exe_dir.join("tagshell_ext.dll");
    if !dll_path.is_file() {
        return Err(format!("tagshell_ext.dll が見つかりません: {}", dll_path.display()));
    }
    let wide = to_wide(&dll_path.to_string_lossy());
    unsafe {
        let hmod = LoadLibraryW(PCWSTR(wide.as_ptr())).map_err(|e| e.to_string())?;
        let proc_name = if register {
            windows::core::s!("DllRegisterServer")
        } else {
            windows::core::s!("DllUnregisterServer")
        };
        let Some(func) = GetProcAddress(hmod, proc_name) else {
            let _ = windows::Win32::Foundation::FreeLibrary(hmod);
            return Err("DLL エクスポート関数が見つかりません".to_string());
        };
        type RegFn = unsafe extern "system" fn() -> windows::core::HRESULT;
        let reg_fn: RegFn = std::mem::transmute(func);
        let hr = reg_fn();
        let _ = windows::Win32::Foundation::FreeLibrary(hmod);
        if hr.is_ok() {
            Ok(())
        } else {
            Err(format!("シェル拡張の登録処理に失敗しました (HRESULT: 0x{:08X})", hr.0 as u32))
        }
    }
}

#[allow(dead_code)]
fn _keep_interface_trait<T: Interface>() {}
