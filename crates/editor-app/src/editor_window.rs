//! Pure Win32 Native Tag Editor Window (supports single & multi-file batch editing,
//! cover art drag-and-drop / replacement / extraction, technical info, and timestamp preservation).

use crate::win32_ui::{
    apply_win11_window_style, create_button, create_checkbox, create_edit, create_label,
    create_ui_font, decode_cover_hbitmap, dpi_scale, get_ctrl_text, hinstance, is_checked,
    open_file_dialog, save_file_dialog, to_wide, UiTheme,
};
use core_meta::batch::{apply_batch_patch, field_patch_from_ui, load_batch};
use core_meta::{
    AppConfig, BatchField, BatchTagView, CoverArt, CoverArtPatch, MediaFormat, MediaMetadata,
    TagFields, TagPatch, WriteOptions,
};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, MAX_PATH, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, SetBkColor, SetBkMode, SetTextColor, HBITMAP, HBRUSH, HDC,
    HFONT, HGDIOBJ, TRANSPARENT,
};
use windows::Win32::System::SystemServices::{SS_BITMAP, SS_CENTERIMAGE, SS_SUNKEN};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, SHChangeNotify, HDROP, SHCNE_UPDATEITEM,
    SHCNF_PATHW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetDlgItem, GetMessageW,
    GetWindowLongPtrW, IsDialogMessageW, LoadCursorW, MessageBoxW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
    TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, GWLP_USERDATA, HMENU, IDC_ARROW,
    IMAGE_BITMAP, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MSG, STM_SETIMAGE, SW_SHOW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLOREDIT,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_DROPFILES, WM_KEYDOWN, WNDCLASSEXW, WS_BORDER,
    WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_SYSMENU, WS_VISIBLE,
};

const IDC_HEADER: i32 = 2000;
const IDC_TITLE: i32 = 2001;
const IDC_ARTIST: i32 = 2002;
const IDC_ALBUM: i32 = 2003;
const IDC_ALBUM_ARTIST: i32 = 2004;
const IDC_YEAR: i32 = 2005;
const IDC_TRACK: i32 = 2006;
const IDC_DISC: i32 = 2007;
const IDC_GENRE: i32 = 2008;
const IDC_COMPOSER: i32 = 2009;
const IDC_COPYRIGHT: i32 = 2010;
const IDC_COMMENT: i32 = 2011;
const IDC_COVER: i32 = 2012;
const IDC_BTN_ART_SET: i32 = 2013;
const IDC_BTN_ART_SAVE: i32 = 2014;
const IDC_BTN_ART_DEL: i32 = 2015;
const IDC_TECH: i32 = 2016;
const IDC_CHK_TS: i32 = 2017;
const IDC_BTN_SETTINGS: i32 = 2018;
const IDC_BTN_SAVE: i32 = 2019;
const IDC_BTN_CLOSE: i32 = 2020;

struct EditorState {
    paths: Vec<PathBuf>,
    items: Vec<(PathBuf, MediaMetadata)>,
    view: BatchTagView,
    cover_patch: CoverArtPatch,
    theme: UiTheme,
    bg_brush: HBRUSH,
    surface_brush: HBRUSH,
    font: HFONT,
    bold_font: HFONT,
    art_bitmap: HBITMAP,
}

impl Drop for EditorState {
    fn drop(&mut self) {
        unsafe {
            for obj in [
                HGDIOBJ(self.bg_brush.0),
                HGDIOBJ(self.surface_brush.0),
                HGDIOBJ(self.font.0),
                HGDIOBJ(self.bold_font.0),
                HGDIOBJ(self.art_bitmap.0),
            ] {
                if !obj.is_invalid() {
                    let _ = DeleteObject(obj);
                }
            }
        }
    }
}

