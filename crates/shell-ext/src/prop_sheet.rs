//! Classic mp3infp-style Windows Explorer Property Sheet Tab (`IShellPropSheetExt`),
//! rebuilt for Windows 11 with HiDPI scaling, Dark/Light theme support, cover art preview/editing,
//! technical media details, and timestamp-preserving writes.

use crate::theme::ThemeColors;
use crate::wic;
use core_meta::{
    AppConfig, CoverArt, CoverArtPatch, MediaFormat, MediaMetadata, TagFields, TagPatch,
    WriteOptions,
};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Mutex;
use windows::core::{implement, Error, Result, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, E_FAIL, HWND, LPARAM, LRESULT, MAX_PATH, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, SetBkColor, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE,
    FW_NORMAL, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::Com::{
    IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{ReleaseStgMedium, CF_HDROP};
use windows::Win32::System::SystemServices::{
    SS_BITMAP, SS_CENTERIMAGE, SS_LEFT, SS_SUNKEN,
};
use windows::Win32::UI::Controls::{
    CreatePropertySheetPageW, EM_SETREADONLY, LPFNSVADDPROPSHEETPAGE, NMHDR, PROPSHEETPAGEW,
    PROPSHEETPAGEW_0, PROPSHEETPAGEW_1, PROPSHEETPAGEW_2, PSM_CHANGED, PSN_APPLY, PSPCB_MESSAGE,
    PSPCB_RELEASE, PSP_DLGINDIRECT, PSP_USECALLBACK, PSP_USETITLE,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    DragQueryFileW, IShellExtInit, IShellExtInit_Impl, IShellPropSheetExt,
    IShellPropSheetExt_Impl, SHChangeNotify, HDROP, SHCNE_UPDATEITEM, SHCNF_PATHW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetDlgItem, GetParent, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, MessageBoxW, SendMessageW, SetWindowLongPtrW, SetWindowTextW, BM_GETCHECK,
    BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, DLGTEMPLATE, DS_CONTROL, DS_SETFONT, EN_CHANGE,
    ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GWLP_USERDATA, HMENU, IMAGE_BITMAP,
    MB_ICONERROR, MB_OK, STM_SETIMAGE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_INITDIALOG, WM_NOTIFY,
    WM_SETFONT, WS_BORDER, WS_CHILD, WS_EX_CLIENTEDGE, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

// Control IDs inside the TagShell property sheet page
const IDC_TITLE: i32 = 1001;
const IDC_ARTIST: i32 = 1002;
const IDC_ALBUM: i32 = 1003;
const IDC_ALBUM_ARTIST: i32 = 1004;
const IDC_YEAR: i32 = 1005;
const IDC_TRACK: i32 = 1006;
const IDC_DISC: i32 = 1007;
const IDC_GENRE: i32 = 1008;
const IDC_COMPOSER: i32 = 1009;
const IDC_COPYRIGHT: i32 = 1010;
const IDC_COMMENT: i32 = 1011;
const IDC_TECH_INFO: i32 = 1012;
const IDC_COVER_PREVIEW: i32 = 1013;
const IDC_BTN_ART_CHANGE: i32 = 1014;
const IDC_BTN_ART_REMOVE: i32 = 1015;
const IDC_CHK_PRESERVE_TS: i32 = 1016;
const IDC_BTN_OPEN_EDITOR: i32 = 1017;

#[implement(IShellExtInit, IShellPropSheetExt)]
pub struct TagShellPropSheet {
    file_path: Mutex<Option<PathBuf>>,
}

impl TagShellPropSheet {
    pub fn new() -> Self {
        Self {
            file_path: Mutex::new(None),
        }
    }
}

impl IShellExtInit_Impl for TagShellPropSheet_Impl {
    fn Initialize(
        &self,
        _pidlfolder: *const ITEMIDLIST,
        pdtobj: Option<&IDataObject>,
        _hkeyprogid: windows::Win32::System::Registry::HKEY,
    ) -> Result<()> {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let data_obj = pdtobj.ok_or_else(|| Error::from(E_FAIL))?;
            let fmt = FORMATETC {
                cfFormat: CF_HDROP.0,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };

            let mut stg: STGMEDIUM = unsafe { data_obj.GetData(&fmt)? };
            let path = unsafe {
                let hdrop = HDROP(stg.u.hGlobal.0);
                let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                let extracted = if count == 1 {
                    let mut buf = vec![0u16; MAX_PATH as usize * 4];
                    let len = DragQueryFileW(hdrop, 0, Some(&mut buf)) as usize;
                    if len > 0 {
                        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
                    } else {
                        None
                    }
                } else {
                    None
                };
                ReleaseStgMedium(&mut stg);
                extracted
            };

            let Some(path) = path else {
                return Err(Error::from(E_FAIL));
            };
            if MediaFormat::from_path(&path) == MediaFormat::Unknown {
                return Err(Error::from(E_FAIL));
            }
            if let Ok(mut guard) = self.file_path.lock() {
                *guard = Some(path);
            }
            Ok(())
        }));

        match res {
            Ok(inner) => inner,
            Err(_) => Err(Error::from(E_FAIL)),
        }
    }
}

