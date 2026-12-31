//! Zero-dependency native Windows WinHTTP updater UI.
//!
//! Queries GitHub Releases API via OS-native WinHTTP (TLS 1.2/1.3 + automatic system proxy),
//! compares semantic versions, downloads the signed/official Inno Setup installer into `%TEMP%`
//! after verifying trusted GitHub hosts, and launches it cleanly so Inno Setup handles replacing
//! any locked Explorer shell extension DLLs safely.

use crate::win32_ui::to_wide;
use core_meta::updater::{
    current_arch, is_newer_version, is_trusted_github_url, parse_github_release_json,
    summarize_release_notes, ReleaseInfo, LATEST_RELEASE_API_URL,
};
use core_meta::AppConfig;
use std::ffi::c_void;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO,
    SW_SHOWNORMAL,
};

const MAX_API_BYTES: usize = 2 * 1024 * 1024; // 2 MiB
const MAX_INSTALLER_BYTES: usize = 64 * 1024 * 1024; // 64 MiB
const AUTO_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60; // once per 24h

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn winhttp_get(url: &str, accept: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    if !is_trusted_github_url(url) {
        return Err("信頼されていないURLのため中止しました".to_string());
    }

    let url_w: Vec<u16> = url.encode_utf16().collect();
    let mut host_buf = vec![0u16; 256];
    let mut path_buf = vec![0u16; 2048];
    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        ..Default::default()
    };

    unsafe {
        WinHttpCrackUrl(&url_w, 0, &mut comps).map_err(|e| format!("URL解析エラー: {e}"))?;

        let ua = to_wide(&format!("TagShell/{}", env!("CARGO_PKG_VERSION")));
        let session_raw = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session_raw.is_null() {
            return Err("WinHTTP セッションの初期化に失敗しました".to_string());
        }
        let session = WinHttpHandle(session_raw);
        let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);

        let host_slice = &host_buf[..comps.dwHostNameLength as usize];
        let mut host_nul = host_slice.to_vec();
        host_nul.push(0);

        let conn_raw = WinHttpConnect(session.0, PCWSTR(host_nul.as_ptr()), comps.nPort, 0);
        if conn_raw.is_null() {
            return Err("サーバーへの接続に失敗しました".to_string());
        }
        let conn = WinHttpHandle(conn_raw);

        let path_slice = &path_buf[..comps.dwUrlPathLength as usize];
        let mut path_nul = path_slice.to_vec();
        path_nul.push(0);

        let req_raw = WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            PCWSTR(path_nul.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req_raw.is_null() {
            return Err("HTTP リクエストの作成に失敗しました".to_string());
        }
        let req = WinHttpHandle(req_raw);

        // Allow HTTPS redirects (GitHub Releases redirects downloads to objects.githubusercontent.com)
        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        let _ = WinHttpSetOption(
            Some(req.0),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy.to_ne_bytes()),
        );

        let hdr = format!("Accept: {accept}\r\nX-GitHub-Api-Version: 2022-11-28\r\n");
        let hdr_w: Vec<u16> = hdr.encode_utf16().collect();
        let _ = WinHttpAddRequestHeaders(req.0, &hdr_w, WINHTTP_ADDREQ_FLAG_ADD);

        WinHttpSendRequest(req.0, None, None, 0, 0, 0)
            .map_err(|e| format!("通信に失敗しました（オフラインまたはファイアウォール）: {e}"))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut())
            .map_err(|e| format!("レスポンスの受信に失敗しました: {e}"))?;

        let mut status_code: u32 = 0;
        let mut status_size = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut c_void),
            &mut status_size,
            std::ptr::null_mut(),
        );
        if status_code != 200 {
            return Err(format!("GitHub から HTTP {status_code} が返されました"));
        }

        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut avail)
                .map_err(|e| format!("データ確認に失敗しました: {e}"))?;
            if avail == 0 {
                break;
            }
            if body.len().saturating_add(avail as usize) > max_bytes {
                return Err("ダウンロードサイズが上限を超えました".to_string());
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read = 0u32;
            WinHttpReadData(req.0, chunk.as_mut_ptr() as *mut c_void, avail, &mut read)
                .map_err(|e| format!("ダウンロード中にエラーが発生しました: {e}"))?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }

        Ok(body)
    }
}

pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    let bytes = winhttp_get(
        LATEST_RELEASE_API_URL,
        "application/vnd.github+json",
        MAX_API_BYTES,
    )?;
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    parse_github_release_json(&text, current_arch()).map_err(|e| e.to_string())
}

