//! Pure Win32 Native Settings & Shell Extension Management Window.
//!
//! Allows configuring timestamp preservation, ID3v1 sync, theme mode, context menu,
//! per-extension enablement for Property Sheet / Property Handler / Thumbnail Provider,
//! and one-click COM registration/unregistration.

use crate::win32_ui::{
    apply_win11_window_style, create_button, create_checkbox, create_edit, create_label,
    create_ui_font, dpi_scale, get_ctrl_text, hinstance, invoke_shell_ext_registration, is_checked,
    to_wide, UiTheme,
};
use core_meta::{AppConfig, MediaFormat, ThemeMode};
use std::ffi::c_void;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, MAX_PATH, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, SetBkColor, SetBkMode, SetTextColor, HBRUSH, HDC, HFONT,
    HGDIOBJ, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetDlgItem, GetMessageW,
    GetWindowLongPtrW, IsDialogMessageW, LoadCursorW, MessageBoxW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
    TranslateMessage, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CS_HREDRAW,
    CS_VREDRAW, CW_USEDEFAULT, GWLP_USERDATA, HMENU, IDC_ARROW, MB_ICONERROR, MB_ICONINFORMATION,
    MB_OK, MSG, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DROPFILES, WNDCLASSEXW,
    WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const IDC_CHK_TS: i32 = 3001;
const IDC_CHK_ID3V1: i32 = 3002;
const IDC_CHK_CTX: i32 = 3003;
const IDC_CMB_THEME: i32 = 3004;
const IDC_EDT_SHEET_EXTS: i32 = 3005;
const IDC_EDT_PROP_EXTS: i32 = 3006;
const IDC_EDT_THUMB_EXTS: i32 = 3007;
const IDC_BTN_RESET_SAFE: i32 = 3008;
const IDC_BTN_ENABLE_ALL: i32 = 3009;
const IDC_BTN_APPLY: i32 = 3010;
const IDC_BTN_UNREGISTER: i32 = 3011;
const IDC_BTN_CLOSE: i32 = 3012;

struct SettingsState {
    theme: UiTheme,
    bg_brush: HBRUSH,
    surface_brush: HBRUSH,
    font: HFONT,
    bold_font: HFONT,
}

impl Drop for SettingsState {
    fn drop(&mut self) {
        unsafe {
            for obj in [
                HGDIOBJ(self.bg_brush.0),
                HGDIOBJ(self.surface_brush.0),
                HGDIOBJ(self.font.0),
                HGDIOBJ(self.bold_font.0),
            ] {
                if !obj.is_invalid() {
                    let _ = DeleteObject(obj);
                }
            }
        }
    }
}

fn parse_ext_list(raw: &str) -> Vec<String> {
    raw.split([',', ';', ' '])
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn run_settings() {
    let cfg = AppConfig::load();
    let theme = UiTheme::from_config(&cfg);
    let cls_name = to_wide("TagShellSettingsWindowClass");
    let bg_brush = unsafe { CreateSolidBrush(theme.bg) };
    let surface_brush = unsafe { CreateSolidBrush(theme.surface) };

    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinstance(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: bg_brush,
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);

        let title = to_wide("TagShell — 設定＆シェル拡張管理 (Windows 11)");
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            620,
            510,
            HWND::default(),
            HMENU::default(),
            hinstance(),
            None,
        )
        .unwrap_or_default();

        if hwnd.is_invalid() {
            return;
        }

        let dpi = GetDpiForWindow(hwnd).max(96);
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            hwnd,
            HWND::default(),
            0,
            0,
            dpi_scale(600, dpi),
            dpi_scale(500, dpi),
            windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
        );

        apply_win11_window_style(hwnd, theme.is_dark);
        DragAcceptFiles(hwnd, true);

        let font = create_ui_font(dpi, 13, false);
        let bold_font = create_ui_font(dpi, 14, true);

        let state = Box::new(SettingsState {
            theme,
            bg_brush,
            surface_brush,
            font,
            bold_font,
        });
        let ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);

        build_settings_controls(hwnd, &*ptr, &cfg, dpi);
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