struct PageState {
    path: PathBuf,
    meta: Option<MediaMetadata>,
    cover_patch: CoverArtPatch,
    dirty: bool,
    initializing: bool,
    theme: ThemeColors,
    bg_brush: HBRUSH,
    surface_brush: HBRUSH,
    font: HFONT,
    art_bitmap: HBITMAP,
    /// Backing storage for the in-memory dialog template kept alive until page release.
    _dlg_template: Vec<u16>,
    /// Backing storage for page title string.
    _title_wide: Vec<u16>,
}

impl Drop for PageState {
    fn drop(&mut self) {
        unsafe {
            if !self.bg_brush.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.bg_brush.0));
            }
            if !self.surface_brush.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.surface_brush.0));
            }
            if !self.font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font.0));
            }
            if !self.art_bitmap.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.art_bitmap.0));
            }
        }
    }
}

/// Build an in-memory standard Win32 `DLGTEMPLATE` (no `.rc` resource file required).
fn build_dialog_template(cx: i16, cy: i16) -> Vec<u16> {
    let mut words: Vec<u16> = Vec::with_capacity(64);
    let tmpl = DLGTEMPLATE {
        style: WS_CHILD.0 | DS_CONTROL as u32 | DS_SETFONT as u32,
        dwExtendedStyle: 0,
        cdit: 0,
        x: 0,
        y: 0,
        cx,
        cy,
    };
    let raw = unsafe {
        std::slice::from_raw_parts(
            (&tmpl as *const DLGTEMPLATE) as *const u16,
            std::mem::size_of::<DLGTEMPLATE>() / 2,
        )
    };
    words.extend_from_slice(raw);
    words.push(0); // menu = none
    words.push(0); // class = default dialog
    words.push(0); // title = empty (set via pszTitle)
    words.push(9); // font size = 9pt
    for u in "Segoe UI".encode_utf16().chain(Some(0)) {
        words.push(u);
    }
    words
}

impl IShellPropSheetExt_Impl for TagShellPropSheet_Impl {
    fn AddPages(&self, pfnaddpage: LPFNSVADDPROPSHEETPAGE, lparam: LPARAM) -> Result<()> {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let path = self
                .file_path
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .ok_or_else(|| Error::from(E_FAIL))?;

            let cfg = AppConfig::load();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !cfg.prop_sheet_extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
                return Ok(());
            }

            let meta = core_meta::read_metadata(&path).ok();
            let theme = ThemeColors::current(&cfg);
            let dlg_template = build_dialog_template(276, 290);
            let title_wide: Vec<u16> = "TagShell".encode_utf16().chain(Some(0)).collect();

            let state = Box::new(PageState {
                path,
                meta,
                cover_patch: CoverArtPatch::Keep,
                dirty: false,
                initializing: true,
                theme,
                bg_brush: HBRUSH::default(),
                surface_brush: HBRUSH::default(),
                font: HFONT::default(),
                art_bitmap: HBITMAP::default(),
                _dlg_template: dlg_template,
                _title_wide: title_wide,
            });

            let state_ptr = Box::into_raw(state);
            let tmpl_ptr = unsafe { (*state_ptr)._dlg_template.as_mut_ptr() as *mut DLGTEMPLATE };
            let title_ptr = unsafe { (*state_ptr)._title_wide.as_ptr() };

