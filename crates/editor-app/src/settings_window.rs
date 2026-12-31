//! Pure Win32 Native Settings & Shell Extension Management Window (v0.2.0).
//!
//! Manages timestamp preservation, ID3v2 compatibility version, theme mode,
//! IQueryInfo rich tooltips, out-of-process cover-art hover popup daemon (plus Windows startup),
//! cover art optimization, and per-extension COM shell handler registration.

use crate::win32_ui::{
    apply_win11_window_style, create_button, create_checkbox, create_edit, create_label,
    create_ui_font, dpi_scale, get_ctrl_text, hinstance, invoke_shell_ext_registration, is_checked,
    set_font, to_wide, UiTheme,
};
use core_meta::{AppConfig, HoverPopupMode, Id3v2WriteVersion, MediaFormat, ThemeMode};
use std::ffi::c_void;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, MAX_PATH, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, SetBkColor, SetBkMode, SetTextColor, HBRUSH, HDC, HFONT,
    HGDIOBJ, TRANSPARENT,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetDlgItem, GetMessageW,
    GetWindowLongPtrW, IsDialogMessageW, LoadCursorW, MessageBoxW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TranslateMessage, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CS_HREDRAW,
    CS_VREDRAW, CW_USEDEFAULT, GWLP_USERDATA, HMENU, IDC_ARROW, MB_ICONERROR, MB_ICONINFORMATION,
    MB_OK, MSG, SWP_NOMOVE, SWP_NOZORDER, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND,
    WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DROPFILES,
    WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const IDC_CHK_TS: i32 = 3001;
const IDC_CHK_ID3V1: i32 = 3002;
const IDC_CHK_CTX: i32 = 3003;
const IDC_CHK_INFOTIP: i32 = 3004;
const IDC_CHK_ART_OPT: i32 = 3005;
const IDC_CHK_HOVER_STARTUP: i32 = 3006;
const IDC_CMB_ID3_VER: i32 = 3007;
const IDC_CMB_THEME: i32 = 3008;
const IDC_CMB_HOVER_MODE: i32 = 3009;
const IDC_EDT_ART_EDGE: i32 = 3010;
const IDC_EDT_SHEET_EXTS: i32 = 3011;
const IDC_EDT_PROP_EXTS: i32 = 3012;
const IDC_EDT_THUMB_EXTS: i32 = 3013;
const IDC_BTN_LAUNCH_HOVER: i32 = 3014;
const IDC_BTN_RESET_SAFE: i32 = 3015;
const IDC_BTN_ENABLE_ALL: i32 = 3016;
const IDC_BTN_APPLY: i32 = 3017;
const IDC_BTN_UNREGISTER: i32 = 3018;
const IDC_BTN_CLOSE: i32 = 3019;
const IDC_CHK_AUTO_UPDATE: i32 = 3020;
const IDC_BTN_CHECK_UPDATE: i32 = 3021;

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

fn is_hover_startup_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let res = RegQueryValueExW(hkey, w!("TagShellHover"), None, None, None, None);
        let _ = RegCloseKey(hkey);
        res.is_ok()
    }
}

fn set_hover_startup(enable: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return;
        }
        if enable {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = to_wide(&format!("\"{}\" --hover-daemon", exe.display()));
                let bytes = std::slice::from_raw_parts(
                    cmd.as_ptr() as *const u8,
                    cmd.len() * std::mem::size_of::<u16>(),
                );
                let _ = RegSetValueExW(hkey, w!("TagShellHover"), 0, REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(hkey, w!("TagShellHover"));
        }
        let _ = RegCloseKey(hkey);
    }
}