pub fn run_editor(paths: Vec<PathBuf>) {
    let cfg = AppConfig::load();
    let theme = UiTheme::from_config(&cfg);
    let (loaded, _errs) = load_batch(&paths);
    let metas: Vec<MediaMetadata> = loaded.iter().map(|(_, m)| m.clone()).collect();
    let view = BatchTagView::from_items(&metas);

    let cls_name = to_wide("TagShellEditorWindowClass");
    let bg_brush = unsafe { CreateSolidBrush(theme.bg) };
    let surface_brush = unsafe { CreateSolidBrush(theme.surface) };

    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(editor_wnd_proc),
            hInstance: hinstance(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: bg_brush,
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);

        let win_title = if loaded.len() == 1 {
            let name = loaded[0]
                .0
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("TagShell — {name}")
        } else {
            format!("TagShell — 一括タグ編集 ({}件)", loaded.len())
        };
        let title_w = to_wide(&win_title);

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            760,
            570,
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
        let w = dpi_scale(740, dpi);
        let h = dpi_scale(555, dpi);
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            hwnd,
            HWND::default(),
            0,
            0,
            w,
            h,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
        );

        apply_win11_window_style(hwnd, theme.is_dark);
        DragAcceptFiles(hwnd, true);

        let font = create_ui_font(dpi, 13, false);
        let bold_font = create_ui_font(dpi, 14, true);

        let state = Box::new(EditorState {
            paths,
            items: loaded,
            view,
            cover_patch: CoverArtPatch::Keep,
            theme,
            bg_brush,
            surface_brush,
            font,
            bold_font,
            art_bitmap: HBITMAP::default(),
        });
        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        build_editor_controls(hwnd, &mut *state_ptr, &cfg, dpi);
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

unsafe fn build_editor_controls(hwnd: HWND, state: &mut EditorState, cfg: &AppConfig, dpi: u32) {
    let s = |v: i32| dpi_scale(v, dpi);
    let writable = state.view.writable_count > 0;

    let header_text = if state.items.len() == 1 {
        let (ref path, ref meta) = state.items[0];
        let mode = if meta.writable { "" } else { " [閲覧専用]" };
        format!("{}{mode}", path.display())
    } else {
        format!(
            "{} 件のファイルを選択中（タグ編集可能: {} 件） — 画像をドロップしてカバーアート設定可",
            state.items.len(),
            state.view.writable_count
        )
    };
    let h_lbl = create_label(hwnd, &header_text, s(16), s(12), s(690), s(22), state.bold_font);
    let _ = SetWindowLongPtrW(
        h_lbl,
        windows::Win32::UI::WindowsAndMessaging::GWLP_ID,
        IDC_HEADER as isize,
    );

    let lx = s(16);
    let lw = s(112);
    let ex = s(134);
    let ew = s(310);
    let rh = s(24);
    let gap = s(30);
    let mut y = s(44);

    let rows: &[(&str, i32, &BatchField)] = &[
        ("タイトル", IDC_TITLE, &state.view.title),
        ("アーティスト", IDC_ARTIST, &state.view.artist),
        ("アルバム", IDC_ALBUM, &state.view.album),
        ("アルバムアーティスト", IDC_ALBUM_ARTIST, &state.view.album_artist),
        ("年", IDC_YEAR, &state.view.year),
        ("トラック (例: 1/12)", IDC_TRACK, &state.view.track),
        ("ディスク (例: 1/2)", IDC_DISC, &state.view.disc),
        ("ジャンル", IDC_GENRE, &state.view.genre),
        ("作曲者", IDC_COMPOSER, &state.view.composer),
        ("著作権", IDC_COPYRIGHT, &state.view.copyright),
    ];

    for (label, id, field) in rows {
        create_label(hwnd, label, lx, y + s(4), lw, rh, state.font);
        create_edit(
            hwnd,
            *id,
            field.display_value(),
            ex,
            y,
            ew,
            rh,
            false,
            !writable,
            state.font,
        );
        y += gap;
    }

    create_label(hwnd, "コメント", lx, y + s(4), lw, rh, state.font);
    create_edit(
        hwnd,
        IDC_COMMENT,
        state.view.comment.display_value(),
        ex,
        y,
        ew,
        s(66),
        true,
        !writable,
        state.font,
    );
    y += s(78);

    // Right column: Cover Art + Actions + Technical Info
    let rx = s(464);
    let rw = s(240);
    let pic_cls = to_wide("STATIC");
    let _ = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(pic_cls.as_ptr()),
        PCWSTR::null(),
        WS_CHILD
            | WS_VISIBLE
            | WS_BORDER
            | WINDOW_STYLE(SS_BITMAP.0 | SS_CENTERIMAGE.0 | SS_SUNKEN.0),
        rx,
        s(44),
        rw,
        s(210),
        hwnd,
        HMENU(IDC_COVER as isize as *mut c_void),
        hinstance(),
        None,
    );

    let bw = (rw - s(8)) / 3;
    let b_set = create_button(hwnd, IDC_BTN_ART_SET, "画像変更", rx, s(262), bw, s(28), false, state.font);
    let _b_save = create_button(hwnd, IDC_BTN_ART_SAVE, "画像保存", rx + bw + s(4), s(262), bw, s(28), false, state.font);
    let b_del = create_button(hwnd, IDC_BTN_ART_DEL, "削除", rx + (bw + s(4)) * 2, s(262), bw, s(28), false, state.font);
    if !writable {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(b_set, false);
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(b_del, false);
    }

    create_label(hwnd, "メディア技術情報", rx, s(300), rw, s(20), state.bold_font);
    let tech_str = build_tech_summary(state);
    create_edit(hwnd, IDC_TECH, &tech_str, rx, s(322), rw, s(106), true, true, state.font);

    // Bottom bar
    create_checkbox(
        hwnd,
        IDC_CHK_TS,
        "更新日時(タイムスタンプ)を保持する",
        lx,
        y + s(6),
        s(280),
        s(24),
        cfg.preserve_timestamps,
        state.font,
    );

    create_button(hwnd, IDC_BTN_SETTINGS, "設定...", s(390), y + s(2), s(90), s(32), false, state.font);
    let b_ok = create_button(hwnd, IDC_BTN_SAVE, "保存", s(492), y + s(2), s(104), s(32), true, state.font);
    create_button(hwnd, IDC_BTN_CLOSE, "閉じる", s(604), y + s(2), s(100), s(32), false, state.font);
    if !writable {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(b_ok, false);
    }

    refresh_art_preview(hwnd, state, dpi);
}

