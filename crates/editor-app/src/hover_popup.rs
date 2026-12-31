//! Out-of-process Windows 11 Rich Hover Popup Daemon (`tagshell.exe --hover-daemon`).
//!
//! Runs completely outside `explorer.exe` with a lightweight system tray icon so it can
//! display a Fluent-style rounded popup showing **cover art + tag metadata + tag versions +
//! codec/bitrate/resolution** when hovering over media files in Explorer — with zero risk
//! of destabilizing Windows Explorer.

use crate::win32_ui::{
    apply_win11_window_style, create_ui_font, decode_cover_hbitmap, dpi_scale, hinstance,
    load_app_icon, to_wide, UiTheme,
};
use core_meta::{AppConfig, HoverPopupMode, MediaFormat, MediaMetadata};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, PCWSTR, VARIANT};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreatePen, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FillRect, GetObjectW, Rectangle, SelectObject, SetBkMode, SetTextColor,
    BITMAP, DT_LEFT, DT_NOPREFIX, DT_WORDBREAK, HBITMAP, HFONT, HGDIOBJ, PAINTSTRUCT, PS_SOLID,
    SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, IServiceProvider, CLSCTX_ALL, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU, VK_SHIFT};
use windows::Win32::UI::Shell::{
    IFolderView2, IPersistFolder2, IShellBrowser, IShellWindows, IWebBrowserApp,
    SHGetPathFromIDListW, ShellWindows, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP,
    NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, SID_STopLevelBrowser,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetAncestor, GetClassNameW, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassExW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu,
    TranslateMessage, WindowFromPoint, CS_DROPSHADOW, CS_HREDRAW, CS_VREDRAW, GA_ROOT,
    GWLP_USERDATA, HMENU, HWND_TOPMOST, IDC_ARROW, MF_SEPARATOR, MF_STRING, MSG, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    WM_APP, WM_COMMAND, WM_DESTROY, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_TRAY_ICON: u32 = WM_APP + 42;
const TIMER_POLL_ID: usize = 1;
const IDM_TRAY_SETTINGS: u32 = 4001;
const IDM_TRAY_TOGGLE: u32 = 4002;
const IDM_TRAY_UPDATE: u32 = 4003;
const IDM_TRAY_EXIT: u32 = 4004;

struct HoverState {
    uia: Option<IUIAutomation>,
    last_pt: POINT,
    dwell_ms: u32,
    visible_path: Option<PathBuf>,
    paused: bool,
    current_meta: Option<(PathBuf, MediaMetadata)>,
    art_bitmap: HBITMAP,
    cache: HashMap<PathBuf, MediaMetadata>,
    theme: UiTheme,
    font_title: HFONT,
    font_body: HFONT,
    nid: NOTIFYICONDATAW,
}

impl Drop for HoverState {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            for obj in [
                HGDIOBJ(self.art_bitmap.0),
                HGDIOBJ(self.font_title.0),
                HGDIOBJ(self.font_body.0),
            ] {
                if !obj.is_invalid() {
                    let _ = DeleteObject(obj);
                }
            }
        }
    }
}

pub fn run_hover_daemon() {
    unsafe {
        // Single-instance guard so starting hover-daemon twice exits quietly
        let _mutex = CreateMutexW(None, false, w!("Local\\TagShellHoverDaemonMutex"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }

        let cfg = AppConfig::load();
        let theme = UiTheme::from_config(&cfg);
        let cls_name = to_wide("TagShellHoverPopupClass");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DROPSHADOW,
            lpfnWndProc: Some(hover_wnd_proc),
            hInstance: hinstance(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(cls_name.as_ptr()),
            w!("TagShell Hover Preview"),
            WS_POPUP,
            0,
            0,
            420,
            170,
            HWND::default(),
            HMENU::default(),
            hinstance(),
            None,
        )
        .unwrap_or_default();

        if hwnd.is_invalid() {
            return;
        }

        apply_win11_window_style(hwnd, theme.is_dark);

        let dpi = GetDpiForWindow(hwnd).max(96);
        let font_title = create_ui_font(dpi, 14, true);
        let font_body = create_ui_font(dpi, 12, false);

        // Register lightweight system tray icon
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: load_app_icon(),
            ..Default::default()
        };
        let tip = "TagShell ホバープレビュー (右クリックでメニュー)";
        for (i, u) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
            nid.szTip[i] = u;
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);

        let uia: Option<IUIAutomation> =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();

        let state = Box::new(HoverState {
            uia,
            last_pt: POINT { x: -1, y: -1 },
            dwell_ms: 0,
            visible_path: None,
            paused: false,
            current_meta: None,
            art_bitmap: HBITMAP::default(),
            cache: HashMap::new(),
            theme,
            font_title,
            font_body,
            nid,
        });
        let ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);

        let _ = SetTimer(hwnd, TIMER_POLL_ID, 120, None);
        crate::updater_ui::maybe_auto_check_updates_async();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn modifier_allowed(mode: HoverPopupMode) -> bool {
    unsafe {
        match mode {
            HoverPopupMode::Off => false,
            HoverPopupMode::Always => true,
            HoverPopupMode::HoldShift => (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0,
            HoverPopupMode::HoldAlt => (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0,
        }
    }
}

unsafe fn get_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut buf) as usize;
    String::from_utf16_lossy(&buf[..len])
}