            let mut psp = PROPSHEETPAGEW {
                dwSize: std::mem::size_of::<PROPSHEETPAGEW>() as u32,
                dwFlags: PSP_DLGINDIRECT | PSP_USETITLE | PSP_USECALLBACK,
                hInstance: crate::dll_hinstance(),
                Anonymous1: PROPSHEETPAGEW_0 {
                    pResource: tmpl_ptr,
                },
                Anonymous2: PROPSHEETPAGEW_1::default(),
                pszTitle: PCWSTR(title_ptr),
                pfnDlgProc: Some(prop_sheet_dlg_proc),
                lParam: LPARAM(state_ptr as isize),
                pfnCallback: Some(prop_sheet_callback),
                pcRefParent: std::ptr::null_mut(),
                pszHeaderTitle: PCWSTR::null(),
                pszHeaderSubTitle: PCWSTR::null(),
                hActCtx: windows::Win32::Foundation::HANDLE::default(),
                Anonymous3: PROPSHEETPAGEW_2::default(),
            };

            let hpage = unsafe { CreatePropertySheetPageW(&mut psp) };
            if hpage.is_invalid() {
                unsafe { drop(Box::from_raw(state_ptr)) };
                return Err(Error::from(E_FAIL));
            }

            if let Some(add_fn) = pfnaddpage {
                let added = unsafe { add_fn(hpage, lparam) };
                if !added.as_bool() {
                    let _ = unsafe {
                        windows::Win32::UI::Controls::DestroyPropertySheetPage(hpage)
                    };
                    return Err(Error::from(E_FAIL));
                }
            }
            Ok(())
        }));

        match res {
            Ok(inner) => inner,
            Err(_) => Err(Error::from(E_FAIL)),
        }
    }

    fn ReplacePage(
        &self,
        _upageid: u32,
        _pfnreplacewith: LPFNSVADDPROPSHEETPAGE,
        _lparam: LPARAM,
    ) -> Result<()> {
        Ok(())
    }
}

unsafe extern "system" fn prop_sheet_callback(
    _hwnd: HWND,
    umsg: PSPCB_MESSAGE,
    ppsp: *mut PROPSHEETPAGEW,
) -> u32 {
    if umsg == PSPCB_RELEASE && !ppsp.is_null() {
        let ptr = (*ppsp).lParam.0 as *mut PageState;
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
            (*ppsp).lParam = LPARAM(0);
        }
    }
    1
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn dpi_scale(val: i32, dpi: u32) -> i32 {
    (val * dpi as i32 + 48) / 96
}

fn get_edit_text(hwnd: HWND, id: i32) -> String {
    unsafe {
        let Ok(ctrl) = GetDlgItem(hwnd, id) else {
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

unsafe fn set_ctrl_font(ctrl: HWND, font: HFONT) {
    let _ = SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
}

unsafe fn create_label(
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
        crate::dll_hinstance(),
        None,
    )
    .unwrap_or_default();
    set_ctrl_font(ctrl, font);
    ctrl
}

unsafe fn create_edit(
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
    let mut style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
    if multiline {
        style = WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_VSCROLL
            | WINDOW_STYLE(ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32);
    }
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
        crate::dll_hinstance(),
        None,
    )
    .unwrap_or_default();
    set_ctrl_font(ctrl, font);
    if readonly {
        let _ = SendMessageW(ctrl, EM_SETREADONLY, WPARAM(1), LPARAM(0));
    }
    ctrl
}

unsafe fn create_button(
    parent: HWND,
    id: i32,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    font: HFONT,
) -> HWND {
    let cls = to_wide("BUTTON");
    let txt = to_wide(text);
    let ctrl = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(cls.as_ptr()),
        PCWSTR(txt.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as isize as *mut c_void),
        crate::dll_hinstance(),
        None,
    )
    .unwrap_or_default();
    set_ctrl_font(ctrl, font);
    ctrl
}

unsafe fn refresh_cover_preview(hwnd: HWND, state: &mut PageState, dpi: u32) {
    let art_bytes = match &state.cover_patch {
        CoverArtPatch::Replace(a) => Some(a.data.as_slice()),
        CoverArtPatch::Remove => None,
        CoverArtPatch::Keep => state
            .meta
            .as_ref()
            .and_then(|m| m.cover_art.as_ref())
            .map(|a| a.data.as_slice()),
    };

    if !state.art_bitmap.is_invalid() {
        let _ = DeleteObject(HGDIOBJ(state.art_bitmap.0));
        state.art_bitmap = HBITMAP::default();
    }

    let preview_px = dpi_scale(136, dpi).max(64) as u32;
    if let Some(bytes) = art_bytes {
        if let Ok(hbm) = wic::decode_to_hbitmap(bytes, preview_px) {
            state.art_bitmap = hbm;
        }
    }

    if let Ok(pic_ctrl) = GetDlgItem(hwnd, IDC_COVER_PREVIEW) {
        let _ = SendMessageW(
            pic_ctrl,
            STM_SETIMAGE,
            WPARAM(IMAGE_BITMAP.0 as usize),
            LPARAM(state.art_bitmap.0 as isize),
        );
    }
}