fn build_tech_summary(state: &EditorState) -> String {
    if state.items.len() == 1 {
        state.items[0].1.format_technical_info()
    } else {
        let total_bytes: u64 = state.items.iter().map(|(_, m)| m.file_size).sum();
        let total_ms: u64 = state.items.iter().map(|(_, m)| m.duration_ms()).sum();
        let art_state = if state.view.cover_art_mixed {
            "ファイルごとに異なる"
        } else if state.view.shared_cover_art.is_some() {
            "共通のカバーアートあり"
        } else {
            "なし"
        };
        format!(
            "選択ファイル数: {}\r\n編集可能: {}\r\n合計サイズ: {:.2} MB\r\n合計再生時間: {}\r\nカバーアート: {}",
            state.items.len(),
            state.view.writable_count,
            total_bytes as f64 / (1024.0 * 1024.0),
            core_meta::model::format_duration_ms(total_ms),
            art_state
        )
    }
}

unsafe fn refresh_art_preview(hwnd: HWND, state: &mut EditorState, dpi: u32) {
    let bytes = match &state.cover_patch {
        CoverArtPatch::Replace(a) => Some(a.data.as_slice()),
        CoverArtPatch::Remove => None,
        CoverArtPatch::Keep => state.view.shared_cover_art.as_ref().map(|a| a.data.as_slice()),
    };

    if !state.art_bitmap.is_invalid() {
        let _ = DeleteObject(HGDIOBJ(state.art_bitmap.0));
        state.art_bitmap = HBITMAP::default();
    }

    let edge = dpi_scale(204, dpi).max(96) as u32;
    if let Some(b) = bytes {
        if let Ok(hbm) = decode_cover_hbitmap(b, edge) {
            state.art_bitmap = hbm;
        }
    }

    if let Ok(ctrl) = GetDlgItem(hwnd, IDC_COVER) {
        let _ = SendMessageW(
            ctrl,
            STM_SETIMAGE,
            WPARAM(IMAGE_BITMAP.0 as usize),
            LPARAM(state.art_bitmap.0 as isize),
        );
    }
}