/// Resolve the active Explorer folder directory for a top-level Explorer window (`CabinetWClass`)
/// or Desktop (`Progman` / `WorkerW`).
unsafe fn explorer_folder_for_root(root_hwnd: HWND) -> Option<PathBuf> {
    let cls = get_window_class(root_hwnd);
    if cls == "Progman" || cls == "WorkerW" {
        return std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Desktop"));
    }
    if cls != "CabinetWClass" && cls != "ExploreWClass" {
        return None;
    }

    let shell_windows: IShellWindows =
        CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
    let count = shell_windows.Count().ok()?;
    for i in 0..count {
        let var = VARIANT::from(i);
        let Ok(disp) = shell_windows.Item(&var) else {
            continue;
        };
        let Ok(web) = disp.cast::<IWebBrowserApp>() else {
            continue;
        };
        let Ok(wb_hwnd) = web.HWND() else {
            continue;
        };
        if wb_hwnd.0 != root_hwnd.0 as isize {
            continue;
        }
        let Ok(sp) = web.cast::<IServiceProvider>() else {
            continue;
        };
        let Ok(browser): windows::core::Result<IShellBrowser> =
            sp.QueryService(&SID_STopLevelBrowser)
        else {
            continue;
        };
        let Ok(view) = browser.QueryActiveShellView() else {
            continue;
        };
        let Ok(fv) = view.cast::<IFolderView2>() else {
            continue;
        };
        let Ok(pf): windows::core::Result<IPersistFolder2> = fv.GetFolder() else {
            continue;
        };
        let Ok(pidl) = pf.GetCurFolder() else {
            continue;
        };
        let mut path_buf = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, &mut path_buf).as_bool();
        windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const c_void));
        if ok {
            let end = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
            return Some(PathBuf::from(String::from_utf16_lossy(&path_buf[..end])));
        }
    }
    None
}

