//! Pure Win32 Native Tabbed Tag Editor Window (v0.2.0).
//!
//! - Exact client-rect layout via `AdjustWindowRectExForDpi` (zero overlapping controls)
//! - 3 Tabs:
//!   0. Basic Tags & Cover Art (Ctrl+V clipboard paste, WIC auto-resize optimization, technical info)
//!   1. Extended Tags, Lyrics & Custom Tags (Sort keys, BPM, ReplayGain, Lyrics, KEY=VALUE)
//!   2. Tag Compatibility & Utilities (ID3v2.3/v2.4 selection, ID3v1<->v2 copy/remove,
//!      Shift_JIS mojibake rescue, Filename<->Tag conversion, batch track auto-numbering)

use crate::win32_ui::{
    apply_win11_window_style, create_button, create_checkbox, create_edit, create_label,
    create_ui_font, decode_cover_hbitmap, dpi_scale, get_ctrl_text, hinstance, is_checked,
    open_file_dialog, optimize_cover_art, read_cover_art_from_clipboard, save_file_dialog,
    set_font, to_wide, UiTheme,
};
use core_meta::batch::{apply_batch_patch, field_patch_from_ui, load_batch};
use core_meta::{
    auto_number_tracks, copy_id3v1_to_id3v2, copy_id3v2_to_id3v1, extract_tags_from_filename,
    format_filename_from_tags, remove_tag_container, rename_file_from_tags, repair_tag_fields,
    AppConfig, BatchField, BatchTagView, CoverArt, CoverArtPatch, Id3v2WriteVersion, MediaFormat,
    MediaMetadata, TagFields, TagKind, TagPatch, WriteOptions,
};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, MAX_PATH, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, SetBkColor, SetBkMode, SetTextColor, HBITMAP, HBRUSH, HDC,
    HFONT, HGDIOBJ, TRANSPARENT,
};
use windows::Win32::System::SystemServices::{SS_BITMAP, SS_CENTERIMAGE, SS_SUNKEN};
use windows::Win32::UI::Controls::{
    NMHDR, TCIF_TEXT, TCITEMW, TCM_GETCURSEL, TCM_INSERTITEMW, TCN_SELCHANGE,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetKeyState, VK_CONTROL};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, SHChangeNotify, HDROP, SHCNE_UPDATEITEM,
    SHCNF_PATHW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetDlgItem, GetMessageW,
    GetWindowLongPtrW, IsDialogMessageW, LoadCursorW, MessageBoxW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TranslateMessage, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CS_HREDRAW,
    CS_VREDRAW, CW_USEDEFAULT, GWLP_USERDATA, HMENU, IDC_ARROW, IDYES, IMAGE_BITMAP,
    MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, MSG, STM_SETIMAGE,
    SWP_NOMOVE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND,
    WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DROPFILES,
    WM_KEYDOWN, WM_NOTIFY, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPSIBLINGS,
    WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

// Control IDs
const IDC_TAB: i32 = 2000;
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
const IDC_BTN_ART_PASTE: i32 = 2014;
const IDC_BTN_ART_SAVE: i32 = 2015;
const IDC_BTN_ART_DEL: i32 = 2016;
const IDC_CHK_ART_OPT: i32 = 2017;
const IDC_TECH: i32 = 2018;

// Tab 1: Extended / Lyrics / Custom
const IDC_TITLE_SORT: i32 = 2101;
const IDC_ARTIST_SORT: i32 = 2102;
const IDC_ALBUM_SORT: i32 = 2103;
const IDC_BPM: i32 = 2104;
const IDC_REPLAY_GAIN: i32 = 2105;
const IDC_LYRICS: i32 = 2106;
const IDC_CUSTOM_TAGS: i32 = 2107;

// Tab 2: Compatibility & Tools
const IDC_TAG_VERSIONS: i32 = 2201;
const IDC_CMB_ID3_VER: i32 = 2202;
const IDC_BTN_V2_TO_V1: i32 = 2203;
const IDC_BTN_V1_TO_V2: i32 = 2204;
const IDC_BTN_DEL_V1: i32 = 2205;
const IDC_BTN_DEL_APE: i32 = 2206;
const IDC_BTN_MOJIBAKE: i32 = 2207;
const IDC_EDT_PATTERN: i32 = 2208;
const IDC_BTN_FN_TO_TAG: i32 = 2209;
const IDC_BTN_TAG_TO_FN: i32 = 2210;
const IDC_BTN_AUTONUM: i32 = 2211;