unsafe fn build_settings_controls(hwnd: HWND, st: &SettingsState, cfg: &AppConfig, dpi: u32) {
    let s = |v: i32| dpi_scale(v, dpi);
    let x = s(18);
    let w = s(545);
    let mut y = s(14);

    create_label(
        hwnd,
        "基本設定（ファイルをこのウィンドウへドロップしてタグ編集もできます）",
        x,
        y,
        w,
        s(22),
        st.bold_font,
    );
    y += s(28);

    create_checkbox(
        hwnd,
        IDC_CHK_TS,
        "タグ保存時にファイルの更新日時・作成日時(タイムスタンプ)を保持する",
        x,
        y,
        w,
        s(24),
        cfg.preserve_timestamps,
        st.font,
    );
    y += s(28);

    create_checkbox(
        hwnd,
        IDC_CHK_ID3V1,
        "MP3 で ID3v1 タグが既に存在する場合、ID3v2 の変更を ID3v1 にも同期する",
        x,
        y,
        w,
        s(24),
        cfg.sync_id3v1,
        st.font,
    );
    y += s(28);

    create_checkbox(
        hwnd,
        IDC_CHK_CTX,
        "Windows 11 右クリックメニューに「TagShell でタグを編集」を表示する",
        x,
        y,
        w,
        s(24),
        cfg.enable_context_menu,
        st.font,
    );
    y += s(32);

    create_label(hwnd, "UI テーマ", x, y + s(4), s(110), s(22), st.font);
    let cmb_cls = to_wide("COMBOBOX");
    let cmb = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cmb_cls.as_ptr()),
        PCWSTR::null(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
        x + s(116),
        y,
        s(200),
        s(120),
        hwnd,
        HMENU(IDC_CMB_THEME as isize as *mut c_void),
        hinstance(),
        None,
    )
    .unwrap_or_default();
    crate::win32_ui::set_font(cmb, st.font);
    for item in ["システムに合わせる (推奨)", "ライト", "ダーク"] {
        let iw = to_wide(item);
        let _ = SendMessageW(cmb, CB_ADDSTRING, WPARAM(0), LPARAM(iw.as_ptr() as isize));
    }
    let sel = match cfg.theme {
        ThemeMode::System => 0,
        ThemeMode::Light => 1,
        ThemeMode::Dark => 2,
    };
    let _ = SendMessageW(cmb, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
    y += s(38);

    create_label(
        hwnd,
        "エクスプローラ統合の対象拡張子（カンマ区切り・Windows標準との競合回避設計）",
        x,
        y,
        w,
        s(22),
        st.bold_font,
    );
    y += s(26);

    create_label(hwnd, "プロパティ画面「TagShell」タブ:", x, y, w, s(20), st.font);
    y += s(20);
    create_edit(
        hwnd,
        IDC_EDT_SHEET_EXTS,
        &cfg.prop_sheet_extensions.join(", "),
        x,
        y,
        w,
        s(24),
        false,
        false,
        st.font,
    );
    y += s(32);

    create_label(
        hwnd,
        "列・詳細ペイン・ツールチップ (Property Handler / プロセス隔離実行):",
        x,
        y,
        w,
        s(20),
        st.font,
    );
    y += s(20);
    create_edit(
        hwnd,
        IDC_EDT_PROP_EXTS,
        &cfg.prop_handler_extensions.join(", "),
        x,
        y,
        w,
        s(24),
        false,
        false,
        st.font,
    );
    y += s(32);

    create_label(
        hwnd,
        "カバーアート サムネイル表示 (Thumbnail Provider / プロセス隔離実行):",
        x,
        y,
        w,
        s(20),
        st.font,
    );
    y += s(20);
    create_edit(
        hwnd,
        IDC_EDT_THUMB_EXTS,
        &cfg.thumbnail_extensions.join(", "),
        x,
        y,
        w,
        s(24),
        false,
        false,
        st.font,
    );
    y += s(34);

    create_button(hwnd, IDC_BTN_RESET_SAFE, "安全デフォルトに戻す", x, y, s(150), s(28), false, st.font);
    create_button(hwnd, IDC_BTN_ENABLE_ALL, "全対応形式で有効化", x + s(158), y, s(150), s(28), false, st.font);
    y += s(44);

    create_button(hwnd, IDC_BTN_UNREGISTER, "シェル拡張を解除", x, y, s(136), s(32), false, st.font);
    create_button(hwnd, IDC_BTN_APPLY, "保存してシェル拡張に反映", x + s(248), y, s(195), s(32), true, st.font);
    create_button(hwnd, IDC_BTN_CLOSE, "閉じる", x + s(451), y, s(94), s(32), false, st.font);
}

