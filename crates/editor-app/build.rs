use std::path::PathBuf;
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    // 1. Check PATH first
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    // 2. Scan Windows 10/11 SDK bin directories
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(&kits) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for v in versions {
            let cand = v.join("x64").join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());

    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=assets/tagshell.ico");

    if target_os == "windows" && target_env == "msvc" {
        let manifest = manifest_dir.join("app.manifest");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTINPUT:{}",
            manifest.display()
        );

        // Compile resources.rc (icon + version info) when building natively on Windows
        if cfg!(windows) {
            if let Some(rc_exe) = find_rc_exe() {
                let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
                let res_path = out_dir.join("tagshell_resources.res");
                let rc_file = manifest_dir.join("resources.rc");
                let status = Command::new(&rc_exe)
                    .arg("/nologo")
                    .arg("/fo")
                    .arg(&res_path)
                    .arg(&rc_file)
                    .current_dir(&manifest_dir)
                    .status();
                if let Ok(st) = status {
                    if st.success() {
                        println!("cargo:rustc-link-arg={}", res_path.display());
                    }
                }
            }
        }
    }
}