pub fn run_settings() {
    let cfg = AppConfig::load();
    let theme = UiTheme::from_config(&cfg);
    let cls_name = to_wide("TagShellSettingsWindowClassV2");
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

        let title = to_wide(&format!(
            "TagShell v{} — 設定＆シェル拡張管理 (Windows 11)",
            env!("CARGO_PKG_VERSION")
        ));
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            660,
            720,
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
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: dpi_scale(640, dpi),
            bottom: dpi_scale(688, dpi),
        };
        let _ = AdjustWindowRectExForDpi(&mut rect, style, false, WINDOW_EX_STYLE(0), dpi);
        let _ = SetWindowPos(
            hwnd,
            HWND::default(),
            0,
            0,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOMOVE | SWP_NOZORDER,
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

unsafe fn create_combo(
    hwnd: HWND,
    id: i32,
    items: &[&str],
    sel: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    font: HFONT,
) {
    let cls = to_wide("COMBOBOX");
    let cmb = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls.as_ptr()),
        PCWSTR::null(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
        x,
        y,
        w,
        h,
        hwnd,
        HMENU(id as isize as *mut c_void),
        hinstance(),
        None,
    )
    .unwrap_or_default();
    set_font(cmb, font);
    for it in items {
        let iw = to_wide(it);
        let _ = SendMessageW(cmb, CB_ADDSTRING, WPARAM(0), LPARAM(iw.as_ptr() as isize));
    }
    let _ = SendMessageW(cmb, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
}

unsafe fn build_settings_controls(hwnd: HWND, st: &SettingsState, cfg: &AppConfig, dpi: u32) {
    let s = |v: i32| dpi_scale(v, dpi);
    let x = s(18);
    let w = s(604);
    let mut y = s(14);

    create_label(
        hwnd,
        "基本・タグ互換設定（メディアファイルをここへドロップして即編集も可）",
        x,
        y,
        w,
        s(20),
        st.bold_font,
    );
    y += s(26);

    create_checkbox(
        hwnd,
        IDC_CHK_TS,
        "タグ保存時に更新日時・作成日時(タイムスタンプ)を保持する",
        x,
        y,
        w,
        s(22),
        cfg.preserve_timestamps,
        st.font,
    );
    y += s(26);

    create_checkbox(
        hwnd,
        IDC_CHK_ID3V1,
        "MP3 で ID3v1 タグが存在する場合、ID3v2 変更時に ID3v1 も同期する",
        x,
        y,
        w,
        s(22),
        cfg.sync_id3v1,
        st.font,
    );
    y += s(28);

    create_label(hwnd, "MP3 保存バージョン:", x, y + s(4), s(150), s(20), st.font);
    let ver_sel = match cfg.id3v2_version {
        Id3v2WriteVersion::V23Utf16 => 0,
        Id3v2WriteVersion::V24Utf8 => 1,
        Id3v2WriteVersion::Preserve => 2,
    };
    create_combo(
        hwnd,
        IDC_CMB_ID3_VER,
        &[
            Id3v2WriteVersion::V23Utf16.label(),
            Id3v2WriteVersion::V24Utf8.label(),
            Id3v2WriteVersion::Preserve.label(),
        ],
        ver_sel,
        x + s(156),
        y,
        s(448),
        s(120),
        st.font,
    );
    y += s(30);

    create_checkbox(
        hwnd,
        IDC_CHK_ART_OPT,
        "カバーアート追加/貼付時に自動リサイズ最適化（最大辺 px）:",
        x,
        y + s(2),
        s(410),
        s(22),
        cfg.auto_resize_cover_art,
        st.font,
    );
    create_edit(
        hwnd,
        IDC_EDT_ART_EDGE,
        &cfg.cover_art_max_edge.to_string(),
        x + s(418),
        y,
        s(76),
        s(23),
        false,
        false,
        st.font,
    );
    y += s(30);

    create_label(hwnd, "UI テーマ:", x, y + s(4), s(90), s(20), st.font);
    let theme_sel = match cfg.theme {
        ThemeMode::System => 0,
        ThemeMode::Light => 1,
        ThemeMode::Dark => 2,
    };
    create_combo(
        hwnd,
        IDC_CMB_THEME,
        &["システムに合わせる (推奨)", "ライト", "ダーク"],
        theme_sel,
        x + s(96),
        y,
        s(210),
        s(120),
        st.font,
    );
    y += s(36);

    // Tooltip & Cover Art Hover Popup section
    create_label(hwnd, "ツールチップ ＆ ジャケット付きホバープレビュー", x, y, w, s(20), st.bold_font);
    y += s(24);

    create_checkbox(
        hwnd,
        IDC_CHK_INFOTIP,
        "エクスプローラの標準ツールチップにタグ＆バージョン詳細を表示 (IQueryInfo)",
        x,
        y,
        w,
        s(22),
        cfg.enable_infotip,
        st.font,
    );
    y += s(26);

    create_label(hwnd, "ジャケット付きホバー:", x, y + s(4), s(150), s(20), st.font);
    let hover_sel = match cfg.hover_popup_mode {
        HoverPopupMode::Always => 0,
        HoverPopupMode::HoldShift => 1,
        HoverPopupMode::HoldAlt => 2,
        HoverPopupMode::Off => 3,
    };
    create_combo(
        hwnd,
        IDC_CMB_HOVER_MODE,
        &[
            "常にホバーで表示 (推奨)",
            "Shift キー押下中のみ表示",
            "Alt キー押下中のみ表示",
            "無効 (OFF)",
        ],
        hover_sel,
        x + s(156),
        y,
        s(240),
        s(120),
        st.font,
    );
    create_button(hwnd, IDC_BTN_LAUNCH_HOVER, "今すぐホバー常駐を起動", x + s(406), y - s(1), s(198), s(26), false, st.font);
    y += s(30);

    create_checkbox(
        hwnd,
        IDC_CHK_HOVER_STARTUP,
        "Windows サインイン時にジャケット付きホバー常駐を自動起動する",
        x,
        y,
        w,
        s(22),
        is_hover_startup_enabled(),
        st.font,
    );
    y += s(32);

    // Explorer Shell Extension associations
    create_label(
        hwnd,
        "エクスプローラ統合設定（拡張子別 ON/OFF・カンマ区切り）",
        x,
        y,
        w,
        s(20),
        st.bold_font,
    );
    y += s(24);

    create_checkbox(
        hwnd,
        IDC_CHK_CTX,
        "Windows 11 右クリックメニューに「TagShell でタグを編集」を表示する",
        x,
        y,
        w,
        s(22),
        cfg.enable_context_menu,
        st.font,
    );
    y += s(26);

    create_label(hwnd, "プロパティ画面「TagShell」タブ / InfoTip 対象拡張子:", x, y, w, s(18), st.font);
    y += s(20);
    create_edit(hwnd, IDC_EDT_SHEET_EXTS, &cfg.prop_sheet_extensions.join(", "), x, y, w, s(23), false, false, st.font);
    y += s(30);

    create_label(hwnd, "列・詳細ペイン (Property Handler / プロセス隔離実行):", x, y, w, s(18), st.font);
    y += s(20);
    create_edit(hwnd, IDC_EDT_PROP_EXTS, &cfg.prop_handler_extensions.join(", "), x, y, w, s(23), false, false, st.font);
    y += s(30);

    create_label(hwnd, "カバーアート サムネイル表示 (Thumbnail Provider / プロセス隔離実行):", x, y, w, s(18), st.font);
    y += s(20);
    create_edit(hwnd, IDC_EDT_THUMB_EXTS, &cfg.thumbnail_extensions.join(", "), x, y, w, s(23), false, false, st.font);
    y += s(32);

    create_button(hwnd, IDC_BTN_RESET_SAFE, "安全デフォルトに戻す", x, y, s(156), s(26), false, st.font);
    create_button(hwnd, IDC_BTN_ENABLE_ALL, "全対応形式で有効化", x + s(166), y, s(156), s(26), false, st.font);
    y += s(36);

    // Update section
    create_checkbox(
        hwnd,
        IDC_CHK_AUTO_UPDATE,
        &format!(
            "起動時に最新版を自動確認する（1日1回・現在 v{}）",
            env!("CARGO_PKG_VERSION")
        ),
        x,
        y + s(2),
        s(398),
        s(22),
        cfg.check_updates_on_startup,
        st.font,
    );
    create_button(
        hwnd,
        IDC_BTN_CHECK_UPDATE,
        "今すぐアップデートを確認",
        x + s(406),
        y - s(1),
        s(198),
        s(26),
        false,
        st.font,
    );

    // Bottom footer (y = 640, client height = 688 -> generous padding)
    let fy = s(640);
    create_button(hwnd, IDC_BTN_UNREGISTER, "シェル拡張を解除", x, fy, s(140), s(32), false, st.font);
    create_button(hwnd, IDC_BTN_APPLY, "保存してシェル拡張へ反映", x + s(294), fy, s(206), s(32), true, st.font);
    create_button(hwnd, IDC_BTN_CLOSE, "閉じる", x + s(508), fy, s(96), s(32), false, st.font);
}

unsafe fn save_and_apply_settings(hwnd: HWND) {
    let combo_sel = |id: i32| -> isize {
        GetDlgItem(hwnd, id)
            .map(|c| SendMessageW(c, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0)
            .unwrap_or(0)
    };

    let id3v2_version = match combo_sel(IDC_CMB_ID3_VER) {
        1 => Id3v2WriteVersion::V24Utf8,
        2 => Id3v2WriteVersion::Preserve,
        _ => Id3v2WriteVersion::V23Utf16,
    };
    let theme = match combo_sel(IDC_CMB_THEME) {
        1 => ThemeMode::Light,
        2 => ThemeMode::Dark,
        _ => ThemeMode::System,
    };
    let hover_popup_mode = match combo_sel(IDC_CMB_HOVER_MODE) {
        1 => HoverPopupMode::HoldShift,
        2 => HoverPopupMode::HoldAlt,
        3 => HoverPopupMode::Off,
        _ => HoverPopupMode::Always,
    };
    let max_edge = get_ctrl_text(hwnd, IDC_EDT_ART_EDGE)
        .trim()
        .parse::<u32>()
        .unwrap_or(1000)
        .clamp(256, 4096);

    let sheet_exts = parse_ext_list(&get_ctrl_text(hwnd, IDC_EDT_SHEET_EXTS));
    let mut cfg = AppConfig::load();
    cfg.preserve_timestamps = is_checked(hwnd, IDC_CHK_TS);
    cfg.sync_id3v1 = is_checked(hwnd, IDC_CHK_ID3V1);
    cfg.id3v2_version = id3v2_version;
    cfg.theme = theme;
    cfg.enable_context_menu = is_checked(hwnd, IDC_CHK_CTX);
    cfg.enable_infotip = is_checked(hwnd, IDC_CHK_INFOTIP);
    cfg.hover_popup_mode = hover_popup_mode;
    cfg.auto_resize_cover_art = is_checked(hwnd, IDC_CHK_ART_OPT);
    cfg.cover_art_max_edge = max_edge;
    cfg.check_updates_on_startup = is_checked(hwnd, IDC_CHK_AUTO_UPDATE);
    cfg.prop_sheet_extensions = sheet_exts.clone();
    cfg.infotip_extensions = sheet_exts;
    cfg.prop_handler_extensions = parse_ext_list(&get_ctrl_text(hwnd, IDC_EDT_PROP_EXTS));
    cfg.thumbnail_extensions = parse_ext_list(&get_ctrl_text(hwnd, IDC_EDT_THUMB_EXTS));

    set_hover_startup(is_checked(hwnd, IDC_CHK_HOVER_STARTUP));

    if let Err(e) = cfg.save() {
        let msg = to_wide(&format!("設定ファイルの保存に失敗しました:\n{e}"));
        let cap = to_wide("TagShell");
        MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONERROR);
        return;
    }

    // Launch hover daemon automatically if mode != Off
    if cfg.hover_popup_mode != HoverPopupMode::Off {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).arg("--hover-daemon").spawn();
        }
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
                IDC_BTN_LAUNCH_HOVER => {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--hover-daemon").spawn();
                        let msg = to_wide("ジャケット付きホバープレビュー常駐を起動しました（タスクトレイから管理できます）。");
                        let cap = to_wide("TagShell");
                        MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONINFORMATION);
                    }
                }
                IDC_BTN_CHECK_UPDATE => {
                    if crate::updater_ui::check_for_updates_interactive(hwnd, false) {
                        let _ = DestroyWindow(hwnd);
                    }
                }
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
                        set_hover_startup(false);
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
