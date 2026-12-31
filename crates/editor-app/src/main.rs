#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod editor_window;
#[cfg(windows)]
mod hover_popup;
#[cfg(windows)]
mod settings_window;
#[cfg(windows)]
mod updater_ui;
#[cfg(windows)]
mod win32_ui;

#[cfg(windows)]
fn main() {
    use std::path::PathBuf;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Controls::{
        InitCommonControlsEx, ICC_STANDARD_CLASSES, ICC_TAB_CLASSES, ICC_WIN95_CLASSES,
        INITCOMMONCONTROLSEX,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES | ICC_STANDARD_CLASSES | ICC_TAB_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut open_settings = false;
    let mut run_hover = false;
    let mut check_update = false;
    let mut i = 0usize;

    while i < args.len() {
        match args[i].as_str() {
            "--settings" => open_settings = true,
            "--hover-daemon" => run_hover = true,
            "--check-update" => check_update = true,
            "--register" => {
                let code = match win32_ui::invoke_shell_ext_registration(true) {
                    Ok(()) => 0,
                    Err(_) => 1,
                };
                unsafe { CoUninitialize() };
                std::process::exit(code);
            }
            "--unregister" => {
                let code = match win32_ui::invoke_shell_ext_registration(false) {
                    Ok(()) => 0,
                    Err(_) => 1,
                };
                unsafe { CoUninitialize() };
                std::process::exit(code);
            }
            "--files-from" => {
                if let Some(list_file) = args.get(i + 1) {
                    if let Ok(content) = std::fs::read_to_string(list_file) {
                        for line in content.lines() {
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                paths.push(PathBuf::from(trimmed));
                            }
                        }
                    }
                    let _ = std::fs::remove_file(list_file);
                    i += 1;
                }
            }
            other => {
                let pb = PathBuf::from(other);
                if pb.is_file() {
                    paths.push(pb);
                }
            }
        }
        i += 1;
    }

    if check_update {
        let _ = updater_ui::check_for_updates_interactive(HWND::default(), false);
    } else if run_hover {
        hover_popup::run_hover_daemon();
    } else if open_settings || paths.is_empty() {
        settings_window::run_settings();
    } else {
        editor_window::run_editor(paths);
    }

    unsafe {
        CoUninitialize();
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("TagShell GUI is a Windows 11 native application. Build on Windows (or check with --target x86_64-pc-windows-msvc).");
}