unsafe fn save_all(hwnd: HWND, state: &mut EditorState) {
    let track_txt = get_ctrl_text(hwnd, IDC_TRACK);
    let disc_txt = get_ctrl_text(hwnd, IDC_DISC);

    let (track_patch, track_tot_patch) = if field_patch_from_ui(&state.view.track, &track_txt).is_some() {
        let (t, tot) = TagFields::parse_number_pair(&track_txt);
        (Some(t), Some(tot))
    } else {
        (None, None)
    };

    let (disc_patch, disc_tot_patch) = if field_patch_from_ui(&state.view.disc, &disc_txt).is_some() {
        let (d, tot) = TagFields::parse_number_pair(&disc_txt);
        (Some(d), Some(tot))
    } else {
        (None, None)
    };

    let patch = TagPatch {
        title: field_patch_from_ui(&state.view.title, &get_ctrl_text(hwnd, IDC_TITLE)),
        artist: field_patch_from_ui(&state.view.artist, &get_ctrl_text(hwnd, IDC_ARTIST)),
        album: field_patch_from_ui(&state.view.album, &get_ctrl_text(hwnd, IDC_ALBUM)),
        album_artist: field_patch_from_ui(&state.view.album_artist, &get_ctrl_text(hwnd, IDC_ALBUM_ARTIST)),
        year: field_patch_from_ui(&state.view.year, &get_ctrl_text(hwnd, IDC_YEAR)),
        track: track_patch,
        track_total: track_tot_patch,
        disc: disc_patch,
        disc_total: disc_tot_patch,
        genre: field_patch_from_ui(&state.view.genre, &get_ctrl_text(hwnd, IDC_GENRE)),
        comment: field_patch_from_ui(&state.view.comment, &get_ctrl_text(hwnd, IDC_COMMENT)),
        composer: field_patch_from_ui(&state.view.composer, &get_ctrl_text(hwnd, IDC_COMPOSER)),
        copyright: field_patch_from_ui(&state.view.copyright, &get_ctrl_text(hwnd, IDC_COPYRIGHT)),
        cover_art: state.cover_patch.clone(),
    };

    if patch.is_empty() {
        let msg = to_wide("変更された項目はありません。");
        let cap = to_wide("TagShell");
        MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONINFORMATION);
        return;
    }

    let cfg = AppConfig::load();
    let opts = WriteOptions {
        preserve_timestamps: is_checked(hwnd, IDC_CHK_TS),
        sync_id3v1: cfg.sync_id3v1,
    };

    let report = apply_batch_patch(&state.paths, &patch, &opts);

    for p in &report.succeeded {
        let pw: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            Some(pw.as_ptr() as *const c_void),
            None,
        );
    }

    if report.failed.is_empty() {
        let (reloaded, _) = load_batch(&state.paths);
        let metas: Vec<MediaMetadata> = reloaded.iter().map(|(_, m)| m.clone()).collect();
        state.view = BatchTagView::from_items(&metas);
        state.items = reloaded;
        state.cover_patch = CoverArtPatch::Keep;
        if let Ok(tech) = GetDlgItem(hwnd, IDC_TECH) {
            let t = to_wide(&build_tech_summary(state));
            let _ = SetWindowTextW(tech, PCWSTR(t.as_ptr()));
        }
        let msg = to_wide(&format!(
            "{} 件のファイルを保存しました。",
            report.succeeded.len()
        ));
        let cap = to_wide("TagShell");
        MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONINFORMATION);
    } else {
        let err_lines: String = report
            .failed
            .iter()
            .take(5)
            .map(|(p, e)| format!("・{}: {e}", p.display()))
            .collect::<Vec<_>>()
            .join("\n");
        let msg = to_wide(&format!(
            "成功: {} 件 / 失敗: {} 件\n\n{err_lines}",
            report.succeeded.len(),
            report.failed.len()
        ));
        let cap = to_wide("TagShell — 保存エラー");
        MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONERROR);
    }
}