/// Find a matching supported media file inside `dir` given the UIA item display name
/// (handles both "Hide extensions for known file types" ON and OFF).
fn resolve_media_in_dir(dir: &Path, item_name: &str) -> Option<PathBuf> {
    let clean = item_name.trim();
    if clean.is_empty() {
        return None;
    }
    let exact = dir.join(clean);
    if exact.is_file() && MediaFormat::from_path(&exact) != MediaFormat::Unknown {
        return Some(exact);
    }
    // If file extensions are hidden in Explorer, probe supported extensions
    for ext in MediaFormat::all_extensions() {
        let candidate = dir.join(format!("{clean}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

unsafe fn detect_hovered_media(uia: &IUIAutomation, pt: POINT) -> Option<PathBuf> {
    let under = WindowFromPoint(pt);
    if under.is_invalid() {
        return None;
    }
    let root = GetAncestor(under, GA_ROOT);
    let dir = explorer_folder_for_root(root)?;

    let el = uia.ElementFromPoint(pt).ok()?;
    let name = el.CurrentName().ok()?.to_string();
    if let Some(found) = resolve_media_in_dir(&dir, &name) {
        return Some(found);
    }
    // Sometimes the cursor is over a sub-cell (like Artist or Size column) inside a ListItem;
    // walk up 1-2 parent elements via TreeWalker to read the row's item name.
    if let Ok(walker) = uia.ControlViewWalker() {
        let mut cur = el;
        for _ in 0..3 {
            let Ok(parent) = walker.GetParentElement(&cur) else {
                break;
            };
            if let Ok(pname) = parent.CurrentName() {
                if let Some(found) = resolve_media_in_dir(&dir, &pname.to_string()) {
                    return Some(found);
                }
            }
            cur = parent;
        }
    }
    None
}

unsafe fn poll_hover(hwnd: HWND, st: &mut HoverState) {
    if st.paused {
        hide_popup(hwnd, st);
        return;
    }
    let cfg = AppConfig::load();
    if !modifier_allowed(cfg.hover_popup_mode) {
        hide_popup(hwnd, st);
        return;
    }

    let mut pt = POINT::default();
    if GetCursorPos(&mut pt).is_err() {
        return;
    }

    let dx = (pt.x - st.last_pt.x).abs();
    let dy = (pt.y - st.last_pt.y).abs();
    if dx > 6 || dy > 6 {
        st.last_pt = pt;
        st.dwell_ms = 0;
        hide_popup(hwnd, st);
        return;
    }

    st.dwell_ms = st.dwell_ms.saturating_add(120);
    if st.dwell_ms < cfg.hover_delay_ms {
        return;
    }
    if st.visible_path.is_some() {
        return;
    }

    let Some(ref uia) = st.uia else {
        return;
    };
    let Some(media_path) = detect_hovered_media(uia, pt) else {
        return;
    };

    let meta = if let Some(cached) = st.cache.get(&media_path) {
        cached.clone()
    } else {
        let Ok(m) = core_meta::read_metadata(&media_path) else {
            return;
        };
        if st.cache.len() > 64 {
            st.cache.clear();
        }
        st.cache.insert(media_path.clone(), m.clone());
        m
    };

    // Refresh theme & art bitmap
    st.theme = UiTheme::from_config(&cfg);
    apply_win11_window_style(hwnd, st.theme.is_dark);

    if !st.art_bitmap.is_invalid() {
        let _ = DeleteObject(HGDIOBJ(st.art_bitmap.0));
        st.art_bitmap = HBITMAP::default();
    }
    let dpi = GetDpiForWindow(hwnd).max(96);
    let art_px = dpi_scale(118, dpi) as u32;
    if let Some(ref art) = meta.cover_art {
        if let Ok(hbm) = decode_cover_hbitmap(&art.data, art_px) {
            st.art_bitmap = hbm;
        }
    }

    let has_art = !st.art_bitmap.is_invalid();
    let popup_w = dpi_scale(if has_art { 440 } else { 320 }, dpi);
    let popup_h = dpi_scale(164, dpi);

    let screen_w = GetSystemMetrics(SM_CXSCREEN);
    let screen_h = GetSystemMetrics(SM_CYSCREEN);
    let mut px = pt.x + dpi_scale(18, dpi);
    let mut py = pt.y + dpi_scale(18, dpi);
    if px + popup_w > screen_w - 8 {
        px = (pt.x - popup_w - dpi_scale(12, dpi)).max(8);
    }
    if py + popup_h > screen_h - 48 {
        py = (pt.y - popup_h - dpi_scale(12, dpi)).max(8);
    }

    st.visible_path = Some(media_path.clone());
    st.current_meta = Some((media_path, meta));

    let _ = SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        px,
        py,
        popup_w,
        popup_h,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, true);
}

unsafe fn hide_popup(hwnd: HWND, st: &mut HoverState) {
    if st.visible_path.is_some() {
        st.visible_path = None;
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

unsafe fn paint_popup(hwnd: HWND, st: &HoverState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc = RECT::default();
    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);

    let bg = CreateSolidBrush(st.theme.bg);
    FillRect(hdc, &rc, bg);
    let _ = DeleteObject(HGDIOBJ(bg.0));

    // Crisp 1px border
    let pen = CreatePen(PS_SOLID, 1, st.theme.border);
    let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
    let null_brush = windows::Win32::Graphics::Gdi::GetStockObject(
        windows::Win32::Graphics::Gdi::NULL_BRUSH,
    );
    let old_br = SelectObject(hdc, null_brush);
    let _ = Rectangle(hdc, rc.left, rc.top, rc.right, rc.bottom);
    SelectObject(hdc, old_br);
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(HGDIOBJ(pen.0));

    let dpi = GetDpiForWindow(hwnd).max(96);
    let pad = dpi_scale(12, dpi);
    let mut text_x = pad;

    // Draw cover art bitmap if present
    if !st.art_bitmap.is_invalid() {
        let mut bm = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(st.art_bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut BITMAP as *mut c_void),
        ) > 0
        {
            let memdc = CreateCompatibleDC(hdc);
            let old = SelectObject(memdc, HGDIOBJ(st.art_bitmap.0));
            let art_box = dpi_scale(124, dpi);
            let ox = pad + (art_box - bm.bmWidth).max(0) / 2;
            let oy = pad + (art_box - bm.bmHeight).max(0) / 2;
            let _ = BitBlt(hdc, ox, oy, bm.bmWidth, bm.bmHeight, memdc, 0, 0, SRCCOPY);
            SelectObject(memdc, old);
            let _ = DeleteDC(memdc);
            text_x = pad + art_box + dpi_scale(12, dpi);
        }
    }

    if let Some((ref path, ref meta)) = st.current_meta {
        SetBkMode(hdc, TRANSPARENT);

        let title = meta
            .tags
            .title
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });

        let old_font = SelectObject(hdc, HGDIOBJ(st.font_title.0));
        SetTextColor(hdc, st.theme.text);
        let mut trc = RECT {
            left: text_x,
            top: pad,
            right: rc.right - pad,
            bottom: pad + dpi_scale(24, dpi),
        };
        let mut title_w: Vec<u16> = title.encode_utf16().collect();
        DrawTextW(hdc, &mut title_w, &mut trc, DT_LEFT | DT_NOPREFIX);

        // Metadata body lines
        let mut lines = Vec::new();
        if let Some(ref a) = meta.tags.artist {
            if !a.is_empty() {
                lines.push(format!("アーティスト: {a}"));
            }
        }
        if let Some(ref al) = meta.tags.album {
            if !al.is_empty() {
                lines.push(format!("アルバム: {al}"));
            }
        }
        if let Some(ref v) = meta.video {
            lines.push(format!(
                "映像: {} {} {}",
                v.codec,
                v.format_resolution(),
                v.format_fps()
            ));
        }
        if let Some(ref a) = meta.audio {
            let mut parts = vec![a.codec.clone()];
            if let Some(br) = a.bitrate_kbps {
                parts.push(format!("{br} kbps"));
            }
            if let Some(sr) = a.sample_rate_hz {
                parts.push(format!("{sr} Hz"));
            }
            if let Some(bd) = a.bit_depth {
                parts.push(format!("{bd}-bit"));
            }
            lines.push(format!("音声: {}", parts.join(" / ")));
        }
        let dur = meta.duration_ms();
        if dur > 0 {
            lines.push(format!(
                "長さ: {}   タグ: {}",
                core_meta::model::format_duration_ms(dur),
                meta.tags.tag_versions_summary()
            ));
        } else {
            lines.push(format!("タグ: {}", meta.tags.tag_versions_summary()));
        }

        SelectObject(hdc, HGDIOBJ(st.font_body.0));
        SetTextColor(hdc, st.theme.muted);
        let mut brc = RECT {
            left: text_x,
            top: pad + dpi_scale(28, dpi),
            right: rc.right - pad,
            bottom: rc.bottom - pad,
        };
        let mut body_w: Vec<u16> = lines.join("\r\n").encode_utf16().collect();
        DrawTextW(hdc, &mut body_w, &mut brc, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(hdc, old_font);
    }

    let _ = EndPaint(hwnd, &ps);
}

unsafe fn show_tray_menu(hwnd: HWND, paused: bool) {
    let Ok(hmenu) = CreatePopupMenu() else {
        return;
    };
    let s1 = to_wide("TagShell 設定を開く");
    let s2 = to_wide(if paused {
        "ホバープレビューを再開"
    } else {
        "ホバープレビューを一時停止"
    });
    let s_upd = to_wide("アップデートを確認...");
    let s3 = to_wide("ホバープレビューを終了");
    let _ = AppendMenuW(hmenu, MF_STRING, IDM_TRAY_SETTINGS as usize, PCWSTR(s1.as_ptr()));
    let _ = AppendMenuW(hmenu, MF_STRING, IDM_TRAY_TOGGLE as usize, PCWSTR(s2.as_ptr()));
    let _ = AppendMenuW(hmenu, MF_STRING, IDM_TRAY_UPDATE as usize, PCWSTR(s_upd.as_ptr()));
    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(hmenu, MF_STRING, IDM_TRAY_EXIT as usize, PCWSTR(s3.as_ptr()));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(hmenu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(hmenu);
}

unsafe extern "system" fn hover_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == TIMER_POLL_ID {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HoverState;
                if !ptr.is_null() {
                    poll_hover(hwnd, &mut *ptr);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HoverState;
            if !ptr.is_null() {
                paint_popup(hwnd, &*ptr);
            }
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            if lparam.0 as u32 == WM_RBUTTONUP {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HoverState;
                let paused = if !ptr.is_null() { (*ptr).paused } else { false };
                show_tray_menu(hwnd, paused);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u32;
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HoverState;
            match id {
                IDM_TRAY_SETTINGS => {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--settings").spawn();
                    }
                }
                IDM_TRAY_TOGGLE => {
                    if !ptr.is_null() {
                        (*ptr).paused = !(*ptr).paused;
                        if (*ptr).paused {
                            hide_popup(hwnd, &mut *ptr);
                        }
                    }
                }
                IDM_TRAY_UPDATE => {
                    std::thread::spawn(|| {
                        let _ = crate::updater_ui::check_for_updates_interactive(
                            HWND::default(),
                            false,
                        );
                    });
                }
                IDM_TRAY_EXIT => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_POLL_ID);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HoverState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