unsafe fn init_controls(hwnd: HWND, state: &mut PageState) {
    let dpi = GetDpiForWindow(hwnd).max(96);
    let s = |v: i32| dpi_scale(v, dpi);

    state.bg_brush = CreateSolidBrush(state.theme.bg);
    state.surface_brush = CreateSolidBrush(state.theme.surface);

    let font_face = to_wide("Yu Gothic UI");
    state.font = CreateFontW(
        -s(12),
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        PCWSTR(font_face.as_ptr()),
    );

    let writable = state.meta.as_ref().map(|m| m.writable).unwrap_or(false);
    let tags = state
        .meta
        .as_ref()
        .map(|m| m.tags.clone())
        .unwrap_or_default();

    let lbl_x = s(10);
    let lbl_w = s(84);
    let edt_x = s(98);
    let edt_w = s(190);
    let row_h = s(22);
    let gap = s(26);
    let mut y = s(10);

    let rows: &[(&str, i32, String)] = &[
        ("タイトル", IDC_TITLE, tags.title.clone().unwrap_or_default()),
        ("アーティスト", IDC_ARTIST, tags.artist.clone().unwrap_or_default()),
        ("アルバム", IDC_ALBUM, tags.album.clone().unwrap_or_default()),
        ("ｱﾙﾊﾞﾑｱｰﾃｨｽﾄ", IDC_ALBUM_ARTIST, tags.album_artist.clone().unwrap_or_default()),
        ("年", IDC_YEAR, tags.year.clone().unwrap_or_default()),
        ("トラック", IDC_TRACK, tags.track_display()),
        ("ディスク", IDC_DISC, tags.disc_display()),
        ("ジャンル", IDC_GENRE, tags.genre.clone().unwrap_or_default()),
        ("作曲者", IDC_COMPOSER, tags.composer.clone().unwrap_or_default()),
        ("著作権", IDC_COPYRIGHT, tags.copyright.clone().unwrap_or_default()),
    ];

    for (label, id, val) in rows {
        create_label(hwnd, label, lbl_x, y + s(3), lbl_w, row_h, state.font);
        create_edit(hwnd, *id, val, edt_x, y, edt_w, row_h, false, !writable, state.font);
        y += gap;
    }

    // Comment (multiline)
    create_label(hwnd, "コメント", lbl_x, y + s(3), lbl_w, row_h, state.font);
    create_edit(
        hwnd,
        IDC_COMMENT,
        tags.comment.as_deref().unwrap_or(""),
        edt_x,
        y,
        edt_w,
        s(52),
        true,
        !writable,
        state.font,
    );
    y += s(60);

    // Right column: Cover Art preview + buttons + technical info (strictly above bottom bar)
    let rx = s(298);
    let rw = s(152);
    let art_h = s(136);
    let pic_cls = to_wide("STATIC");
    let _pic = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(pic_cls.as_ptr()),
        PCWSTR::null(),
        WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(SS_BITMAP.0 | SS_CENTERIMAGE.0 | SS_SUNKEN.0),
        rx,
        s(10),
        rw,
        art_h,
        hwnd,
        HMENU(IDC_COVER_PREVIEW as isize as *mut c_void),
        crate::dll_hinstance(),
        None,
    );

    let btn_y = s(152);
    let half_w = (rw - s(4)) / 2;
    let b_chg = create_button(hwnd, IDC_BTN_ART_CHANGE, "画像変更", rx, btn_y, half_w, s(24), state.font);
    let b_del = create_button(hwnd, IDC_BTN_ART_REMOVE, "削除", rx + half_w + s(4), btn_y, half_w, s(24), state.font);
    if !writable {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(b_chg, false);
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(b_del, false);
    }

    let tech_lbl_y = s(182);
    let tech_box_y = s(200);
    let bottom_y = y + s(8);
    let tech_box_h = (bottom_y - tech_box_y - s(10)).max(s(72));

    create_label(hwnd, "メディア・タグ詳細", rx, tech_lbl_y, rw, s(18), state.font);
    let tech_text = state
        .meta
        .as_ref()
        .map(|m| m.format_technical_info())
        .unwrap_or_else(|| "メタデータを読み込めませんでした。".to_string());
    create_edit(hwnd, IDC_TECH_INFO, &tech_text, rx, tech_box_y, rw, tech_box_h, true, true, state.font);

    // Bottom row: Preserve Timestamps checkbox + Open in TagShell Editor button
    let chk_cls = to_wide("BUTTON");
    let chk_txt = to_wide("更新日時(タイムスタンプ)を保持");
    let chk = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(chk_cls.as_ptr()),
        PCWSTR(chk_txt.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
        lbl_x,
        bottom_y + s(2),
        s(240),
        s(22),
        hwnd,
        HMENU(IDC_CHK_PRESERVE_TS as isize as *mut c_void),
        crate::dll_hinstance(),
        None,
    )
    .unwrap_or_default();
    set_ctrl_font(chk, state.font);
    let cfg = AppConfig::load();
    let _ = SendMessageW(
        chk,
        BM_SETCHECK,
        WPARAM(if cfg.preserve_timestamps { 1 } else { 0 }),
        LPARAM(0),
    );

    create_button(
        hwnd,
        IDC_BTN_OPEN_EDITOR,
        "詳細エディタで開く",
        rx,
        bottom_y,
        rw,
        s(26),
        state.font,
    );

    refresh_cover_preview(hwnd, state, dpi);
    state.initializing = false;
}