// Footer bar
const IDC_CHK_TS: i32 = 2301;
const IDC_BTN_SETTINGS: i32 = 2302;
const IDC_BTN_SAVE: i32 = 2303;
const IDC_BTN_CLOSE: i32 = 2304;

struct EditorState {
    paths: Vec<PathBuf>,
    items: Vec<(PathBuf, MediaMetadata)>,
    view: BatchTagView,
    cover_patch: CoverArtPatch,
    active_tab: usize,
    tab_controls: [Vec<HWND>; 3],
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

    let cls_name = to_wide("TagShellEditorWindowClassV2");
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

        let ver = env!("CARGO_PKG_VERSION");
        let win_title = if loaded.len() == 1 {
            let name = loaded[0]
                .0
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("TagShell v{ver} — {name}")
        } else {
            format!("TagShell v{ver} — 一括タグ編集 ({}件)", loaded.len())
        };
        let title_w = to_wide(&win_title);

        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            800,
            620,
            HWND::default(),
            HMENU::default(),
            hinstance(),
            None,
        )
        .unwrap_or_default();

        if hwnd.is_invalid() {
            return;
        }

        // Compute exact outer window size for a guaranteed 780x580 DPI-scaled client area
        let dpi = GetDpiForWindow(hwnd).max(96);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: dpi_scale(780, dpi),
            bottom: dpi_scale(580, dpi),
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

        let state = Box::new(EditorState {
            paths,
            items: loaded,
            view,
            cover_patch: CoverArtPatch::Keep,
            active_tab: 0,
            tab_controls: [Vec::new(), Vec::new(), Vec::new()],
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
        switch_tab(&mut *state_ptr, 0);
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            // Handle Ctrl+S (save) and Ctrl+V (paste cover art when not typing in an edit box, or Shift+Ctrl+V)
            if msg.message == WM_KEYDOWN {
                let ctrl_down = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                if ctrl_down && msg.wParam.0 as u8 == b'S' {
                    save_all(hwnd, &mut *state_ptr);
                    continue;
                }
                if msg.wParam.0 as u16 == 0x1B {
                    let _ = DestroyWindow(hwnd);
                    continue;
                }
            }
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

unsafe fn build_editor_controls(hwnd: HWND, st: &mut EditorState, cfg: &AppConfig, dpi: u32) {
    let s = |v: i32| dpi_scale(v, dpi);
    let writable = st.view.writable_count > 0;

    // Header
    let header_text = if st.items.len() == 1 {
        let (ref path, ref meta) = st.items[0];
        let mode = if meta.writable { "" } else { " [閲覧専用]" };
        format!("{}{mode}", path.display())
    } else {
        format!(
            "{} 件のファイルを選択中（編集可能: {} 件） — 画像D&D / 貼付で一括アートワーク設定可",
            st.items.len(),
            st.view.writable_count
        )
    };
    create_label(hwnd, &header_text, s(14), s(10), s(752), s(22), st.bold_font);

    // Tab control: x=12, y=36, w=756, h=484 -> bottom=520
    let tab_cls = to_wide("SysTabControl32");
    let tab = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(tab_cls.as_ptr()),
        PCWSTR::null(),
        WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_TABSTOP,
        s(12),
        s(36),
        s(756),
        s(484),
        hwnd,
        HMENU(IDC_TAB as isize as *mut c_void),
        hinstance(),
        None,
    )
    .unwrap_or_default();
    set_font(tab, st.font);

    for (idx, label) in [
        "基本タグ・ジャケット",
        "拡張・歌詞・カスタムタグ",
        "タグ互換・文字化け・ファイル名",
    ]
    .iter()
    .enumerate()
    {
        let mut txt = to_wide(label);
        let item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: windows::core::PWSTR(txt.as_mut_ptr()),
            ..Default::default()
        };
        let _ = SendMessageW(tab, TCM_INSERTITEMW, WPARAM(idx), LPARAM(&item as *const _ as isize));
    }

    let tech_str = build_tech_summary(st);
    let ver_text = build_tag_versions_summary(st);

    // ==================== TAB 0: Basic Tags & Cover Art ====================
    {
        let t0 = &mut st.tab_controls[0];
        let lx = s(24);
        let lw = s(112);
        let ex = s(140);
        let ew = s(316);
        let rh = s(23);
        let gap = s(29);
        let mut y = s(74);

        let rows: &[(&str, i32, &BatchField)] = &[
            ("タイトル", IDC_TITLE, &st.view.title),
            ("アーティスト", IDC_ARTIST, &st.view.artist),
            ("アルバム", IDC_ALBUM, &st.view.album),
            ("アルバムアーティスト", IDC_ALBUM_ARTIST, &st.view.album_artist),
            ("年", IDC_YEAR, &st.view.year),
            ("トラック (1/12)", IDC_TRACK, &st.view.track),
            ("ディスク (1/2)", IDC_DISC, &st.view.disc),
            ("ジャンル", IDC_GENRE, &st.view.genre),
            ("作曲者", IDC_COMPOSER, &st.view.composer),
            ("著作権", IDC_COPYRIGHT, &st.view.copyright),
        ];

        for (label, id, field) in rows {
            t0.push(create_label(hwnd, label, lx, y + s(3), lw, rh, st.font));
            t0.push(create_edit(
                hwnd,
                *id,
                field.display_value(),
                ex,
                y,
                ew,
                rh,
                false,
                !writable,
                st.font,
            ));
            y += gap;
        }

        // Comment box: y=364, h=136 -> bottom=500 (20px clear of tab bottom 520)
        t0.push(create_label(hwnd, "コメント", lx, y + s(3), lw, rh, st.font));
        t0.push(create_edit(
            hwnd,
            IDC_COMMENT,
            st.view.comment.display_value(),
            ex,
            y,
            ew,
            s(136),
            true,
            !writable,
            st.font,
        ));

        // Right column: Cover Art + 4 action buttons + Optimize toggle + Tech Info (bottom=500)
        let rx = s(472);
        let rw = s(280);
        let pic_cls = to_wide("STATIC");
        let pic = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(pic_cls.as_ptr()),
            PCWSTR::null(),
            WS_CHILD
                | WS_VISIBLE
                | WS_BORDER
                | WINDOW_STYLE(SS_BITMAP.0 | SS_CENTERIMAGE.0 | SS_SUNKEN.0),
            rx,
            s(74),
            rw,
            s(190),
            hwnd,
            HMENU(IDC_COVER as isize as *mut c_void),
            hinstance(),
            None,
        )
        .unwrap_or_default();
        t0.push(pic);

        let bw = (rw - s(12)) / 4;
        let b_set = create_button(hwnd, IDC_BTN_ART_SET, "変更", rx, s(270), bw, s(26), false, st.font);
        let b_pst = create_button(hwnd, IDC_BTN_ART_PASTE, "貼付", rx + bw + s(4), s(270), bw, s(26), false, st.font);
        let b_sav = create_button(hwnd, IDC_BTN_ART_SAVE, "保存", rx + (bw + s(4)) * 2, s(270), bw, s(26), false, st.font);
        let b_del = create_button(hwnd, IDC_BTN_ART_DEL, "削除", rx + (bw + s(4)) * 3, s(270), bw, s(26), false, st.font);
        if !writable {
            let _ = EnableWindow(b_set, false);
            let _ = EnableWindow(b_pst, false);
            let _ = EnableWindow(b_del, false);
        }
        t0.extend_from_slice(&[b_set, b_pst, b_sav, b_del]);

        t0.push(create_checkbox(
            hwnd,
            IDC_CHK_ART_OPT,
            &format!("画像追加時に {}px 以下へ自動最適化", cfg.cover_art_max_edge),
            rx,
            s(302),
            rw,
            s(22),
            cfg.auto_resize_cover_art,
            st.font,
        ));

        t0.push(create_label(hwnd, "メディア・タグ詳細", rx, s(330), rw, s(18), st.bold_font));
        // y=350, h=150 -> bottom=500 (strictly inside tab bottom 520, zero overlap with footer at 534!)
        t0.push(create_edit(hwnd, IDC_TECH, &tech_str, rx, s(350), rw, s(150), true, true, st.font));
    }

    // ==================== TAB 1: Extended Tags, Lyrics, Custom ====================
    {
        let t1 = &mut st.tab_controls[1];
        let lx = s(24);
        let lw = s(156);
        let ex = s(184);
        let ew = s(566);
        let mut y = s(74);

        let ext_rows: &[(&str, i32, &BatchField)] = &[
            ("タイトル読み (Sort)", IDC_TITLE_SORT, &st.view.title_sort),
            ("アーティスト読み (Sort)", IDC_ARTIST_SORT, &st.view.artist_sort),
            ("アルバム読み (Sort)", IDC_ALBUM_SORT, &st.view.album_sort),
            ("BPM (テンポ)", IDC_BPM, &st.view.bpm),
            ("ReplayGain (Track)", IDC_REPLAY_GAIN, &st.view.replay_gain),
        ];

        for (label, id, field) in ext_rows {
            t1.push(create_label(hwnd, label, lx, y + s(3), lw, s(23), st.font));
            t1.push(create_edit(
                hwnd,
                *id,
                field.display_value(),
                ex,
                y,
                ew,
                s(23),
                false,
                !writable,
                st.font,
            ));
            y += s(29);
        }

        t1.push(create_label(hwnd, "歌詞 (Lyrics):", lx, y + s(4), s(300), s(20), st.bold_font));
        y += s(24);
        t1.push(create_edit(
            hwnd,
            IDC_LYRICS,
            st.view.lyrics.display_value(),
            lx,
            y,
            s(726),
            s(122),
            true,
            !writable,
            st.font,
        ));
        y += s(130);

        t1.push(create_label(
            hwnd,
            "カスタムタグ (1行につき KEY=VALUE 形式で記述・TXXX / Vorbis Comments 等):",
            lx,
            y,
            s(726),
            s(20),
            st.bold_font,
        ));
        y += s(22);
        t1.push(create_edit(
            hwnd,
            IDC_CUSTOM_TAGS,
            st.view.custom_tags.display_value(),
            lx,
            y,
            s(726),
            s(104),
            true,
            !writable,
            st.font,
        ));
    }

    // ==================== TAB 2: Tag Compatibility & Utilities ====================
    {
        let t2 = &mut st.tab_controls[2];
        let x = s(24);
        let w = s(726);
        let mut y = s(74);

        t2.push(create_label(hwnd, "検出されたタグコンテナ・バージョン", x, y, w, s(20), st.bold_font));
        y += s(22);
        t2.push(create_edit(hwnd, IDC_TAG_VERSIONS, &ver_text, x, y, w, s(54), true, true, st.font));
        y += s(64);

        t2.push(create_label(hwnd, "MP3 保存時の ID3v2 互換性:", x, y + s(4), s(190), s(22), st.font));
        let cmb_cls = to_wide("COMBOBOX");
        let cmb = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(cmb_cls.as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
            x + s(196),
            y,
            s(360),
            s(120),
            hwnd,
            HMENU(IDC_CMB_ID3_VER as isize as *mut c_void),
            hinstance(),
            None,
        )
        .unwrap_or_default();
        set_font(cmb, st.font);
        for v in [
            Id3v2WriteVersion::V23Utf16,
            Id3v2WriteVersion::V24Utf8,
            Id3v2WriteVersion::Preserve,
        ] {
            let lw = to_wide(v.label());
            let _ = SendMessageW(cmb, CB_ADDSTRING, WPARAM(0), LPARAM(lw.as_ptr() as isize));
        }
        let sel = match cfg.id3v2_version {
            Id3v2WriteVersion::V23Utf16 => 0,
            Id3v2WriteVersion::V24Utf8 => 1,
            Id3v2WriteVersion::Preserve => 2,
        };
        let _ = SendMessageW(cmb, CB_SETCURSEL, WPARAM(sel), LPARAM(0));
        t2.push(cmb);
        y += s(34);

        let bw = s(174);
        let b1 = create_button(hwnd, IDC_BTN_V2_TO_V1, "ID3v2 → ID3v1 コピー", x, y, bw, s(28), false, st.font);
        let b2 = create_button(hwnd, IDC_BTN_V1_TO_V2, "ID3v1 → ID3v2 コピー", x + bw + s(10), y, bw, s(28), false, st.font);
        let b3 = create_button(hwnd, IDC_BTN_DEL_V1, "ID3v1 タグを削除", x + (bw + s(10)) * 2, y, bw, s(28), false, st.font);
        let b4 = create_button(hwnd, IDC_BTN_DEL_APE, "APEv2 タグを削除", x + (bw + s(10)) * 3, y, bw, s(28), false, st.font);
        if !writable {
            for b in [b1, b2, b3, b4] {
                let _ = EnableWindow(b, false);
            }
        }
        t2.extend_from_slice(&[b1, b2, b3, b4]);
        y += s(44);

        t2.push(create_label(hwnd, "文字化け修復 (Shift_JIS / Latin-1 レスキュー)", x, y, w, s(20), st.bold_font));
        y += s(22);
        t2.push(create_label(
            hwnd,
            "古い MP3/WAV に含まれる Shift_JIS 誤解釈による文字化けを検出し、確認のうえ日本語へ復元します。",
            x,
            y,
            w,
            s(20),
            st.font,
        ));
        y += s(24);
        let b_moji = create_button(hwnd, IDC_BTN_MOJIBAKE, "文字化けを検出して修復...", x, y, s(230), s(30), false, st.font);
        if !writable {
            let _ = EnableWindow(b_moji, false);
        }
        t2.push(b_moji);
        y += s(46);

        t2.push(create_label(hwnd, "ファイル名 ⇔ タグ相互変換 ＆ 自動連番", x, y, w, s(20), st.bold_font));
        y += s(22);
        t2.push(create_label(
            hwnd,
            "書式 (%track% %artist% %title% %album% %year% %disc% %genre%):",
            x,
            y,
            w,
            s(20),
            st.font,
        ));
        y += s(22);
        t2.push(create_edit(
            hwnd,
            IDC_EDT_PATTERN,
            "%track% - %artist% - %title%",
            x,
            y,
            w,
            s(24),
            false,
            false,
            st.font,
        ));
        y += s(32);

        let fb1 = create_button(hwnd, IDC_BTN_FN_TO_TAG, "ファイル名 → タグ抽出", x, y, s(210), s(30), false, st.font);
        let fb2 = create_button(hwnd, IDC_BTN_TAG_TO_FN, "タグ → ファイル名リネーム", x + s(220), y, s(220), s(30), false, st.font);
        let fb3 = create_button(hwnd, IDC_BTN_AUTONUM, "トラック番号を自動連番 (1/N...)", x + s(450), y, s(240), s(30), false, st.font);
        if !writable {
            let _ = EnableWindow(fb1, false);
            let _ = EnableWindow(fb3, false);
        }
        t2.extend_from_slice(&[fb1, fb2, fb3]);
    }

    // ==================== FOOTER BAR (y=534, completely clear of tab bottom=520) ====================
    let fy = s(534);
    create_checkbox(
        hwnd,
        IDC_CHK_TS,
        "更新日時(タイムスタンプ)を保持する",
        s(16),
        fy + s(4),
        s(300),
        s(24),
        cfg.preserve_timestamps,
        st.font,
    );
    create_button(hwnd, IDC_BTN_SETTINGS, "設定...", s(456), fy, s(96), s(32), false, st.font);
    let b_ok = create_button(hwnd, IDC_BTN_SAVE, "保存 (Ctrl+S)", s(560), fy, s(110), s(32), true, st.font);
    create_button(hwnd, IDC_BTN_CLOSE, "閉じる", s(678), fy, s(90), s(32), false, st.font);
    if !writable {
        let _ = EnableWindow(b_ok, false);
    }

    refresh_art_preview(hwnd, st, dpi);
}

