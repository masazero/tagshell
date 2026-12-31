//! GitHub Releases update-check logic (SemVer parsing, asset selection, and URL safety validation).

use crate::error::{MetaError, Result};
use serde::Deserialize;

pub const GITHUB_OWNER: &str = "masazero";
pub const GITHUB_REPO: &str = "tagshell";
pub const LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/masazero/tagshell/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/masazero/tagshell/releases";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub name: String,
    pub html_url: String,
    pub body: String,
    pub installer_name: Option<String>,
    pub installer_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhReleasePayload {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Parse a SemVer string like `"v0.3.0"`, `"0.3.0"`, or `"v1.2.3-beta"` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let clean = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` strictly when `latest` is a higher semantic version than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Verify that a download URL belongs strictly to trusted GitHub HTTPS hosts.
pub fn is_trusted_github_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        host.as_str(),
        "github.com"
            | "api.github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
    )
}

/// Parse GitHub's `/releases/latest` JSON payload and select the best installer/package asset
/// for the given architecture (`"x64"` or `"arm64"`).
pub fn parse_github_release_json(json: &str, arch: &str) -> Result<ReleaseInfo> {
    let payload: GhReleasePayload =
        serde_json::from_str(json).map_err(|e| MetaError::InvalidFormat(e.to_string()))?;

    if payload.draft || payload.prerelease {
        return Err(MetaError::InvalidFormat(
            "最新リリースはドラフトまたはプレリリースです".into(),
        ));
    }

    let arch_lower = arch.to_ascii_lowercase();
    // Prefer GUI Setup EXE for x64; otherwise fallback to arch-specific ZIP.
    let preferred = payload
        .assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe") && n.contains("setup") && n.contains(&arch_lower)
        })
        .or_else(|| {
            payload.assets.iter().find(|a| {
                let n = a.name.to_ascii_lowercase();
                n.ends_with(".zip") && n.contains(&arch_lower)
            })
        });

    let (installer_name, installer_url) = match preferred {
        Some(a) if is_trusted_github_url(&a.browser_download_url) => {
            (Some(a.name.clone()), Some(a.browser_download_url.clone()))
        }
        _ => (None, None),
    };

    let html_url = if is_trusted_github_url(&payload.html_url) {
        payload.html_url
    } else {
        RELEASES_PAGE_URL.to_string()
    };

    Ok(ReleaseInfo {
        name: payload.name.unwrap_or_else(|| payload.tag_name.clone()),
        tag_name: payload.tag_name,
        html_url,
        body: payload.body.unwrap_or_default(),
        installer_name,
        installer_url,
    })
}

/// Produce a short, clean summary of release notes suitable for a native Win32 confirmation dialog.
pub fn summarize_release_notes(body: &str, max_chars: usize) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "（リリースノートなし）".to_string();
    }
    let mut out = String::new();
    for (i, ch) in trimmed.chars().enumerate() {
        if i >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

pub fn current_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    }
}