unsafe fn mark_dirty(hwnd: HWND, state: &mut PageState) {
    if state.initializing {
        return;
    }
    state.dirty = true;
    if let Ok(parent) = GetParent(hwnd) {
        let _ = SendMessageW(parent, PSM_CHANGED, WPARAM(hwnd.0 as usize), LPARAM(0));
    }
}

unsafe fn apply_changes(hwnd: HWND, state: &mut PageState) {
    if !state.dirty {
        return;
    }
    let Some(ref meta) = state.meta else {
        return;
    };
    if !meta.writable {
        return;
    }

    let opt_str = |id: i32| -> Option<Option<String>> {
        let s = get_edit_text(hwnd, id);
        if s.is_empty() { Some(None) } else { Some(Some(s)) }
    };
    let (track, track_total) = TagFields::parse_number_pair(&get_edit_text(hwnd, IDC_TRACK));
    let (disc, disc_total) = TagFields::parse_number_pair(&get_edit_text(hwnd, IDC_DISC));

    // Only patch basic fields shown on this sheet so extended fields (lyrics, sort keys, custom tags)
    // are never clobbered when editing from Explorer Properties.
    let patch = TagPatch {
        title: opt_str(IDC_TITLE),
        artist: opt_str(IDC_ARTIST),
        album: opt_str(IDC_ALBUM),
        album_artist: opt_str(IDC_ALBUM_ARTIST),
        year: opt_str(IDC_YEAR),
        track: Some(track),
        track_total: Some(track_total),
        disc: Some(disc),
        disc_total: Some(disc_total),
        genre: opt_str(IDC_GENRE),
        comment: opt_str(IDC_COMMENT),
        composer: opt_str(IDC_COMPOSER),
        copyright: opt_str(IDC_COPYRIGHT),
        cover_art: state.cover_patch.clone(),
        ..Default::default()
    };

    let preserve_ts = GetDlgItem(hwnd, IDC_CHK_PRESERVE_TS)
        .map(|chk| SendMessageW(chk, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 != 0)
        .unwrap_or(true);

    let cfg = AppConfig::load();
    let mut opts: WriteOptions = cfg.write_options();
    opts.preserve_timestamps = preserve_ts;

    match core_meta::write_metadata(&state.path, &patch, &opts) {
        Ok(()) => {
            state.dirty = false;
            state.cover_patch = CoverArtPatch::Keep;
            if let Ok(reloaded) = core_meta::read_metadata(&state.path) {
                if let Ok(tech) = GetDlgItem(hwnd, IDC_TECH_INFO) {
                    let t = to_wide(&reloaded.format_technical_info());
                    let _ = SetWindowTextW(tech, PCWSTR(t.as_ptr()));
                }
                state.meta = Some(reloaded);
            }
            // Notify Windows Explorer to refresh columns, InfoTip, and thumbnails.
            let path_w: Vec<u16> = state.path.as_os_str().encode_wide().chain(Some(0)).collect();
            SHChangeNotify(
                SHCNE_UPDATEITEM,
                SHCNF_PATHW,
                Some(path_w.as_ptr() as *const c_void),
                None,
            );
        }
        Err(err) => {
            let msg = to_wide(&format!("タグの保存に失敗しました:\n{err}"));
            let cap = to_wide("TagShell");
            MessageBoxW(hwnd, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONERROR);
        }
    }
}

unsafe fn pick_cover_art_file(hwnd: HWND) -> Option<CoverArt> {
    let mut file_buf = vec![0u16; 1024];
    let filter: Vec<u16> = "画像ファイル (*.jpg;*.jpeg;*.png;*.webp;*.bmp)\0*.jpg;*.jpeg;*.png;*.webp;*.bmp\0すべてのファイル (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    if !GetOpenFileNameW(&mut ofn).as_bool() {
        return None;
    }
    let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let path_str = String::from_utf16_lossy(&file_buf[..end]);
    let bytes = std::fs::read(&path_str).ok()?;
    if bytes.is_empty() || bytes.len() > core_meta::model::MAX_COVER_ART_BYTES {
        return None;
    }
    Some(CoverArt::from_bytes(bytes, None))
}