unsafe fn handle_drop_files(hwnd: HWND, state: &mut EditorState, hdrop: HDROP) {
    let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
    let mut dropped = Vec::new();
    for i in 0..count {
        let mut buf = vec![0u16; MAX_PATH as usize * 4];
        let len = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
        if len > 0 {
            dropped.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
        }
    }
    DragFinish(hdrop);

    if dropped.is_empty() {
        return;
    }

    // If a single image file is dropped, apply it as the cover art!
    if dropped.len() == 1 {
        let ext = dropped[0]
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif") {
            if let Ok(bytes) = std::fs::read(&dropped[0]) {
                if !bytes.is_empty() && bytes.len() <= core_meta::model::MAX_COVER_ART_BYTES {
                    state.cover_patch = CoverArtPatch::Replace(CoverArt::from_bytes(bytes, None));
                    let dpi = GetDpiForWindow(hwnd).max(96);
                    refresh_art_preview(hwnd, state, dpi);
                    return;
                }
            }
        }
    }

    // Otherwise open dropped media files in a new editor instance
    let media_paths: Vec<PathBuf> = dropped
        .into_iter()
        .filter(|p| MediaFormat::from_path(p) != MediaFormat::Unknown)
        .collect();
    if !media_paths.is_empty() {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).args(&media_paths).spawn();
        }
    }
}

unsafe extern "system" fn editor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorState;
            if ptr.is_null() {
                return LRESULT(0);
            }
            let state = &mut *ptr;
            let id = (wparam.0 & 0xFFFF) as i32;
            match id {
                IDC_BTN_ART_SET => {
                    if let Some(p) = open_file_dialog(
                        hwnd,
                        "画像ファイル (*.jpg;*.jpeg;*.png;*.webp;*.bmp)\0*.jpg;*.jpeg;*.png;*.webp;*.bmp\0すべてのファイル (*.*)\0*.*\0\0",
                    ) {
                        if let Ok(bytes) = std::fs::read(&p) {
                            if !bytes.is_empty()
                                && bytes.len() <= core_meta::model::MAX_COVER_ART_BYTES
                            {
                                state.cover_patch =
                                    CoverArtPatch::Replace(CoverArt::from_bytes(bytes, None));
                                let dpi = GetDpiForWindow(hwnd).max(96);
                                refresh_art_preview(hwnd, state, dpi);
                            }
                        }
                    }
                }
                IDC_BTN_ART_SAVE => {
                    let art = match &state.cover_patch {
                        CoverArtPatch::Replace(a) => Some(a),
                        CoverArtPatch::Keep => state.view.shared_cover_art.as_ref(),
                        CoverArtPatch::Remove => None,
                    };
                    if let Some(a) = art {
                        let def_ext = match a.mime_type.as_str() {
                            "image/png" => "cover.png",
                            "image/webp" => "cover.webp",
                            _ => "cover.jpg",
                        };
                        if let Some(dest) = save_file_dialog(
                            hwnd,
                            "JPEG (*.jpg)\0*.jpg\0PNG (*.png)\0*.png\0すべてのファイル (*.*)\0*.*\0\0",
                            def_ext,
                        ) {
                            let _ = std::fs::write(dest, &a.data);
                        }
                    }
                }
                IDC_BTN_ART_DEL => {
                    state.cover_patch = CoverArtPatch::Remove;
                    let dpi = GetDpiForWindow(hwnd).max(96);
                    refresh_art_preview(hwnd, state, dpi);
                }
                IDC_BTN_SETTINGS => {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--settings").spawn();
                    }
                }
                IDC_BTN_SAVE => {
                    save_all(hwnd, state);
                }
                IDC_BTN_CLOSE => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorState;
            if !ptr.is_null() {
                handle_drop_files(hwnd, &mut *ptr, HDROP(wparam.0 as *mut c_void));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == 0x1B {
                // Escape closes window
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorState;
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
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorState;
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
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorState;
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
