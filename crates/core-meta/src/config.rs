use crate::error::{MetaError, Result};
use crate::model::{Id3v2WriteVersion, WavInfoEncoding, WriteOptions};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HoverPopupMode {
    Off,
    #[default]
    Always,
    HoldShift,
    HoldAlt,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Preserve file creation / access / last-write timestamps when saving tags.
    pub preserve_timestamps: bool,

    /// Keep ID3v1 synced with ID3v2 on MP3 files when ID3v1 already exists.
    pub sync_id3v1: bool,

    /// Target ID3v2 version & text encoding for MP3 writes (v2.3 UTF-16 recommended for compatibility).
    pub id3v2_version: Id3v2WriteVersion,

    /// Text encoding for WAV RIFF INFO chunks.
    pub wav_info_encoding: WavInfoEncoding,

    /// UI color theme preference (System follows Windows 11 dark/light mode).
    pub theme: ThemeMode,

    /// Show "TagShell でタグを編集" in Windows 11 context menu.
    pub enable_context_menu: bool,

    /// Enable enhanced Explorer text tooltip (`IQueryInfo` InfoTip handler).
    pub enable_infotip: bool,

    /// Rich cover-art + tag hover popup mode (runs out-of-process in lightweight daemon).
    pub hover_popup_mode: HoverPopupMode,

    /// Hover dwell delay in milliseconds before showing the cover-art popup.
    pub hover_delay_ms: u32,

    /// Auto-resize and optimize cover art when pasting or importing images.
    pub auto_resize_cover_art: bool,

    /// Maximum cover art width/height in pixels when auto-resize is enabled.
    pub cover_art_max_edge: u32,

    /// JPEG quality (50-100) when optimizing cover art.
    pub cover_art_jpeg_quality: u8,

    /// Automatically check GitHub Releases for newer versions (at most once every 24 hours).
    pub check_updates_on_startup: bool,

    /// Unix timestamp (seconds) of the last automatic update check.
    pub last_update_check_epoch: u64,

    /// Extensions where the TagShell property sheet tab is registered.
    pub prop_sheet_extensions: Vec<String>,

    /// Extensions where the TagShell `IQueryInfo` rich text tooltip is registered.
    pub infotip_extensions: Vec<String>,

    /// Extensions where the TagShell Property Handler (Explorer columns / Details pane) is registered.
    pub prop_handler_extensions: Vec<String>,

    /// Extensions where the TagShell Thumbnail Provider (cover art thumbnails) is registered.
    pub thumbnail_extensions: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let all: Vec<String> = vec![
            "mp3", "flac", "m4a", "m4b", "wav", "ogg", "oga", "opus", "ape", "wma", "mp4", "m4v",
            "mkv", "mka", "webm", "avi",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        Self {
            preserve_timestamps: true,
            sync_id3v1: true,
            id3v2_version: Id3v2WriteVersion::V23Utf16,
            wav_info_encoding: WavInfoEncoding::Utf8,
            theme: ThemeMode::System,
            enable_context_menu: true,
            enable_infotip: true,
            hover_popup_mode: HoverPopupMode::Always,
            hover_delay_ms: 420,
            auto_resize_cover_art: true,
            cover_art_max_edge: 1000,
            cover_art_jpeg_quality: 90,
            check_updates_on_startup: true,
            last_update_check_epoch: 0,
            prop_sheet_extensions: all.clone(),
            infotip_extensions: all,
            // Conservative defaults for Property Handler & Thumbnails: avoid colliding with Windows inbox handlers.
            prop_handler_extensions: vec!["ogg", "oga", "opus", "ape", "mkv", "mka", "webm"]
                .into_iter()
                .map(String::from)
                .collect(),
            thumbnail_extensions: vec!["ogg", "oga", "opus", "ape", "mka"]
                .into_iter()
                .map(String::from)
                .collect(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        #[cfg(windows)]
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        #[cfg(not(windows))]
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));

        base.join("TagShell").join("config.toml")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path()).unwrap_or_default()
    }

    pub fn load_from(path: &std::path::Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        toml::from_str(&text).map_err(|e| MetaError::Config(e.to_string()))
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &std::path::Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| MetaError::Config(e.to_string()))?;
        std::fs::write(path, text)?;
        Ok(())
    }

    pub fn write_options(&self) -> WriteOptions {
        WriteOptions {
            preserve_timestamps: self.preserve_timestamps,
            sync_id3v1: self.sync_id3v1,
            id3v2_version: self.id3v2_version,
            wav_info_encoding: self.wav_info_encoding,
        }
    }
}