unsafe extern "system" fn prop_sheet_dlg_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> isize {
        match msg {
            WM_INITDIALOG => {
                let psp = lparam.0 as *const PROPSHEETPAGEW;
                if !psp.is_null() {
                    let state_ptr = (*psp).lParam.0 as *mut PageState;
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
                    if !state_ptr.is_null() {
                        init_controls(hwnd, &mut *state_ptr);
                    }
                }
                1
            }
            WM_COMMAND => {
                let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PageState;
                if state_ptr.is_null() {
                    return 0;
                }
                let state = &mut *state_ptr;
                let ctrl_id = (wparam.0 & 0xFFFF) as i32;
                let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;

                if notify == EN_CHANGE && (IDC_TITLE..=IDC_COMMENT).contains(&ctrl_id) {
                    mark_dirty(hwnd, state);
                } else if ctrl_id == IDC_BTN_ART_CHANGE {
                    if let Some(art) = pick_cover_art_file(hwnd) {
                        state.cover_patch = CoverArtPatch::Replace(art);
                        let dpi = GetDpiForWindow(hwnd).max(96);
                        refresh_cover_preview(hwnd, state, dpi);
                        mark_dirty(hwnd, state);
                    }
                } else if ctrl_id == IDC_BTN_ART_REMOVE {
                    state.cover_patch = CoverArtPatch::Remove;
                    let dpi = GetDpiForWindow(hwnd).max(96);
                    refresh_cover_preview(hwnd, state, dpi);
                    mark_dirty(hwnd, state);
                } else if ctrl_id == IDC_BTN_OPEN_EDITOR {
                    let _ = crate::context_menu::launch_editor_process(&[state.path.clone()]);
                }
                0
            }
            WM_NOTIFY => {
                let nmhdr = lparam.0 as *const NMHDR;
                if !nmhdr.is_null() && (*nmhdr).code == PSN_APPLY {
                    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PageState;
                    if !state_ptr.is_null() {
                        apply_changes(hwnd, &mut *state_ptr);
                    }
                    return 1;
                }
                0
            }
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PageState;
                if !state_ptr.is_null() {
                    let state = &*state_ptr;
                    if state.theme.is_dark {
                        let hdc = HDC(wparam.0 as *mut c_void);
                        SetTextColor(hdc, state.theme.text);
                        SetBkColor(hdc, state.theme.bg);
                        SetBkMode(hdc, TRANSPARENT);
                        return state.bg_brush.0 as isize;
                    }
                }
                0
            }
            WM_CTLCOLOREDIT => {
                let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PageState;
                if !state_ptr.is_null() {
                    let state = &*state_ptr;
                    if state.theme.is_dark {
                        let hdc = HDC(wparam.0 as *mut c_void);
                        SetTextColor(hdc, state.theme.text);
                        SetBkColor(hdc, state.theme.surface);
                        return state.surface_brush.0 as isize;
                    }
                }
                0
            }
            WM_DESTROY => 0,
            _ => 0,
        }
    }));

    let _ = (BOOL::default(), COLORREF::default(), LRESULT::default(), S_OK);
    res.unwrap_or(0)
}