unsafe fn switch_tab(st: &mut EditorState, target: usize) {
    st.active_tab = target.min(2);
    for (idx, group) in st.tab_controls.iter().enumerate() {
        let cmd = if idx == st.active_tab { SW_SHOW } else { SW_HIDE };
        for &ctrl in group {
            let _ = ShowWindow(ctrl, cmd);
        }
    }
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

fn build_tag_versions_summary(state: &EditorState) -> String {
    if state.items.len() == 1 {
        let m = &state.items[0].1;
        format!(
            "形式: {}\r\nタグコンテナ: {}",
            m.format.display_name(),
            m.tags.tag_versions_summary()
        )
    } else {
        let mut lines = Vec::new();
        for (p, m) in state.items.iter().take(6) {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            lines.push(format!("{name}: {}", m.tags.tag_versions_summary()));
        }
        if state.items.len() > 6 {
            lines.push(format!("...ほか {} 件", state.items.len() - 6));
        }
        lines.join("\r\n")
    }
}

unsafe fn current_write_options(hwnd: HWND) -> WriteOptions {
    let cfg = AppConfig::load();
    let sel = GetDlgItem(hwnd, IDC_CMB_ID3_VER)
        .map(|c| SendMessageW(c, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0)
        .unwrap_or(0);
    let id3v2_version = match sel {
        1 => Id3v2WriteVersion::V24Utf8,
        2 => Id3v2WriteVersion::Preserve,
        _ => Id3v2WriteVersion::V23Utf16,
    };
    WriteOptions {
        preserve_timestamps: is_checked(hwnd, IDC_CHK_TS),
        sync_id3v1: cfg.sync_id3v1,
        id3v2_version,
        wav_info_encoding: cfg.wav_info_encoding,
    }
}

unsafe fn apply_imported_cover_art(hwnd: HWND, st: &mut EditorState, art: CoverArt) {
    let cfg = AppConfig::load();
    let final_art = if is_checked(hwnd, IDC_CHK_ART_OPT) {
        optimize_cover_art(art, cfg.cover_art_max_edge, cfg.cover_art_jpeg_quality)
    } else {
        art
    };
    st.cover_patch = CoverArtPatch::Replace(final_art);
    let dpi = GetDpiForWindow(hwnd).max(96);
    refresh_art_preview(hwnd, st, dpi);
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

    let edge = dpi_scale(184, dpi).max(96) as u32;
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

unsafe fn notify_explorer_paths(paths: &[PathBuf]) {
    for p in paths {
        let pw: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            Some(pw.as_ptr() as *const c_void),
            None,
        );
    }
}

unsafe fn reload_and_refresh_ui(hwnd: HWND, state: &mut EditorState) {
    let (reloaded, _) = load_batch(&state.paths);
    let metas: Vec<MediaMetadata> = reloaded.iter().map(|(_, m)| m.clone()).collect();
    state.view = BatchTagView::from_items(&metas);
    state.items = reloaded;
    state.cover_patch = CoverArtPatch::Keep;

    let pairs: &[(i32, &str)] = &[
        (IDC_TITLE, state.view.title.display_value()),
        (IDC_ARTIST, state.view.artist.display_value()),
        (IDC_ALBUM, state.view.album.display_value()),
        (IDC_ALBUM_ARTIST, state.view.album_artist.display_value()),
        (IDC_YEAR, state.view.year.display_value()),
        (IDC_TRACK, state.view.track.display_value()),
        (IDC_DISC, state.view.disc.display_value()),
        (IDC_GENRE, state.view.genre.display_value()),
        (IDC_COMPOSER, state.view.composer.display_value()),
        (IDC_COPYRIGHT, state.view.copyright.display_value()),
        (IDC_COMMENT, state.view.comment.display_value()),
        (IDC_TITLE_SORT, state.view.title_sort.display_value()),
        (IDC_ARTIST_SORT, state.view.artist_sort.display_value()),
        (IDC_ALBUM_SORT, state.view.album_sort.display_value()),
        (IDC_BPM, state.view.bpm.display_value()),
        (IDC_REPLAY_GAIN, state.view.replay_gain.display_value()),
        (IDC_LYRICS, state.view.lyrics.display_value()),
        (IDC_CUSTOM_TAGS, state.view.custom_tags.display_value()),
    ];
    for &(cid, txt) in pairs {
        if let Ok(c) = GetDlgItem(hwnd, cid) {
            let w = to_wide(txt);
            let _ = SetWindowTextW(c, PCWSTR(w.as_ptr()));
        }
    }
    if let Ok(tech) = GetDlgItem(hwnd, IDC_TECH) {
        let t = to_wide(&build_tech_summary(state));
        let _ = SetWindowTextW(tech, PCWSTR(t.as_ptr()));
    }
    if let Ok(ver) = GetDlgItem(hwnd, IDC_TAG_VERSIONS) {
        let v = to_wide(&build_tag_versions_summary(state));
        let _ = SetWindowTextW(ver, PCWSTR(v.as_ptr()));
    }
    let dpi = GetDpiForWindow(hwnd).max(96);
    refresh_art_preview(hwnd, state, dpi);
}

unsafe fn show_info(hwnd: HWND, text: &str) {
    let m = to_wide(text);
    let c = to_wide("TagShell");
    MessageBoxW(hwnd, PCWSTR(m.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONINFORMATION);
}

unsafe fn show_err(hwnd: HWND, text: &str) {
    let m = to_wide(text);
    let c = to_wide("TagShell — エラー");
    MessageBoxW(hwnd, PCWSTR(m.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONERROR);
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

    let custom_raw = get_ctrl_text(hwnd, IDC_CUSTOM_TAGS);
    let custom_patch = if field_patch_from_ui(&state.view.custom_tags, &custom_raw).is_some() {
        Some(TagFields::parse_custom_tags_text(&custom_raw))
    } else {
        None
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
        title_sort: field_patch_from_ui(&state.view.title_sort, &get_ctrl_text(hwnd, IDC_TITLE_SORT)),
        artist_sort: field_patch_from_ui(&state.view.artist_sort, &get_ctrl_text(hwnd, IDC_ARTIST_SORT)),
        album_sort: field_patch_from_ui(&state.view.album_sort, &get_ctrl_text(hwnd, IDC_ALBUM_SORT)),
        bpm: field_patch_from_ui(&state.view.bpm, &get_ctrl_text(hwnd, IDC_BPM)),
        replay_gain: field_patch_from_ui(&state.view.replay_gain, &get_ctrl_text(hwnd, IDC_REPLAY_GAIN)),
        lyrics: field_patch_from_ui(&state.view.lyrics, &get_ctrl_text(hwnd, IDC_LYRICS)),
        custom_tags: custom_patch,
        cover_art: state.cover_patch.clone(),
    };

    if patch.is_empty() {
        show_info(hwnd, "変更された項目はありません。");
        return;
    }

    let opts = current_write_options(hwnd);
    let report = apply_batch_patch(&state.paths, &patch, &opts);
    notify_explorer_paths(&report.succeeded);

    if report.failed.is_empty() {
        reload_and_refresh_ui(hwnd, state);
        show_info(hwnd, &format!("{} 件のファイルを保存しました。", report.succeeded.len()));
    } else {
        let err_lines: String = report
            .failed
            .iter()
            .take(5)
            .map(|(p, e)| format!("・{}: {e}", p.display()))
            .collect::<Vec<_>>()
            .join("\n");
        show_err(
            hwnd,
            &format!(
                "成功: {} 件 / 失敗: {} 件\n\n{err_lines}",
                report.succeeded.len(),
                report.failed.len()
            ),
        );
    }
}

unsafe fn run_mojibake_rescue(hwnd: HWND, state: &mut EditorState) {
    let mut plan: Vec<(PathBuf, TagPatch, Vec<(String, String, String)>)> = Vec::new();
    for (p, meta) in &state.items {
        if !meta.writable {
            continue;
        }
        let (patch, changes) = repair_tag_fields(&meta.tags);
        if !changes.is_empty() {
            plan.push((p.clone(), patch, changes));
        }
    }

    if plan.is_empty() {
        show_info(hwnd, "修復が必要な Shift_JIS 文字化けは検出されませんでした。");
        return;
    }

    let mut preview = format!("{} 件のファイルで文字化けを検出しました。修復して保存しますか？\n\n", plan.len());
    for (p, _, changes) in plan.iter().take(4) {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        preview.push_str(&format!("【{name}】\n"));
        for (lbl, before, after) in changes.iter().take(3) {
            preview.push_str(&format!("  {lbl}: {before} → {after}\n"));
        }
    }
    let pw = to_wide(&preview);
    let cap = to_wide("文字化け修復の確認");
    if MessageBoxW(hwnd, PCWSTR(pw.as_ptr()), PCWSTR(cap.as_ptr()), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }

    let opts = current_write_options(hwnd);
    let mut ok_paths = Vec::new();
    for (p, patch, _) in plan {
        if core_meta::write_metadata(&p, &patch, &opts).is_ok() {
            ok_paths.push(p);
        }
    }
    notify_explorer_paths(&ok_paths);
    reload_and_refresh_ui(hwnd, state);
    show_info(hwnd, &format!("{} 件の文字化けを修復しました。", ok_paths.len()));
}

unsafe fn run_mp3_tag_op(hwnd: HWND, state: &mut EditorState, op: i32) {
    let opts = current_write_options(hwnd);
    let mut ok_paths = Vec::new();
    let mut errs = Vec::new();

    for p in &state.paths {
        let res = match op {
            IDC_BTN_V2_TO_V1 => copy_id3v2_to_id3v1(p, &opts),
            IDC_BTN_V1_TO_V2 => copy_id3v1_to_id3v2(p, &opts),
            IDC_BTN_DEL_V1 => remove_tag_container(p, TagKind::Id3v1, &opts),
            IDC_BTN_DEL_APE => remove_tag_container(p, TagKind::Ape, &opts),
            _ => Ok(()),
        };
        match res {
            Ok(()) => ok_paths.push(p.clone()),
            Err(e) => errs.push(format!("・{}: {e}", p.display())),
        }
    }

    notify_explorer_paths(&ok_paths);
    reload_and_refresh_ui(hwnd, state);
    if errs.is_empty() {
        show_info(hwnd, &format!("{} 件に対して処理を実行しました。", ok_paths.len()));
    } else {
        show_err(hwnd, &format!("成功: {} 件 / 失敗: {} 件\n\n{}", ok_paths.len(), errs.len(), errs.join("\n")));
    }
}

unsafe fn run_filename_to_tags(hwnd: HWND, state: &mut EditorState) {
    let pattern = get_ctrl_text(hwnd, IDC_EDT_PATTERN);
    if pattern.trim().is_empty() {
        show_err(hwnd, "書式パターンを入力してください。");
        return;
    }
    let opts = current_write_options(hwnd);
    let mut ok_paths = Vec::new();
    for p in &state.paths {
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let patch = extract_tags_from_filename(stem, &pattern);
        if !patch.is_empty() && core_meta::write_metadata(p, &patch, &opts).is_ok() {
            ok_paths.push(p.clone());
        }
    }
    notify_explorer_paths(&ok_paths);
    reload_and_refresh_ui(hwnd, state);
    show_info(hwnd, &format!("{} 件のファイル名からタグを抽出・保存しました。", ok_paths.len()));
}

unsafe fn run_tags_to_filename(hwnd: HWND, state: &mut EditorState) {
    let pattern = get_ctrl_text(hwnd, IDC_EDT_PATTERN);
    if pattern.trim().is_empty() {
        show_err(hwnd, "書式パターンを入力してください。");
        return;
    }
    let mut preview = String::from("以下の通りファイル名をリネームしますか？\n\n");
    for (p, m) in state.items.iter().take(6) {
        let old_name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        let new_stem = format_filename_from_tags(&m.tags, &pattern);
        preview.push_str(&format!("・{old_name} → {new_stem}.{ext}\n"));
    }
    let pw = to_wide(&preview);
    let cap = to_wide("リネームの確認");
    if MessageBoxW(hwnd, PCWSTR(pw.as_ptr()), PCWSTR(cap.as_ptr()), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }

    let preserve_ts = is_checked(hwnd, IDC_CHK_TS);
    let mut new_paths = Vec::new();
    let mut renamed = 0usize;
    for (p, m) in &state.items {
        match rename_file_from_tags(p, &m.tags, &pattern, preserve_ts) {
            Ok(np) => {
                if np != *p {
                    renamed += 1;
                }
                new_paths.push(np);
            }
            Err(_) => new_paths.push(p.clone()),
        }
    }
    state.paths = new_paths;
    notify_explorer_paths(&state.paths);
    reload_and_refresh_ui(hwnd, state);
    show_info(hwnd, &format!("{renamed} 件のファイルをリネームしました。"));
}

unsafe fn run_autonumber(hwnd: HWND, state: &mut EditorState) {
    let opts = current_write_options(hwnd);
    let report = auto_number_tracks(&state.paths, 1, true, &opts);
    notify_explorer_paths(&report.succeeded);
    reload_and_refresh_ui(hwnd, state);
    show_info(
        hwnd,
        &format!("{} 件にトラック番号 (1/{} 〜) を連番設定しました。", report.succeeded.len(), state.paths.len()),
    );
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

    if dropped.len() == 1 {
        let ext = dropped[0]
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "bmp" | "gif") {
            if let Ok(bytes) = std::fs::read(&dropped[0]) {
                if !bytes.is_empty() && bytes.len() <= core_meta::model::MAX_COVER_ART_BYTES {
                    apply_imported_cover_art(hwnd, state, CoverArt::from_bytes(bytes, None));
                    return;
                }
            }
        }
    }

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
        WM_NOTIFY => {
            let nmhdr = lparam.0 as *const NMHDR;
            if !nmhdr.is_null() && (*nmhdr).code == TCN_SELCHANGE && (*nmhdr).idFrom == IDC_TAB as usize {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorState;
                if !ptr.is_null() {
                    if let Ok(tab) = GetDlgItem(hwnd, IDC_TAB) {
                        let sel = SendMessageW(tab, TCM_GETCURSEL, WPARAM(0), LPARAM(0)).0.max(0) as usize;
                        switch_tab(&mut *ptr, sel);
                    }
                }
            }
            LRESULT(0)
        }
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
                                apply_imported_cover_art(hwnd, state, CoverArt::from_bytes(bytes, None));
                            }
                        }
                    }
                }
                IDC_BTN_ART_PASTE => {
                    if let Some(art) = read_cover_art_from_clipboard(hwnd) {
                        apply_imported_cover_art(hwnd, state, art);
                    } else {
                        show_info(hwnd, "クリップボードに画像が見つかりませんでした。");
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
                IDC_BTN_V2_TO_V1 | IDC_BTN_V1_TO_V2 | IDC_BTN_DEL_V1 | IDC_BTN_DEL_APE => {
                    run_mp3_tag_op(hwnd, state, id);
                }
                IDC_BTN_MOJIBAKE => run_mojibake_rescue(hwnd, state),
                IDC_BTN_FN_TO_TAG => run_filename_to_tags(hwnd, state),
                IDC_BTN_TAG_TO_FN => run_tags_to_filename(hwnd, state),
                IDC_BTN_AUTONUM => run_autonumber(hwnd, state),
                IDC_BTN_SETTINGS => {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--settings").spawn();
                    }
                }
                IDC_BTN_SAVE => save_all(hwnd, state),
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