fn open_url_in_browser(hwnd: HWND, url: &str) {
    let verb = to_wide("open");
    let target = to_wide(url);
    unsafe {
        let _ = ShellExecuteW(
            hwnd,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn download_and_launch_installer(hwnd: HWND, info: &ReleaseInfo) -> Result<bool, String> {
    let Some(ref dl_url) = info.installer_url else {
        open_url_in_browser(hwnd, &info.html_url);
        return Ok(false);
    };
    let Some(ref name) = info.installer_name else {
        open_url_in_browser(hwnd, &info.html_url);
        return Ok(false);
    };

    if !name.to_ascii_lowercase().ends_with(".exe") {
        // For portable ARM64 ZIP or non-EXE assets, open the GitHub Release page directly.
        open_url_in_browser(hwnd, &info.html_url);
        return Ok(false);
    }

    let data = winhttp_get(dl_url, "application/octet-stream", MAX_INSTALLER_BYTES)?;
    let safe_name = core_meta::sanitize_windows_filename(name);
    let dest = std::env::temp_dir().join(safe_name);
    std::fs::write(&dest, &data).map_err(|e| format!("一時ファイルの保存に失敗しました: {e}"))?;

    let verb = to_wide("open");
    let path_w = to_wide(&dest.to_string_lossy());
    unsafe {
        let _ = ShellExecuteW(
            hwnd,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
    Ok(true)
}

/// Interactive update check (used by Settings button, tray menu, and `--check-update`).
/// Returns `true` if an installer was launched and the caller may close itself.
pub fn check_for_updates_interactive(hwnd: HWND, silent_if_latest: bool) -> bool {
    let current = env!("CARGO_PKG_VERSION");
    match fetch_latest_release() {
        Ok(info) => {
            if !is_newer_version(current, &info.tag_name) {
                if !silent_if_latest {
                    let msg = to_wide(&format!(
                        "最新の TagShell (v{current}) を使用しています。"
                    ));
                    let cap = to_wide("TagShell — アップデート確認");
                    unsafe {
                        MessageBoxW(
                            hwnd,
                            PCWSTR(msg.as_ptr()),
                            PCWSTR(cap.as_ptr()),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
                return false;
            }

            let notes = summarize_release_notes(&info.body, 420);
            let action_hint = if info
                .installer_name
                .as_deref()
                .map(|n| n.to_ascii_lowercase().ends_with(".exe"))
                .unwrap_or(false)
            {
                "今すぐインストーラをダウンロードして更新しますか？"
            } else {
                "ダウンロードページ（GitHub Releases）をブラウザで開きますか？"
            };

            let prompt = to_wide(&format!(
                "新しいバージョン {} が公開されています！\n（現在: v{current}）\n\n【更新内容】\n{notes}\n\n{action_hint}",
                info.tag_name
            ));
            let cap = to_wide("TagShell — アップデートのお知らせ");
            let choice = unsafe {
                MessageBoxW(
                    hwnd,
                    PCWSTR(prompt.as_ptr()),
                    PCWSTR(cap.as_ptr()),
                    MB_YESNO | MB_ICONQUESTION,
                )
            };
            if choice != IDYES {
                return false;
            }

            match download_and_launch_installer(hwnd, &info) {
                Ok(launched_exe) => launched_exe,
                Err(e) => {
                    let err_msg = to_wide(&format!(
                        "ダウンロードに失敗しました:\n{e}\n\n代わりにブラウザでリリースページを開きます。"
                    ));
                    let err_cap = to_wide("TagShell — アップデートエラー");
                    unsafe {
                        MessageBoxW(
                            hwnd,
                            PCWSTR(err_msg.as_ptr()),
                            PCWSTR(err_cap.as_ptr()),
                            MB_OK | MB_ICONERROR,
                        );
                    }
                    open_url_in_browser(hwnd, &info.html_url);
                    false
                }
            }
        }
        Err(e) => {
            if !silent_if_latest {
                let msg = to_wide(&format!("アップデートの確認に失敗しました:\n{e}"));
                let cap = to_wide("TagShell — アップデート確認");
                unsafe {
                    MessageBoxW(
                        hwnd,
                        PCWSTR(msg.as_ptr()),
                        PCWSTR(cap.as_ptr()),
                        MB_OK | MB_ICONERROR,
                    );
                }
            }
            false
        }
    }
}

/// Spawn a low-overhead background thread that checks for updates at most once per 24 hours.
pub fn maybe_auto_check_updates_async() {
    let mut cfg = AppConfig::load();
    if !cfg.check_updates_on_startup {
        return;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if now.saturating_sub(cfg.last_update_check_epoch) < AUTO_CHECK_INTERVAL_SECS {
        return;
    }
    cfg.last_update_check_epoch = now;
    let _ = cfg.save();

    std::thread::spawn(|| {
        let _ = check_for_updates_interactive(HWND::default(), true);
    });
}