unsafe fn save_and_apply_settings(hwnd: HWND) {
    let theme_idx = GetDlgItem(hwnd, IDC_CMB_THEME)
        .map(|c| SendMessageW(c, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0)
        .unwrap_or(0);
    let theme = match theme_idx {
        1 => ThemeMode::Light,
        2 => ThemeMode::Dark,
        _ => ThemeMode::System,
    };

    let cfg = AppConfig {
        preserve_timestamps: is_checked(hwnd, IDC_CHK_TS),
        sync_id3v1: is_checked(hwnd, IDC_CHK_ID3V1),
        theme,
        enable_context_menu: is_checked(hwnd, IDC_CHK_CTX),
        prop_sheet_extensions: parse_ext_list(&get_ctrl_text(hwnd, IDC_EDT_SHEET_EXTS)),
        prop_handler_extensions: parse_ext_list(&get_ctrl_text(hwnd, IDC_EDT_PROP_EXTS)),
        thumbnail_extensions: parse_ext_list(&get_ctrl_text(hwnd, IDC_EDT_THUMB_EXTS)),
    };

    if let Err(e) = cfg.save() {
        let msg = to_wide(&format!("設定ファイルの保存に失敗しました:\n{e}"));
        let cap = to_wide("TagShell");
        MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONERROR);
        return;
    }

    match invoke_shell_ext_registration(true) {
        Ok(()) => {
            let msg = to_wide("設定を保存し、Windows シェル拡張へ反映しました。");
            let cap = to_wide("TagShell");
            MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONINFORMATION);
        }
        Err(e) => {
            let msg = to_wide(&format!(
                "設定ファイルは保存されましたが、シェル拡張の登録反映に失敗しました:\n{e}"
            ));
            let cap = to_wide("TagShell");
            MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONERROR);
        }
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            match id {
                IDC_BTN_RESET_SAFE => {
                    let def = AppConfig::default();
                    for (cid, list) in [
                        (IDC_EDT_SHEET_EXTS, def.prop_sheet_extensions),
                        (IDC_EDT_PROP_EXTS, def.prop_handler_extensions),
                        (IDC_EDT_THUMB_EXTS, def.thumbnail_extensions),
                    ] {
                        if let Ok(c) = GetDlgItem(hwnd, cid) {
                            let w = to_wide(&list.join(", "));
                            let _ = SetWindowTextW(c, PCWSTR(w.as_ptr()));
                        }
                    }
                }
                IDC_BTN_ENABLE_ALL => {
                    let all = MediaFormat::all_extensions().join(", ");
                    let all_w = to_wide(&all);
                    for cid in [IDC_EDT_SHEET_EXTS, IDC_EDT_PROP_EXTS, IDC_EDT_THUMB_EXTS] {
                        if let Ok(c) = GetDlgItem(hwnd, cid) {
                            let _ = SetWindowTextW(c, PCWSTR(all_w.as_ptr()));
                        }
                    }
                }
                IDC_BTN_APPLY => save_and_apply_settings(hwnd),
                IDC_BTN_UNREGISTER => match invoke_shell_ext_registration(false) {
                    Ok(()) => {
                        let msg = to_wide("TagShell のシェル拡張登録を解除しました。");
                        let cap = to_wide("TagShell");
                        MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONINFORMATION);
                    }
                    Err(e) => {
                        let msg = to_wide(&format!("解除に失敗しました:\n{e}"));
                        let cap = to_wide("TagShell");
                        MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONERROR);
                    }
                },
                IDC_BTN_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut c_void);
            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let mut buf = vec![0u16; MAX_PATH as usize * 4];
                let len = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
                if len > 0 {
                    let pb = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
                    if MediaFormat::from_path(&pb) != MediaFormat::Unknown {
                        paths.push(pb);
                    }
                }
            }
            DragFinish(hdrop);
            if !paths.is_empty() {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).args(&paths).spawn();
                }
            }
            LRESULT(0)
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
            if !ptr.is_null() {
                let st = &*ptr;
                let hdc = HDC(wparam.0 as *mut c_void);
                SetTextColor(hdc, st.theme.text);
                SetBkColor(hdc, st.theme.bg);
                SetBkMode(hdc, TRANSPARENT);
                return LRESULT(st.bg_brush.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
            if !ptr.is_null() {
                let st = &*ptr;
                let hdc = HDC(wparam.0 as *mut c_void);
                SetTextColor(hdc, st.theme.text);
                SetBkColor(hdc, st.theme.surface);
                return LRESULT(st.surface_brush.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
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
